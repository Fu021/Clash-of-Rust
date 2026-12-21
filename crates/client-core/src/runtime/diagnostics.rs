//! Process-local, bounded evidence. Only fixed stage names and numeric error codes are recorded.
use crate::support::timestamp;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{LazyLock, Mutex},
    time::Instant,
};

#[derive(Default, serde::Serialize)]
pub struct Stream {
    pub connected: bool,
    pub last_received_at: Option<String>,
    pub last_error: Option<&'static str>,
    pub last_failure_at: Option<String>,
    pub last_connected_at: Option<String>,
    pub reconnect_count: u64,
    pub failure_count: u64,
    #[serde(skip)]
    retrying: bool,
    pub dropped_count: u64,
    pub truncated_count: u64,
    pub evicted_count: u64,
    pub read_errors: u64,
}
impl Stream {
    pub fn opened(&mut self) {
        if self.retrying {
            self.retrying = false;
            self.reconnect_count += 1;
        }
        self.connected = true;
        self.last_connected_at = Some(timestamp());
    }
    pub fn stopped(&mut self) {
        self.connected = false;
        self.retrying = false;
    }
    pub fn failed(&mut self, reason: &'static str) {
        self.connected = false;
        self.failure_count += 1;
        self.retrying = true;
        self.last_failure_at = Some(timestamp());
        self.last_error = Some(reason);
    }
}

#[derive(Default)]
struct Evidence {
    stream: Stream,
    history: BTreeMap<&'static str, VecDeque<Value>>,
    active: BTreeMap<u64, &'static str>,
    active_details: BTreeMap<u64, Value>,
    sequence: u64,
    exit: Option<Value>,
    client_events: VecDeque<Value>,
    core_pid: Option<u32>,
    core_lifecycle: VecDeque<Value>,
}
static EVIDENCE: LazyLock<Mutex<Evidence>> = LazyLock::new(Default::default);
fn evidence() -> std::sync::MutexGuard<'static, Evidence> {
    EVIDENCE.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn stream(change: impl FnOnce(&mut Stream)) {
    change(&mut evidence().stream)
}
pub(super) fn client_event(body: &str) {
    let kind = match body {
        "mihomo 已启动，控制接口可用" => "started",
        "内核已停止" => "stopped",
        "配置已导入/更新" => "profile_updated",
        "全部 Geo 数据更新完成并通过校验" => "geo_updated",
        _ if body.starts_with("操作失败：") => "operation_failed",
        _ if body.starts_with("内核意外退出：") => "unexpected_exit",
        _ if body.starts_with("代理恢复失败：") => "proxy_restore_failed",
        _ => return,
    };
    let mut data = evidence();
    if data.client_events.len() >= 32 {
        data.client_events.pop_front();
    }
    data.client_events
        .push_back(json!({"time":timestamp(),"kind":kind}));
}
pub fn snapshot() -> Value {
    let data = evidence();
    json!({"client_events":data.client_events,"log_stream":data.stream,"tasks":data.history,
        "active":data.active.values().collect::<Vec<_>>(),
        "active_tasks":data.active_details.values().collect::<Vec<_>>(),
        "core_pid":data.core_pid,"core_lifecycle":data.core_lifecycle,
        "last_exit":data.exit})
}
pub fn error_tail<'a>(lines: impl DoubleEndedIterator<Item = &'a str>) -> Vec<&'static str> {
    // Persist categories only. The live log may contain credentials or provider text.
    let mut codes: Vec<_> = lines
        .rev()
        .filter_map(|line| {
            let lower = line.to_ascii_lowercase();
            if ![
                "level=error",
                "level=fatal",
                "[error]",
                "[fatal]",
                "操作失败：",
            ]
            .iter()
            .any(|marker| lower.contains(marker))
            {
                return None;
            }
            Some(if lower.contains("address already in use") {
                "address_in_use"
            } else if lower.contains("permission denied") {
                "permission_denied"
            } else if lower.contains("timeout") {
                "timeout"
            } else if lower.contains("connection refused") {
                "connection_refused"
            } else if lower.contains("fatal") {
                "fatal"
            } else {
                "error"
            })
        })
        .take(8)
        .collect();
    codes.reverse();
    codes
}

/// Record a bounded, redaction-free core lifecycle event. Callers must only pass
/// fixed source and detail values so this remains safe to attach to bug reports.
pub fn core_event(kind: &'static str, source: &'static str, details: Value) {
    let mut data = evidence();
    let mut event = json!({"time":timestamp(),"kind":kind,"source":source});
    if let (Some(target), Value::Object(details)) = (event.as_object_mut(), details) {
        for (key, value) in details {
            target.insert(key, value);
        }
    }
    if data.core_lifecycle.len() >= 48 {
        data.core_lifecycle.pop_front();
    }
    data.core_lifecycle.push_back(event);
}

pub fn core_started(pid: u32, source: &'static str) {
    {
        evidence().core_pid = Some(pid);
    }
    core_event("started", source, json!({"pid":pid}));
}

