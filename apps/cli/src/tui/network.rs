use super::{
    form::{self, Form},
    model::{Page, State},
    render,
};
use crate::messages;
use anyhow::{Context, Result, ensure};
use clash_client_core::config::Language;
use clash_client_core::network_tools::{MEGABYTE, Options, Report, Tool};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Editor {
    Parameters(Tool),
    Export,
}

pub(super) struct Export {
    path: std::path::PathBuf,
    report: Report,
}

impl Export {
    pub fn save(self) -> Result<String> {
        let command = format!("network {}", self.report.tool.id());
        let value = crate::output::redact(serde_json::to_value(self.report)?);
        crate::output::save(&self.path, &command, &value)?;
        Ok(self.path.display().to_string())
    }
}

pub(super) fn refresh_result(state: &mut State) {
    match &state.network_outcome {
        Some(Ok(report)) => state.network_results = report.lines_in(state.language),
        Some(Err(error)) => {
            let language = state.language;
            let label = language.text("检查失败", "Check failed");
            let detail = check_error_detail(error, language);
            state.network_results = vec![format!("{label} · {detail}")];
            state.selected = 0;
        }
        None => {
            if let Some(progress) = &state.network_progress {
                state.network_results = progress.lines_in(state.language);
            }
        }
    }
}

pub(super) fn relocalize_result(state: &mut State, width: usize) {
    if state.network_outcome.is_some() || state.network_progress.is_some() {
        let previous = rows(state, width);
        let anchor = previous.get(state.selected);
        refresh_result(state);
        restore_scroll(state, anchor, width);
    }
}

fn check_error_detail(error: &anyhow::Error, language: Language) -> String {
    let detail = crate::output::localized_error(error, language);
    let context = if error.is::<crate::backend::Unavailable>() {
        Some((
            "存活的后台暂时不可达，请先保留排障现场",
            "The running backend is temporarily unreachable; preserve the diagnostic state",
        ))
    } else if error.is::<tokio::time::error::Elapsed>() {
        Some((
            "读取当前用户后台状态超过 5 秒",
            "Reading the current user's backend status exceeded 5 seconds",
        ))
    } else {
        None
    };
    if let Some((chinese, english)) = context
        && let Some(cause) = [chinese, english]
            .into_iter()
            .find_map(|prefix| detail.strip_prefix(prefix)?.strip_prefix(": "))
    {
        return format!("{}: {cause}", language.text(chinese, english));
    }
    detail
}

pub(super) fn export_failure(error: &anyhow::Error, language: Language) -> String {
    if language == Language::SimplifiedChinese {
        return format!("导出失败，路径和报告保留：{error:#}");
    }
    let detail = error
        .chain()
        .map(|cause| {
            let message = cause.to_string();
            if message == "无效文件路径" {
                return "Invalid file path".into();
            }
            let Some((context, path)) = message.split_once('：') else {
                return message;
            };
            let translated = match context {
                "无法创建文件目录" => "Could not create the directory",
                "无法创建保存临时文件" => "Could not create a temporary file for",
                "写入文件失败" => "Could not write the file",
                "同步文件失败" => "Could not sync the file",
                "保存文件失败" => "Could not save the file",
                _ => return message,
            };
            format!("{translated}: {path}")
        })
        .collect::<Vec<_>>()
        .join(": ");
    format!("Export failed; path and report retained: {detail}")
}

pub(super) fn title(tool: Tool, language: Language) -> &'static str {
    language.text(
        tool.title(),
        match tool {
            Tool::Website => "Website check",
            Tool::Dns => "DNS lookup",
            Tool::Phase => "Connection timing",
            Tool::Family => "IPv4 / IPv6",
            Tool::Tls => "TLS certificate",
            Tool::Stability => "Stability",
            Tool::Udp => "UDP port",
            Tool::Ping => "Ping",
            Tool::Trace => "Traceroute",
            Tool::Download => "Download speed",
            Tool::Tcp => "TCP port",
            Tool::Http => "HTTP check",
            Tool::Route => "Node route",
        },
    )
}

