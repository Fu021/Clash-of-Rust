use anyhow::Result;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::ExitStatus,
    time::Instant,
};

pub(super) struct Trace {
    started_at: String,
    started: Instant,
    stage_started: Instant,
    stage: &'static str,
    stages: Vec<Value>,
    restore_network: bool,
    saved_proxy_mode: crate::engine::ProxyMode,
    claude_protection: bool,
    probe_attempts: u32,
    last_failed_probe: Option<Value>,
    process_exit: Option<Value>,
    cleanup: Option<Value>,
}

#[derive(Debug)]
pub(super) struct NetworkStage(pub(super) &'static str, pub(super) &'static str);

impl std::fmt::Display for NetworkStage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.1)
    }
}

impl Trace {
    pub(super) fn new(settings: &crate::config::Settings, restore_network: bool) -> Self {
        let started = Instant::now();
        Self {
            started_at: clash_client_core::support::timestamp(),
            started,
            stage_started: started,
            stage: "prepare",
            stages: Vec::new(),
            restore_network,
            saved_proxy_mode: settings.proxy_mode,
            claude_protection: settings.claude_protection.is_some(),
            probe_attempts: 0,
            last_failed_probe: None,
            process_exit: None,
            cleanup: None,
        }
    }

    fn end_stage(&mut self) {
        self.stages.push(json!({
            "stage":self.stage,
            "start_ms":(self.stage_started - self.started).as_millis(),
            "elapsed_ms":self.stage_started.elapsed().as_millis()
        }));
    }

    pub(super) fn stage(&mut self, stage: &'static str) {
        self.end_stage();
        self.stage = stage;
        self.stage_started = Instant::now();
    }

    pub(super) fn probe(&mut self, stage: &'static str, error: Option<&anyhow::Error>) {
        self.probe_attempts += 1;
        if let Some(error) = error {
            self.last_failed_probe = Some(json!({"stage":stage,"cause":cause(error)}));
        }
    }

    pub(super) fn process_exit(&mut self, status: ExitStatus) {
        #[cfg(unix)]
        let signal = {
            use std::os::unix::process::ExitStatusExt;
            status.signal()
        };
        #[cfg(not(unix))]
        let signal: Option<i32> = None;
        self.process_exit = Some(json!({"code":status.code(),"signal":signal}));
    }

    pub(super) fn cleanup(&mut self, result: &Result<()>) {
        self.cleanup = Some(match result {
            Ok(()) => json!({"state":"succeeded"}),
            Err(error) => json!({"state":"failed","cause":cause(error)}),
        });
    }

    pub(super) async fn finish(mut self, root: PathBuf, result: &Result<()>) -> Result<()> {
        self.end_stage();
        let failure = result.as_ref().err();
        let record = json!({
            "schema":1,
            "version":crate::VERSION,
            "started_at":self.started_at,
            "elapsed_ms":self.started.elapsed().as_millis(),
            "restore_network":self.restore_network,
            "saved_proxy_mode":self.saved_proxy_mode,
            "claude_protection":self.claude_protection,
            "background_requested":std::env::args_os().any(|arg|arg=="--background"),
            "update_restart":std::env::args_os().any(|arg|arg=="--update-result"),
            "state":if failure.is_some() {"failed"} else {"succeeded"},
            "failed_stage":failure.map(|_|self.stage),
            "cause":failure.map(cause),
            "stages":self.stages,
            "controller_checks":self.probe_attempts,
            "last_failed_controller_check":self.last_failed_probe,
            "process_exit":self.process_exit,
            "cleanup":self.cleanup
        });
        let save_failure = failure.is_some();
        tokio::task::spawn_blocking(move || save(&root, &record, save_failure)).await?
    }
}

fn cause(error: &anyhow::Error) -> Value {
    let io = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>());
    let mut diagnostic = json!({
        "io_kind":io.map(|cause|format!("{:?}",cause.kind())),
        "os_code":io.and_then(std::io::Error::raw_os_error),
        "http_status":crate::api::response_status(error),
        "explicit_timeout":error.downcast_ref::<tokio::time::error::Elapsed>().is_some()
            || io.is_some_and(|cause|cause.kind()==std::io::ErrorKind::TimedOut),
    });
    if let Some(stage) = error.downcast_ref::<NetworkStage>() {
        diagnostic["network_stage"] = json!(stage.0);
    }
    #[cfg(target_os = "macos")]
    if let Some(ipc) = error.downcast_ref::<crate::platform::macos::service::ExchangeStage>() {
        diagnostic["helper_operation"] = json!(ipc.operation);
        diagnostic["helper_stage"] = json!(ipc.stage);
    }
    if error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<reqwest::Error>())
        .any(reqwest::Error::is_timeout)
    {
        diagnostic["explicit_timeout"] = json!(true);
    }
    diagnostic
}

fn save(root: &Path, record: &Value, failed: bool) -> Result<()> {
    let bytes = serde_json::to_vec(record)?;
    let failure = if failed {
        crate::config::atomic_write(&root.join("core-startup.failure.json"), &bytes)
    } else {
        Ok(())
    };
    let latest = crate::config::atomic_write(&root.join("core-startup.json"), &bytes);
    failure.and(latest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn successful_retry_keeps_failed_stage_without_persisting_raw_errors() {
        let root = tempfile::tempdir().unwrap();
        let settings = crate::config::Settings::default();
        let mut first = Trace::new(&settings, true);
        first.stage("prepare_tun_session");
        let failure = Err(anyhow::Error::new(std::io::Error::from_raw_os_error(35))
            .context("private-subscription-url"));
        first
            .finish(root.path().to_owned(), &failure)
            .await
            .unwrap();
        Trace::new(&settings, true)
            .finish(root.path().to_owned(), &Ok(()))
            .await
            .unwrap();
        let report = clash_client_core::support::collect(root.path(), None);
        let local = &report["local_evidence"];
        assert_eq!(local["core_startup"]["data"]["state"], "succeeded");
        let failed = &local["last_core_startup_failure"]["data"];
        assert_eq!(failed["failed_stage"], "prepare_tun_session");
        assert_eq!(failed["cause"]["os_code"], 35);
        assert!(!report.to_string().contains("private-subscription-url"));
    }
}