pub fn log_events<'a>(lines: impl DoubleEndedIterator<Item = &'a str>) -> Vec<Value> {
    let mut events = lines
        .rev()
        .filter_map(|line| {
            let lower = line.to_ascii_lowercase();
            let kind = if lower.contains("mihomo shutting down") {
                "mihomo_shutdown"
            } else if lower.contains("panic") {
                "panic"
            } else if lower.contains("segmentation fault") || lower.contains("segfault") {
                "segfault"
            } else if lower.contains("out of memory") || lower.contains("oom") {
                "out_of_memory"
            } else if lower.contains("level=fatal") || lower.contains("fatal") {
                "fatal"
            } else if lower.contains("level=error") || lower.contains("[error]") {
                "error"
            } else if lower.contains("level=warning") || lower.contains("warning") {
                "warning"
            } else {
                return None;
            };
            let timestamp = line
                .strip_prefix("time=\"")
                .and_then(|value| value.split_once('"'))
                .map(|(value, _)| value)
                .filter(|value| {
                    !value.is_empty()
                        && value.len() <= 64
                        && value.bytes().all(|b| {
                            b.is_ascii_digit()
                                || matches!(b, b'-' | b':' | b'T' | b'.' | b'+' | b'Z' | b' ')
                        })
                });
            Some(json!({"kind":kind,"at":timestamp}))
        })
        .take(12)
        .collect::<Vec<_>>();
    events.reverse();
    events
}

pub fn record_exit(mut record: Value) -> Value {
    let mut data = evidence();
    record["observed_at"] = json!(timestamp());
    record["active"] = json!(data.active.values().collect::<Vec<_>>());
    record["active_tasks"] = json!(data.active_details.values().collect::<Vec<_>>());
    record["core_pid"] = json!(data.core_pid);
    record["core_lifecycle"] = json!(data.core_lifecycle);
    let pid = data.core_pid;
    let code = record["code"].clone();
    let signal = record["signal"].clone();
    let source = if record["kind"].as_str() == Some("requested") {
        "engine.stop"
    } else {
        "engine.poll"
    };
    data.exit = Some(record.clone());
    data.core_pid = None;
    drop(data);
    core_event(
        "exit_observed",
        source,
        json!({"pid":pid,"code":code,"signal":signal}),
    );
    record
}

tokio::task_local! {
    static ATTEMPTS:std::cell::Cell<u32>;
    static STAGE:std::cell::Cell<Option<&'static str>>;
}
pub fn stage(value: &'static str) {
    let _ = STAGE.try_with(|s| s.set(Some(value)));
}
pub fn retry() {
    let _ = ATTEMPTS.try_with(|n| n.set(n.get() + 1));
}
pub async fn track<T>(
    kind: &'static str,
    scheduled: bool,
    operation: impl Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    let mut task = Task::start(kind, scheduled);
    task.stage(match kind {
        "update_check" => "discovery",
        "delay" => "measure",
        "geo" | "subscription" => "download",
        _ => kind,
    });
    let result = task.run(operation).await;
    task.result(&result);
    result
}

#[derive(Debug)]
pub struct Task {
    kind: &'static str,
    id: u64,
    started: Instant,
    row: Value,
}
impl Task {
    pub fn start(kind: &'static str, scheduled: bool) -> Self {
        let mut data = evidence();
        data.sequence += 1;
        let id = data.sequence;
        data.active.insert(id, kind);
        data.active_details.insert(
            id,
            json!({"id":id,"kind":kind,"started_at":timestamp(),
                "trigger":if scheduled{"scheduled"}else{"manual"}}),
        );
        Self {
            kind,
            id,
            started: Instant::now(),
            row: json!({"started_at":timestamp(),"trigger":if scheduled{"scheduled"}else{"manual"},"outcome":"cancelled"}),
        }
    }
    pub async fn run<T>(&mut self, operation: impl Future<Output = T>) -> T {
        let (result, retries, last_stage) = STAGE
            .scope(
                std::cell::Cell::new(None),
                ATTEMPTS.scope(std::cell::Cell::new(0), async {
                    (
                        operation.await,
                        ATTEMPTS.with(|n| n.get()),
                        STAGE.with(|s| s.get()),
                    )
                }),
            )
            .await;
        if let Some(stage) = last_stage {
            self.stage(stage);
        }
        self.row["retries"] = json!(retries);
        result
    }
    pub fn stage(&mut self, stage: &'static str) {
        self.row["stage"] = json!(stage);
        if let Some(active) = evidence().active_details.get_mut(&self.id) {
            active["stage"] = json!(stage);
        }
    }
    pub fn finish(mut self, outcome: &'static str) {
        self.row["outcome"] = json!(outcome);
    }
    pub fn result<T>(mut self, result: &anyhow::Result<T>) {
        if let Err(error) = result {
            self.row["cause"] = cause(error);
            if let Some(restore) = error.downcast_ref::<crate::geodata::Restore>() {
                self.row["recovery"] = json!(restore);
                self.stage("install");
            }
            if let Some(recovery) = error.downcast_ref::<crate::config::documents::Recovery>() {
                self.row["recovery"] = json!(recovery);
            }
            if let Some(detail) = crate::config::documents::FailureDetails::from_error(error) {
                self.row["detail"] = json!(detail);
            }
            self.finish("failed");
        } else {
            self.finish("succeeded");
        }
    }
}
impl Drop for Task {
    fn drop(&mut self) {
        self.row["elapsed_ms"] = json!(self.started.elapsed().as_millis());
        let mut data = evidence();
        data.active.remove(&self.id);
        data.active_details.remove(&self.id);
        let rows = data.history.entry(self.kind).or_default();
        if rows.len() >= 6 {
            rows.pop_front();
        }
        rows.push_back(self.row.take());
    }
}