pub(super) fn hint(tool: Tool, language: Language) -> &'static str {
    language.text(
        tool.hint(),
        match tool {
            Tool::Website => {
                "Check resolution, response, timing, address families, certificate, and HTTP."
            }
            Tool::Dns => "Compare system and core DNS records, TTLs, and response codes.",
            Tool::Phase => {
                "Measure the outbound connection, TLS, and first-byte timing separately."
            }
            Tool::Family => "Connect to each target address family through the proxy.",
            Tool::Tls => "Check the TLS handshake and certificate without an HTTP request.",
            Tool::Stability => {
                "Repeat requests; compare the first connection with average and jitter."
            }
            Tool::Udp => "Send a probe to the DNS server through the core's UDP relay.",
            Tool::Ping => "Measure ICMP round trips and loss through the system network.",
            Tool::Trace => "Trace hops through the system network; some may not respond.",
            Tool::Download => "Measure single-connection speed until the size or time limit.",
            Tool::Tcp => "Connect to a port through the current route and check for a response.",
            Tool::Http => {
                "Inspect status, timing, redirects, and security headers; credentials are hidden."
            }
            Tool::Route => "Show the path to the current node and a reference path back.",
        },
    )
}

pub(super) fn editor(tool: Tool, target: &str, options: &Options, language: Language) -> Form {
    let path = format!("network {}", tool.id());
    let mut editor = Form::new_in(
        form::commands().find(|spec| spec.path == path).unwrap(),
        language,
    );
    editor.network = Some(Editor::Parameters(tool));
    editor.fields.retain(|field| field.option != Some("output"));
    for field in &mut editor.fields {
        let (label, value) = match field.option {
            None => (
                match tool {
                    Tool::Dns => language.text("域名", "Domain"),
                    Tool::Udp => language.text("DNS 服务器", "DNS server"),
                    Tool::Tcp => language.text("主机与端口", "Host and port"),
                    _ => language.text("目标", "Target"),
                },
                target.to_owned(),
            ),
            Some("count") => (
                language.text("次数（1～20）", "Count (1–20)"),
                options.count.to_string(),
            ),
            Some("interval-ms") => (
                language.text("间隔（100～5000 毫秒）", "Interval (100–5000 ms)"),
                options.interval_ms.to_string(),
            ),
            Some("seconds") => (
                language.text("时限（1～60 秒）", "Timeout (1–60 seconds)"),
                options.seconds.to_string(),
            ),
            Some("max-bytes") => (
                language.text("流量上限（1～1000 MB）", "Size limit (1–1000 MB)"),
                (options.max_bytes / MEGABYTE).to_string(),
            ),
            Some("max-hops") => (
                language.text("最大跳数（1～30）", "Maximum hops (1–30)"),
                options.max_hops.to_string(),
            ),
            Some("type") => (
                language.text("记录类型", "Record type"),
                options.record_type.clone(),
            ),
            Some("method") => (
                language.text("HTTP 方法", "HTTP method"),
                options.method.clone(),
            ),
            _ => unreachable!(),
        };
        field.label = label.into();
        field.value = value;
        let choices: &[&str] = match field.option {
            Some("type") => &[
                "ADDR", "A", "AAAA", "CNAME", "MX", "TXT", "NS", "SOA", "PTR", "CAA",
            ],
            Some("method") => &["HEAD", "GET", "OPTIONS"],
            _ => &[],
        };
        field.choices = choices
            .iter()
            .map(|value| ((*value).into(), (*value).into()))
            .collect();
    }
    editor
}

pub(super) fn export_editor(language: Language) -> Form {
    let mut editor = Form::new_in(
        form::commands()
            .find(|spec| spec.path == "network dns")
            .unwrap(),
        language,
    );
    editor.network = Some(Editor::Export);
    editor.fields.retain(|field| field.option == Some("output"));
    editor.fields[0].label = language.text("JSON 文件", "JSON file").into();
    editor.fields[0].value = "cor-network-report.json".into();
    editor
}

pub(super) fn prepare_export(state: &State) -> Result<Export> {
    let language = state.language;
    ensure!(
        !state.demo,
        "{}",
        language.text("演示模式不写入文件", "Demo mode does not write files")
    );
    let editor = state
        .form
        .as_ref()
        .context(language.text("没有正在编辑的导出路径", "No export path is being edited"))?;
    ensure!(
        state.page == Page::Network && editor.network == Some(Editor::Export),
        "{}",
        language.text(
            "请从网络页导出当前结果",
            "Export the current result from the Network page"
        )
    );
    let path = editor.fields[0].value.trim();
    ensure!(
        !path.is_empty(),
        "{}",
        language.text("请输入 JSON 文件路径", "Enter a JSON file path")
    );
    Ok(Export {
        path: crate::backend::absolute(path)?,
        report: state
            .network_report()
            .cloned()
            .context(language.text("没有可导出的检查报告", "No report is available to export"))?,
    })
}