fn status_code(error: &anyhow::Error) -> Option<u16> {
    error.to_string().split("HTTP ").skip(1).find_map(|detail| {
        let code = detail.get(..3)?.parse::<u16>().ok()?;
        (400..600).contains(&code).then_some(code)
    })
}

pub fn cause(error: &anyhow::Error) -> Value {
    let io = error
        .chain()
        .find_map(|e| e.downcast_ref::<std::io::Error>());
    let http = error
        .chain()
        .find_map(|e| e.downcast_ref::<reqwest::Error>());
    json!({"io_kind":io.map(|e|format!("{:?}",e.kind())),"os_code":io.and_then(std::io::Error::raw_os_error),
        "http_status":http.and_then(|e|e.status()).map(|s|s.as_u16()).or_else(||status_code(error)),
        "timeout":error.is::<tokio::time::error::Elapsed>()||http.is_some_and(reqwest::Error::is_timeout)
            ||io.is_some_and(|e|e.kind()==std::io::ErrorKind::TimedOut)})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_tasks_keep_stage_without_provider_text() {
        for _ in 0..9 {
            let mut task = Task::start("fixture", true);
            task.stage("reload");
            task.result(&Err::<(), _>(
                anyhow::anyhow!("https://example.invalid/private-token")
                    .context(crate::config::documents::Recovery::FilesFailed),
            ));
        }
        let report = snapshot();
        let rows = report["tasks"]["fixture"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[5]["stage"], "reload");
        assert_eq!(rows[5]["recovery"], "files_failed");
        assert!(!report.to_string().contains("private-token"));
    }
    #[test]
    fn exit_tail_and_http_status_never_copy_raw_provider_details() {
        let codes = error_tail(
            [
                "level=info ok",
                "[ERROR] token=private permission denied",
                "level=fatal timeout",
            ]
            .into_iter(),
        );
        assert_eq!(codes, ["permission_denied", "timeout"]);
        let cause = cause(&anyhow::anyhow!("订阅服务器返回 HTTP 403 private"));
        assert_eq!(cause["http_status"], 403);
        assert!(!cause.to_string().contains("private"));
    }

    #[test]
    fn log_events_keep_only_bounded_safe_categories() {
        let events = log_events(
            [
                "time=\"2026-12-20T22:09:42+08:00\" level=warning msg=\"Mihomo shutting down\"",
                "time=\"2026-12-20T22:09:43+08:00\" level=error msg=\"secret-token\"",
                "time=\"bad-secret-value\" level=error msg=\"injected\"",
            ]
            .into_iter(),
        );
        assert_eq!(events[0]["kind"], "mihomo_shutdown");
        assert_eq!(events[1]["kind"], "error");
        assert_eq!(events[2]["kind"], "error");
        assert!(events[2]["at"].is_null());
        assert!(
            !serde_json::to_string(&events)
                .unwrap()
                .contains("secret-token")
        );
        assert!(
            !serde_json::to_string(&events)
                .unwrap()
                .contains("bad-secret-value")
        );
    }

    #[tokio::test]
    async fn tasks_keep_retry_counts_separate() {
        let task = track("retry_fixture", true, async {
            retry();
            stage("apply");
            Ok(())
        });
        let other = track("no_retry_fixture", false, async { Ok(()) });
        let (a, b) = tokio::join!(task, other);
        a.unwrap();
        b.unwrap();
        let data = snapshot();
        assert_eq!(data["tasks"]["retry_fixture"][0]["stage"], "apply");
        assert_eq!(data["tasks"]["retry_fixture"][0]["retries"], 1);
        assert_eq!(data["tasks"]["no_retry_fixture"][0]["retries"], 0);
    }

    #[test]
    fn reconnect_preserves_previous_failure() {
        let mut stream = Stream::default();
        stream.opened();
        stream.failed("read");
        assert!(!stream.connected);
        stream.opened();
        assert_eq!(stream.reconnect_count, 1);
        assert_eq!(stream.last_error, Some("read"));
    }
}