pub(super) fn apply(state: &mut State) -> Result<()> {
    let language = state.language;
    let editor = state.form.as_ref().context(language.text(
        "没有正在编辑的工具参数",
        "No tool parameters are being edited",
    ))?;
    ensure!(
        state.page == Page::Network
            && editor.network == Some(Editor::Parameters(Tool::ALL[state.network_tool])),
        "{}",
        language.text(
            "工具已变化，请重新编辑参数",
            "The tool changed; edit its parameters again"
        )
    );
    let mut options = Options::default();
    let mut target = String::new();
    for field in &editor.fields {
        let value = field.value.trim();
        let parse_error = || {
            format!(
                "{}{}",
                field.label,
                language.text("必须填写有效整数", " must be a valid integer")
            )
        };
        match field.option {
            None => target = value.to_owned(),
            Some("count") => options.count = value.parse().with_context(parse_error)?,
            Some("interval-ms") => options.interval_ms = value.parse().with_context(parse_error)?,
            Some("seconds") => options.seconds = value.parse().with_context(parse_error)?,
            Some("max-bytes") => {
                options.max_bytes = value
                    .parse::<u64>()
                    .with_context(parse_error)?
                    .saturating_mul(MEGABYTE);
            }
            Some("max-hops") => options.max_hops = value.parse().with_context(parse_error)?,
            Some("type") => options.record_type = value.to_ascii_uppercase(),
            Some("method") => options.method = value.to_ascii_uppercase(),
            _ => unreachable!(),
        }
    }
    let tool = Tool::ALL[state.network_tool];
    ensure!(
        !tool.needs_target() || !target.is_empty() && target.len() <= 256,
        "{}",
        language.text(
            "目标不能为空且最多 256 字节",
            "Target must contain 1–256 bytes"
        )
    );
    options.validate_for_language(language)?;
    state.network_options = options;
    state.query = target;
    state.keep_network_target();
    state.selected = 0;
    state.clear_network_outcome();
    state.form = None;
    state.message = Some(
        language
            .text(
                "参数仅本页生效；Enter 开始检查",
                "Parameters apply here; press Enter to run",
            )
            .into(),
    );
    Ok(())
}

pub(super) fn summary(tool: Tool, options: &Options, language: Language) -> String {
    match tool {
        Tool::Website => messages::tui_network_website(language).into(),
        Tool::Dns => messages::tui_dns_record(language, &options.record_type),
        Tool::Stability => messages::tui_network_stability(
            language,
            options.count,
            options.interval_ms,
            options.seconds,
        ),
        Tool::Ping => messages::tui_network_requests(language, options.count),
        Tool::Trace | Tool::Route => messages::tui_network_trace(language, options.max_hops),
        Tool::Download => {
            messages::tui_network_download(language, options.max_bytes / MEGABYTE, options.seconds)
        }
        Tool::Http => messages::tui_network_http(language, &options.method, options.seconds),
        _ => messages::tui_network_timeout(language, options.seconds),
    }
}

pub(super) struct Row {
    pub text: String,
    entry: usize,
    offset: usize,
}

pub(super) fn rows(state: &State, width: usize) -> Vec<Row> {
    state
        .network_results
        .iter()
        .enumerate()
        .flat_map(|(entry, text)| {
            let mut offset = 0;
            render::wrap(text, width).into_iter().map(move |text| {
                let row = Row {
                    offset,
                    entry,
                    text,
                };
                offset += row.text.chars().count();
                row
            })
        })
        .collect()
}

pub(super) fn scroll(state: &mut State, width: usize, down: bool) {
    let limit = rows(state, width).len().saturating_sub(1);
    state.selected = if down {
        state.selected.saturating_add(1).min(limit)
    } else {
        state.selected.min(limit).saturating_sub(1)
    };
}

pub(super) fn resize(state: &mut State, old_width: usize, new_width: usize) {
    let old = rows(state, old_width);
    restore_scroll(state, old.get(state.selected), new_width);
}

fn restore_scroll(state: &mut State, anchor: Option<&Row>, width: usize) {
    let Some(anchor) = anchor else {
        state.selected = 0;
        return;
    };
    state.selected = rows(state, width)
        .iter()
        .rposition(|row| {
            row.entry < anchor.entry || row.entry == anchor.entry && row.offset <= anchor.offset
        })
        .unwrap_or(0);
}
