use crate::args::Args;
use anyhow::{Result, ensure};
use clash_client_core::config::{Language, Profile};
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};
mod human;
pub(crate) use clash_client_core::support::redact;

pub(crate) fn writes_json(args: &Args) -> bool {
    args.get("output").is_some() || args.flag("json") || args.flag("jsonl")
}

pub(crate) fn profile_list_name<'a>(args: &Args, profile: &'a Profile) -> &'a str {
    if writes_json(args) {
        &profile.name
    } else {
        profile.display_name(args.language())
    }
}

pub(crate) fn profile_list_matches(args: &Args, profile: &Profile, filter: &str) -> bool {
    profile.id.contains(filter) || profile.matches_name(profile_list_name(args, profile), filter)
}

pub(crate) fn localized_error(error: &anyhow::Error, language: Language) -> String {
    error
        .chain()
        .map(|cause| {
            let message = cause.to_string();
            let translated = clash_client_core::error_message::localize(&message, language);
            if translated != message {
                translated.into_owned()
            } else {
                clash_client_runtime::update::localize_check_error(&message, language).into_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(": ")
}

pub fn download_progress(
    progress: &clash_client_core::update::Progress,
    language: clash_client_core::config::Language,
) -> String {
    human::download_progress(progress, language)
}

pub fn emit(args: &Args, value: Value) -> Result<()> {
    let value = if args.flag("show-secrets") {
        value
    } else {
        redact(value)
    };
    if let Some(path) = args.get("output") {
        save(&crate::backend::absolute(path)?, &args.path, &value)?;
        if !args.flag("quiet") {
            eprintln!("{}{path}", args.language().text("已保存：", "Saved: "));
        }
        if needs_failure_hint(args, &value) {
            crate::diagnostics::failure_hint(Some(args));
        }
        return Ok(());
    }
    write_output(&mut std::io::stdout().lock(), args, &value)?;
    if needs_failure_hint(args, &value) {
        crate::diagnostics::failure_hint(Some(args));
    }
    Ok(())
}

pub(crate) fn save(path: &std::path::Path, command: &str, value: &Value) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(&json!({"schema":1,"command":command,"data":value}))?;
    clash_client_core::config::atomic_write(path, &bytes)
}

fn needs_failure_hint(args: &Args, value: &Value) -> bool {
    if args.path.starts_with("network ") && value.get("entries").is_some() {
        return value["status"].as_str() != Some("complete");
    }
    if args.path == "service status"
        && ["config_error", "service_error", "backend_error"]
            .into_iter()
            .any(|key| value[key].as_str().is_some_and(|error| !error.is_empty()))
    {
        return true;
    }
    if matches!(args.path.as_str(), "status" | "stop" | "proxy")
        && let Some(fields) = value.as_object()
    {
        return fields.iter().any(|(key, item)| {
            key != "host_routes" && crate::diagnostics::has_failure(&json!({(key):item}))
        });
    }
    crate::diagnostics::has_failure(value)
}

fn write_output(out: &mut dyn Write, args: &Args, value: &Value) -> Result<()> {
    if writes_json(args) {
        serde_json::to_writer(
            &mut *out,
            &json!({"schema":1,"command":args.path,"data":value}),
        )?;
        writeln!(out)?;
    } else {
        human::write(out, args, value)?;
    }
    Ok(())
}

pub async fn confirm(args: &Args, message: &str) -> Result<()> {
    if args.flag("yes") {
        return Ok(());
    }
    let language = args.language();
    ensure!(
        std::io::stdin().is_terminal(),
        "{message}{}",
        language.text(
            "；非交互模式请明确传入 --yes",
            "; pass --yes in non-interactive mode"
        )
    );
    let answer = read_line(&format!("{message} [y/N] ")).await?;
    ensure!(
        matches!(answer.trim(), "y" | "Y" | "yes"),
        "{}",
        language.text("操作已取消", "Operation cancelled")
    );
    Ok(())
}

pub(crate) async fn read_line(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    std::io::stderr().flush()?;
    // Tokio stdin uses a blocking-pool read that cannot be cancelled. A plain
    // reader thread keeps Ctrl+C responsive and never delays runtime shutdown.
    let (sender, receiver) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("cor-confirm".into())
        .spawn(move || {
            let mut answer = String::new();
            let result = std::io::stdin().read_line(&mut answer).map(|_| answer);
            let _ = sender.send(result);
        })?;
    Ok(receiver.await??)
}

pub fn on_off(value: &str, language: clash_client_core::config::Language) -> Result<bool> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => anyhow::bail!(
            "{}",
            language.text("参数应为 on 或 off", "Expected on or off")
        ),
    }
}
pub fn page(args: &Args, rows: Vec<Value>) -> Result<Value> {
    let limit = args.number("limit", 100, 10_000)?;
    let offset = args.number("offset", 0, usize::MAX)?;
    let total = rows.len();
    Ok(
        json!({"total":total, "offset":offset, "items":rows.into_iter().skip(offset).take(limit).collect::<Vec<_>>() }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_errors_translate_known_protection_message_and_preserve_external_values() {
        use clash_client_core::config::Language;

        let error =
            anyhow::anyhow!(clash_client_core::protection::READ_ONLY_NOTICE).context("节点 東京");
        let english = localized_error(&error, Language::English);
        assert!(
            english.starts_with("节点 東京: Disable Claude protection first"),
            "{english}"
        );
        assert_eq!(
            localized_error(&error, Language::SimplifiedChinese),
            format!(
                "节点 東京: {}",
                clash_client_core::protection::READ_ONLY_NOTICE
            )
        );
        let unknown = anyhow::anyhow!("节点 東京");
        assert_eq!(localized_error(&unknown, Language::English), "节点 東京");
        let retry = anyhow::anyhow!("检查更新失败（已尝试 4 次）：校验文件格式无效: 東京")
            .context("节点 東京");
        assert_eq!(
            localized_error(&retry, Language::English),
            "节点 東京: Update check failed after 4 attempts: The checksum file is invalid: 東京"
        );
        let package = anyhow::anyhow!("permission denied").context("无法读取安装包");
        assert_eq!(
            localized_error(&package, Language::English),
            "Could not read the package: permission denied"
        );
        let invalid_rule = clash_client_core::rule_manager::parts("DOMAIN,,DIRECT")
            .err()
            .unwrap();
        assert_eq!(
            localized_error(&invalid_rule, Language::English),
            "Rule content cannot be empty"
        );
        assert_eq!(
            localized_error(&invalid_rule, Language::SimplifiedChinese),
            "规则内容不能为空"
        );
    }

    #[test]
    fn update_progress_uses_the_requested_language_and_preserves_the_node() {
        use clash_client_core::{config::Language, update::Progress};

        let progress = Progress {
            received: 1024,
            total: 2048,
            bytes_per_second: 512,
            route: "内核代理",
            outbound: Some("东京 Node A".into()),
        };
        let chinese = download_progress(&progress, Language::SimplifiedChinese);
        let english = download_progress(&progress, Language::English);
        assert!(chinese.contains("下载：1.0 KiB / 2.0 KiB"), "{chinese}");
        assert!(english.contains("Download: 1.0 KiB / 2.0 KiB"), "{english}");
        assert!(
            english.contains("Route: Core proxy · 东京 Node A"),
            "{english}"
        );
    }

    #[test]
    fn nested_configuration_credentials_are_removed_without_hiding_results() {
        let value = redact(
            json!({"secret":"controller","proxies":[{"name":"node","password":"pw","uuid":"key","private-key":"private"}],"source":"https://example.com/sub?token=key","latency":20}),
        );
        let text = value.to_string();
        for sensitive in ["controller", "\"pw\"", "\"key\"", "?token", "\"private\""] {
            assert!(!text.contains(sensitive), "{text}");
        }
        assert_eq!(value["latency"], 20);
    }

    fn render(command: &[&str], value: Value) -> String {
        render_in(command, value, "zh-CN")
    }

    fn render_in(command: &[&str], value: Value, language: &str) -> String {
        let args = crate::args::parse(
            command
                .iter()
                .map(|s| (*s).to_owned())
                .chain([format!("--lang={language}")]),
        )
        .unwrap();
        let mut out = Vec::new();
        write_output(&mut out, &args, &redact(value)).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn english_network_check_preserves_probe_errors_and_route_data() {
        let value = json!({
            "target":"http://example.test",
            "system_dns":{"success":true,"detail":"192.0.2.1、2001:db8::1"},
            "core_dns":{"success":false,"detail":"未查到目标地址"},
            "proxy":{"success":false,"detail":"端口不可连接：外部错误 東京"},
            "https":{"success":false,"detail":"外部 TLS 错误；東京"},
            "http":{"success":true,"detail":"HTTP 200 · 42 ms"},
            "response":{"success":true,"detail":"HTTP（HTTPS 不可达）"},
            "route":{"success":true,"detail":"東京节点 · 命中 DOMAIN (example.test)"}
        });
        let english = render_in(&["network", "check", "example.test"], value, "en");
        for line in [
            "Target: http://example.test",
            "System DNS: 192.0.2.1, 2001:db8::1",
            "Core DNS: No addresses found for the target",
            "Local proxy: Port unreachable: 外部错误 東京",
            "HTTPS: 外部 TLS 错误；東京",
            "HTTP: HTTP 200 · 42 ms",
            "Protocol: HTTP (HTTPS unreachable)",
            "Route: 東京节点 · 命中 DOMAIN (example.test)",
        ] {
            assert!(english.lines().any(|output| output == line), "{english}");
        }
    }

    #[test]
    fn claude_default_output_summarizes_and_details_preserve_source_evidence() {
        use clash_client_core::claude_check::{Environment, Evidence, Group, Report, Signal};

        let mut report = Report::new(Environment::Core, "test");
        let mut risk = Signal::new(
            Group::Dns,
            "DNS 地区",
            "地区不同",
            "示例解析器",
            Evidence::Measured,
            "",
        );
        risk.risk = true;
        report.signals.push(risk);
        report.signals.push(Signal::new(
            Group::Quality,
            "出口 IP 质量",
            "机房来源不一致",
            "示例数据源",
            Evidence::Inferred,
            "逐来源证据",
        ));
        let exported = json!({"normal":0,"risk":1,"clues":1,"report":report});
        let summary = render(&["claude", "check"], exported.clone());
        assert!(summary.contains("Claude 检测 · 1 项需关注"));
        assert!(summary.contains("出口 IP 质量：机房来源不一致"));
        assert!(summary.find("出口 IP 质量").unwrap() < summary.find("DNS 地区").unwrap());
        assert!(!summary.contains("逐来源证据"));
        let details = render(&["claude", "check", "--details"], exported.clone());
        assert!(details.contains("示例数据源") && details.contains("逐来源证据"));
        let browser = render(&["claude", "browser"], exported["report"].clone());
        assert!(browser.contains("cor claude browser --details"));
    }

    #[test]
    fn claude_route_summary_groups_domains_and_keeps_failures_visible() {
        use clash_client_core::claude_check::{Environment, Report, Route};

        let mut report = Report::new(Environment::Core, "test");
        report.routes = ["api.anthropic.com", "claude.ai", "claude.com"]
            .into_iter()
            .map(|host| Route {
                host: host.into(),
                chain: "节点 A".into(),
                ..Default::default()
            })
            .collect();
        report.routes.push(Route {
            host: "failed.example".into(),
            chain: "DIRECT".into(),
            ..Default::default()
        });
        let exported = json!({"report":report});
        let summary = render(&["claude", "check"], exported.clone());
        assert!(summary.contains("Claude 检测 · 1 项需关注"));
        assert!(summary.contains("Claude 域名选路：3 个域名 · 仅记录选路"));
        assert!(summary.contains("选路异常 · failed.example：异常线路 · 线路：DIRECT"));
        let details = render(&["claude", "check", "--details"], exported);
        for host in ["api.anthropic.com", "claude.ai", "claude.com"] {
            assert!(details.contains(host), "{host}");
        }
    }

    #[test]
    fn english_claude_summary_keeps_json_and_route_evidence_unchanged() {
        use clash_client_core::claude_check::{
            Environment, Evidence, Group, Report, Route, Signal,
        };

        let mut report = Report::new(Environment::Core, "test");
        report.signals.push(Signal::new(
            Group::Quality,
            "出口 IP 质量 · 203.0.113.12",
            "机房或托管网络：是 · 2 项待确认",
            "IPQuery、IPLogs",
            Evidence::Inferred,
            "已标记\n机房或托管网络：IPQuery 是、IPLogs 否",
        ));
        report.routes = ["api.anthropic.com", "claude.ai"]
            .into_iter()
            .map(|host| Route {
                host: host.into(),
                chain: "Node A".into(),
                ..Default::default()
            })
            .collect();
        report.routes.push(Route {
            host: "failed.example".into(),
            outcome: "连接失败".into(),
            ..Default::default()
        });
        let value = json!({"report": report});
        let english = render_in(&["claude", "check"], value.clone(), "en");
        assert!(english.contains("Claude check · Attention: 1"));
        assert!(english.contains(
            "Exit IP quality · 203.0.113.12: Datacenter or hosting: Yes · 2 unconfirmed"
        ));
        assert!(english.contains("Claude domain routes: 2 domains · Route recorded"));
        assert!(english.contains("Unexpected route · failed.example: Connection failed"));
        assert!(english.contains("Full report: cor claude check --details"));
        let details = render_in(&["claude", "check", "--details"], value.clone(), "en");
        assert!(details.contains("Observations:"));
        assert!(details.contains("Item: Exit IP quality · 203.0.113.12"));
        assert!(details.contains("Datacenter or hosting: IPQuery: Yes, IPLogs: No"));
        assert!(details.contains("Host: api.anthropic.com"));
        assert!(details.contains("Outcome: Connection failed"));
        let json_english = render_in(&["claude", "check", "--json"], value.clone(), "en");
        let json_chinese = render_in(&["claude", "check", "--json"], value, "zh-CN");
        assert_eq!(json_english, json_chinese);
    }

    #[test]
    fn service_output_separates_enabled_from_running_and_owner() {
        let value = json!({
            "installed":true,"enabled":true,"active":false,"main_pid":0,
            "owner_pid":123,"ownership":"detached","matches_current":true
        });
        let text = render(&["service", "status"], value.clone());
        assert!(text.contains("登录自启：已开启"), "{text}");
        assert!(text.contains("服务状态：未运行"), "{text}");
        assert!(text.contains("服务之外的 CLI 后台"), "{text}");
        let mut unknown = value;
        unknown["enabled"] = Value::Null;
        unknown["active"] = Value::Null;
        unknown["ownership"] = json!("unknown");
        unknown["service_error"] = json!("用户总线不可达");
        assert!(needs_failure_hint(
            &crate::args::parse(["service".into(), "status".into()]).unwrap(),
            &unknown,
        ));
        let text = render(&["service", "status"], unknown);
        assert!(text.contains("登录自启：未确认"), "{text}");
        assert!(text.contains("服务状态：未确认"), "{text}");
        assert!(text.contains("用户总线不可达"), "{text}");
    }

    #[test]
    fn unreadable_service_configuration_keeps_other_observations_and_diagnostics() {
        let value = json!({
            "installed":null,"matches_current":null,"enabled":true,"active":true,
            "main_pid":123,"owner_pid":123,"ownership":"service",
            "config_error":"无法读取 CLI 登录自启配置：Permission denied"
        });
        let args = crate::args::parse(["service".into(), "status".into()]).unwrap();
        assert!(needs_failure_hint(&args, &value));
        let text = render(&["service", "status"], value);
        assert!(text.contains("CLI 自启配置：未确认"), "{text}");
        assert!(text.contains("服务状态：运行中"), "{text}");
        assert!(text.contains("由登录服务管理"), "{text}");
        assert!(text.contains("Permission denied"), "{text}");
    }

    #[test]
    fn offline_list_output_discloses_its_source() {
        let value =
            json!({"items":[],"offset":0,"total":0,"offline":true,"source":"saved_profile"});
        let nodes = render(&["node", "list"], value.clone());
        assert!(nodes.contains("已保存订阅"), "{nodes}");
        assert!(nodes.contains("未测速"), "{nodes}");
        let connections = render(&["connection", "list"], value);
        assert!(connections.contains("没有活动连接"), "{connections}");
        let json = render(
            &["node", "list", "--json"],
            json!({"offline":true,"items":[]}),
        );
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap()["data"]["offline"],
            true
        );
    }

    #[test]
    fn update_handoff_and_result_have_distinct_output() {
        let handed_off = render(&["update", "install"], json!({"shutdown":true}));
        assert!(handed_off.contains("尚未确认安装完成"));
        assert!(handed_off.contains("cor update status"));
        let completed_install = render(
            &["update", "install"],
            json!({"state":"succeeded","version":"0.6.7","message":"已更新至 0.6.7；可用 cor start 启动后台","error":false}),
        );
        assert!(completed_install.contains("已更新至 0.6.7"));
        assert!(!completed_install.contains("尚未确认安装完成"));
        let finished = render(
            &["update", "status"],
            json!({"state":"succeeded","version":"0.6.7","message":"已更新至 0.6.7","error":false}),
        );
        assert!(finished.contains("已更新至 0.6.7"));
        assert!(!finished.contains("尚未确认"));
        let failed = render(
            &["update", "status"],
            json!({"state":"failed","version":"0.6.7","message":"安装授权已取消","error":true}),
        );
        assert!(failed.contains("安装授权已取消"));
    }

    #[test]
    fn update_check_reports_the_package_manager_for_native_installs() {
        for manager in ["dnf", "pacman"] {
            let text = render(
                &["update", "check"],
                json!({
                    "available": true,
                    "version": "0.8.0",
                    "preview": false,
                    "package": null,
                    "package_manager": manager,
                    "url": "https://example.test/release"
                }),
            );
            assert!(text.contains("发现正式版"));
            assert!(text.contains(manager));
            assert!(!text.contains("安装包"));
            if manager == "pacman" {
                assert!(text.contains("AUR"));
                assert!(text.contains("更新配方后运行 makepkg -si"));
            }
        }
    }

    #[test]
    fn update_interval_output_uses_minutes_or_disabled_while_json_keeps_the_number() {
        for (minutes, expected) in [(0, "已关闭"), (360, "360 分钟")] {
            let value = json!({"update_check_interval_minutes": minutes});
            let text = render(
                &["config", "get", "update_check_interval_minutes"],
                value.clone(),
            );
            assert!(text.contains("自动检查更新间隔"));
            assert!(text.contains(expected));
            let json = render(
                &["config", "get", "update_check_interval_minutes", "--json"],
                value.clone(),
            );
            let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed["data"], value);
        }
    }

    #[test]
    fn failed_group_tests_offer_network_recovery_without_changing_json() {
        let all_failed = json!({"节点 A": 0, "节点 B": 0});
        let human = render(&["node", "test", "--all"], all_failed.clone());
        assert!(human.contains("cor proxy off"));
        assert!(human.contains("cor diagnose --output cor-diagnose.json"));
        assert!(
            !render(&["node", "test", "--all"], json!({"A": 1, "B": 0})).contains("cor proxy off")
        );
        assert!(!render(&["node", "test", "A"], json!({"A": 0})).contains("cor proxy off"));
        let json = render(&["node", "test", "--all", "--json"], all_failed);
        assert!(!json.contains("cor proxy off"));
    }

    #[test]
    fn node_output_explains_groups_unknown_delays_timeouts_and_selection() {
        let value = json!({"offset":0,"total":5,"items":[
            {"name":"Auto","type":"URLTest","now":"德国01","members":2,"latency_ms":null,"selected":true},
            {"name":"DIRECT","type":"Direct","now":"","members":0,"latency_ms":null,"selected":false},
            {"name":"德国01","type":"AnyTLS","members":0,"latency_ms":140,"selected":false},
            {"name":"德国01-ipv6","type":"AnyTLS","members":0,"latency_ms":0,"selected":false},
            {"name":"美国01","type":"AnyTLS","members":0,"latency_ms":null,"selected":false}
        ]});
        let text = render(&["node", "list", "Proxy"], value.clone());
        for expected in [
            "策略组：Proxy",
            "自动测速",
            "当前选择",
            "当前",
            "140 ms",
            "超时",
            "未测速",
            "内置出站",
            "直连",
            "共 5 项",
        ] {
            assert!(text.contains(expected), "{text}");
        }
        for raw in ["latency_ms", "selected=", "null", "false", "URLTest"] {
            assert!(!text.contains(raw), "{text}");
        }
        for format in ["--json", "--jsonl"] {
            let line = render(&["node", "list", "Proxy", format], value.clone());
            assert_eq!(line.lines().count(), 1);
            let document: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(
                document,
                json!({"schema":1,"command":"node list","data":value})
            );
        }
    }

    #[test]
    fn english_lists_preserve_names_and_keep_json_language_independent() {
        let nodes = json!({"offset":0,"total":3,"items":[
            {"name":"自动组","type":"URLTest","now":"德国01","members":1,"selected":true},
            {"name":"德国01","type":"AnyTLS","members":0,"latency_ms":140},
            {"name":"美国01","type":"AnyTLS","members":0,"latency_ms":null}
        ]});
        let output = render_in(&["node", "list", "Proxy"], nodes.clone(), "en");
        for expected in [
            "Group: Proxy",
            "Automatic testing",
            "Selected",
            "Current",
            "德国01",
            "140 ms",
            "Not tested",
            "3 total",
        ] {
            assert!(output.contains(expected), "{expected}: {output}");
        }
        assert_eq!(
            render_in(&["node", "list", "--json"], nodes.clone(), "en"),
            render_in(&["node", "list", "--json"], nodes, "zh-CN")
        );
        let subscriptions = render_in(
            &["profile", "list"],
            json!([{"id":"example-id","name":"我的订阅","active":true,"source":"https://example.test","updated":0}]),
            "en",
        );
        for expected in ["[Current] 我的订阅", "ID: example-id", "1 subscriptions"] {
            assert!(subscriptions.contains(expected), "{subscriptions}");
        }
        let connections = render_in(
            &["connection", "show", "example"],
            json!({"name":"example.test:443","network":"tcp","id":"example","chain":["节点"],"upload_rate":null,"download_rate":0}),
            "en",
        );
        assert!(connections.contains("节点"), "{connections}");
        assert!(connections.contains("Not sampled"), "{connections}");
    }

    #[test]
    fn english_commands_show_status_and_preserve_diagnostic_evidence() {
        let started = render_in(
            &["start"],
            json!({
                "settings":{"active_profile":"id","run_mode":"rule","proxy_mode":"tun","mixed_port":7897},
                "profiles":[{"id":"id","name":"我的订阅"}]
            }),
            "en",
        );
        for expected in [
            "Core started",
            "Current subscription: 我的订阅",
            "Routing mode: Rule",
            "Proxy mode: TUN",
        ] {
            assert!(started.contains(expected), "{started}");
        }
        let service = render_in(
            &["service", "status"],
            json!({
                "installed":true,"enabled":true,"active":false,"ownership":"detached",
                "service_error":"Permission denied","matches_current":true
            }),
            "en",
        );
        for expected in [
            "Start at login: On",
            "Service status: Stopped",
            "CLI background outside service",
            "Query failed: Permission denied",
        ] {
            assert!(service.contains(expected), "{service}");
        }
        let update = render_in(
            &["update", "check"],
            json!({"available":true,"version":"0.8.0","package_manager":"pacman","url":"https://example.test"}),
            "en",
        );
        assert!(update.contains("Release found: 0.8.0"), "{update}");
        assert!(update.contains("makepkg -si"), "{update}");
        assert!(update.contains("use pacman"), "{update}");
        let diagnostics = render_in(
            &["diagnose"],
            json!({
                "dns_host":"example.test",
                "system_dns":{"Err":"resolver timeout"},
                "core_dns":{"Ok":["192.0.2.1"]},
                "http":{"error":"connection refused"},
                "proxy_environment":{"http":true},
                "tun_configuration":{"state":"observed","auto_route":true}
            }),
            "en",
        );
        for expected in [
            "System DNS: Failed: resolver timeout",
            "Current core DNS: 192.0.2.1",
            "Local proxy HTTP: Failed: connection refused",
            "HTTP_PROXY",
            "TUN configuration: Auto route=true",
        ] {
            assert!(diagnostics.contains(expected), "{diagnostics}");
        }
    }

    #[test]
    fn update_check_reports_incomplete_previews_with_or_without_a_stable_offer() {
        let mut result = json!({
            "available":true,"version":"0.8.0","preview":false,
            "url":"https://example.test","preview_check_incomplete":true
        });
        let render = |result| render_in(&["update", "check"], result, "en");
        let output = render(result.clone());
        assert!(output.contains("Release available: 0.8.0"), "{output}");
        assert!(output.contains("Pre-release check incomplete"), "{output}");

        result["preview_check_incomplete"] = json!(false);
        let output = render(result);
        assert!(output.contains("Release available: 0.8.0"), "{output}");
        assert!(!output.contains("Pre-release check incomplete"), "{output}");

        let output = render(json!({"available":false,"preview_check_incomplete":true}));
        assert!(output.contains("Pre-release check incomplete"), "{output}");
        assert!(!output.contains("No update is available"), "{output}");
    }

    #[test]
    fn english_network_report_translates_known_evidence_without_rewriting_external_values() {
        let output = render_in(
            &["network", "dns", "example.test"],
            json!({
                "target":"https://example.test",
                "entries":[
                    {"label":"系统 DNS","detail":"系统解析失败或超时","code":"dns_failed"},
                    {"label":"记录","detail":"TXT: 保留原文","code":"ok"}
                ]
            }),
            "en",
        );
        assert!(
            output.contains("System DNS: System DNS failed or timed out"),
            "{output}"
        );
        assert!(output.contains("Record: TXT: 保留原文"), "{output}");
    }

    #[test]
    fn readable_status_has_units_and_stopped_status_does_not_claim_a_live_route() {
        let status = render(
            &["status"],
            json!({"running":true,"owner":"daemon","mode":"rule","proxy":"tun","upload_rate":1024,"download_rate":1536,"protected":false}),
        );
        for expected in [
            "运行中",
            "CLI 后台",
            "规则",
            "TUN",
            "1.0 KiB/s",
            "1.5 KiB/s",
            "已关闭",
        ] {
            assert!(status.contains(expected), "{status}");
        }
        let stopped = render(&["status"], json!({"running":false,"owner":null}));
        assert_eq!(stopped, "内核：未运行\n");
        let setting = render(
            &["config", "get", "theme_mode"],
            json!({"theme_mode":"dark"}),
        );
        assert!(setting.contains("深色（dark）"));
    }

    #[test]
    fn english_status_keeps_route_context_and_external_tun_guidance() {
        let value = json!({
            "running":true,"owner":"daemon","mode":"rule","proxy":"tun",
            "route":["PROXY","Node A"],"node":"Node A",
            "upload_rate":1024,"download_rate":1536,"connections":1,"protected":false,
            "host_routes":{
                "scope":"current_network_namespace",
                "holder_scope":"current_user",
                "ipv4":{"state":"observed","interface":"Meta","kind":"tun"},
                "ipv6":{"state":"unknown"},
                "tun_holders":{"state":"complete","interfaces":{"Meta":[]}},
                "warnings":["tun_owner_unconfirmed"]
            }
        });
        let status = render_in(&["status"], value.clone(), "en");
        for expected in [
            "Core: Running · CLI background",
            "Proxy: TUN · Rule mode",
            "Reference route: PROXY → Node A",
            "cor connection list",
            "Claude protection: Off",
            "Download 1.5 KiB/s · Upload 1.0 KiB/s",
            "Traffic uses an external TUN",
            "sudo cor status --all-users",
            "cor diagnose --output cor-diagnose.json",
        ] {
            assert!(status.contains(expected), "{status}");
        }
        assert_eq!(
            render_in(&["status", "--json"], value.clone(), "en"),
            render_in(&["status", "--json"], value, "zh-CN")
        );
        assert_eq!(
            render_in(&["status"], json!({"running":false}), "en"),
            "Core: Stopped\n"
        );
    }

    #[test]
    fn status_distinguishes_reference_routes_from_real_connections() {
        let base = json!({
            "running":true,"owner":"daemon","mode":"rule","proxy":"tun",
            "route":["PROXY","AUTO","🇺🇸美国02-cn2"],"node":"🇺🇸美国02-cn2",
            "upload_rate":0,"download_rate":0,"connections":1,"protected":false
        });
        let rule = render(&["status"], base.clone());
        assert!(
            rule.contains("规则参考线路：PROXY → AUTO → 🇺🇸美国02-cn2"),
            "{rule}"
        );
        assert!(rule.contains("cor connection list"), "{rule}");
        let mut global = base.clone();
        global["mode"] = json!("global");
        global["route"] = json!(["GLOBAL", "🇺🇸美国02-cn2"]);
        let global = render(&["status"], global);
        assert!(
            global.contains("当前线路：GLOBAL → 🇺🇸美国02-cn2"),
            "{global}"
        );
        assert!(!global.contains("规则参考"), "{global}");
        let mut protected = base.clone();
        protected["protected"] = json!(true);
        protected["route"] = json!(["🇺🇸美国02-cn2"]);
        let protected = render(&["status"], protected);
        assert!(protected.contains("保护节点：🇺🇸美国02-cn2"), "{protected}");
        assert!(!protected.contains("规则参考线路"), "{protected}");
        let mut old_backend = base;
        old_backend["route"] = Value::Null;
        let old_backend = render(&["status"], old_backend);
        assert!(
            old_backend.contains("当前节点：🇺🇸美国02-cn2"),
            "{old_backend}"
        );
    }

    #[test]
    fn unavailable_route_evidence_does_not_trigger_a_general_failure_hint() {
        let args = crate::args::parse(vec!["status".into()]).unwrap();
        let value = json!({
            "running":true,
            "host_routes":{"ipv6_uplink":{"state":"unavailable"},"warnings":[]}
        });
        assert!(!needs_failure_hint(&args, &value));
        let mut failed = value.clone();
        failed["backend_error"] = json!("控制接口超时");
        assert!(needs_failure_hint(&args, &failed));
        let diagnose = crate::args::parse(vec!["diagnose".into()]).unwrap();
        assert!(needs_failure_hint(&diagnose, &value));
    }

    #[test]
    fn status_translates_known_backend_errors_only_in_human_output() {
        for (raw, expected) in [
            ("控制接口刷新超时", "Control interface refresh timed out"),
            ("上游原始错误", "上游原始错误"),
        ] {
            let value = json!({"running":null,"backend_error":raw});
            let human = render_in(&["status"], value.clone(), "en");
            assert!(human.contains(&format!("Error: {expected}")), "{human}");
            let exported = render_in(&["status", "--json"], value.clone(), "en");
            assert_eq!(
                serde_json::from_str::<Value>(&exported).unwrap()["data"],
                value
            );
        }
    }

    #[test]
    fn status_reports_external_tun_and_an_action_instead_of_route_sampling_noise() {
        let routes = json!({
            "scope":"current_network_namespace",
            "holder_scope":"current_user",
            "ipv4":{"state":"observed","interface":"Meta","kind":"tun"},
            "ipv6":{"state":"unknown"},
            "tun_holders":{
                "state":"complete","scope":"current_user",
                "interfaces":{"Meta":[]},"skipped_other_users":1
            },
            "warnings":["tun_owner_unconfirmed"]
        });
        let status = render(
            &["status"],
            json!({"running":false,"owner":null,"host_routes":routes}),
        );
        assert!(status.contains("外部 TUN"));
        assert!(status.contains("Meta"));
        assert!(status.contains("当前用户范围未发现持有进程"), "{status}");
        assert!(status.contains("sudo cor status --all-users"), "{status}");
        assert!(!status.contains("无法读取"), "{status}");
        assert!(status.contains("cor diagnose --output cor-diagnose.json"));
        assert!(!status.contains("ipv6"));
        assert!(!status.contains("未检测连通性"));
        let report = render(
            &["diagnose"],
            json!({
                "dns_host":"example.test",
                "system_dns":{"Ok":["192.0.2.1"]},
                "core_dns":null,
                "system_route_http":{"status":200,"millis":12,"url":"https://example.test","detail":"HTTP 200"},
                "http":null,
                "ipv4":null,
                "ipv6":null,
                "backend_error":"当前用户后台未运行",
                "host_routes":{"scope":"unsupported"},
                "proxy_environment":{"https":true}
            }),
        );
        for expected in [
            "example.test",
            "192.0.2.1",
            "不使用代理环境变量",
            "HTTP 200",
            "当前用户后台未运行",
            "HTTPS_PROXY",
        ] {
            assert!(report.contains(expected), "{report}");
        }
    }

    #[test]
    fn status_reports_a_root_tun_holder_without_claiming_who_enabled_it() {
        let status = render(
            &["status"],
            json!({
                "running":false,
                "host_routes":{
                    "scope":"current_network_namespace","observer_uid":1000,
                    "ipv4":{"state":"observed","interface":"Meta","kind":"tun"},
                    "ipv6":{"state":"unknown","reason":"route_unavailable"},
                    "tun_holders":{"state":"partial","interfaces":{
                        "Meta":[{"uid":0,"pid":42,"process":"mihomo"}]
                    }},
                    "warnings":["tun_owner_unconfirmed"]
                }
            }),
        );
        assert!(status.contains("root · PID 42"), "{status}");
        assert!(status.contains("持有进程"));
        assert!(!status.contains("开启者"));
        assert!(!status.contains("无可用示例路由"));
        assert!(!status.contains("IPv6 不可用"));
    }

    #[test]
    fn explicit_all_user_scan_shows_holders_even_when_this_instance_owns_tun() {
        let status = render(
            &["status", "--all-users"],
            json!({
                "running":true,"owner":"daemon","version":"0.6.7","proxy":"tun","mode":"rule",
                "profile":"sub","node":"Node","protected":false,"connections":1,
                "upload_rate":1,"download_rate":2,
                "host_routes":{
                    "scope":"current_network_namespace","holder_scope":"all_users",
                    "ipv4":{"state":"observed","interface":"Meta","kind":"tun"},
                    "ipv6":{"state":"unknown"},
                    "tun_holders":{"state":"complete","scope":"all_users","interfaces":{
                        "Meta":[{"uid":1000,"pid":42,"process":"mihomo"}]
                    }},
                    "warnings":[]
                }
            }),
        );
        assert!(status.contains("TUN 持有进程"), "{status}");
        assert!(status.contains("UID 1000 · PID 42"), "{status}");
    }

    #[test]
    fn status_tells_a_direct_local_port_from_a_routed_one() {
        let status = |direct: bool, lan_proxy_active: bool| {
            render(
                &["status"],
                json!({"running":true,"owner":"gui","proxy":"off","mode":"rule",
                    "port_direct":direct,"lan_proxy_active":lan_proxy_active,
                    "protected":false,"host_routes":{"warnings":[]}}),
            )
        };
        assert!(
            status(true, false).contains("本地端口直连"),
            "{}",
            status(true, false)
        );
        assert!(
            status(false, false).contains("仅本地代理端口"),
            "{}",
            status(false, false)
        );
        assert!(
            status(false, true).contains("仅端口代理（局域网共享）"),
            "{}",
            status(false, true)
        );
        let proxy_direct = render(
            &["proxy"],
            json!({"proxy":"off","port_direct":true,"lan_proxy_active":false,"host_routes":{"warnings":[]}}),
        );
        assert!(proxy_direct.contains("本地端口直连"), "{proxy_direct}");
        let proxy_lan = render(
            &["proxy"],
            json!({"proxy":"off","port_direct":false,"lan_proxy_active":true,"host_routes":{"warnings":[]}}),
        );
        assert!(
            proxy_lan.contains("仅端口代理（局域网共享）"),
            "{proxy_lan}"
        );
    }

    #[test]
    fn routine_status_omits_unavailable_samples_and_stop_does_not_claim_global_recovery() {
        let host_routes = json!({
            "scope":"current_network_namespace",
            "ipv4":{"state":"observed","interface":"eth0","kind":"other"},
            "ipv6":{"state":"unknown","reason":"route_unavailable"},
            "warnings":[]
        });
        for command in ["status", "proxy", "stop"] {
            let text = render(
                &[command],
                json!({"running":false,"proxy":"off","host_routes":host_routes}),
            );
            assert!(!text.contains("IPv6"), "{text}");
            assert!(!text.contains("ipv6"), "{text}");
            assert!(!text.contains("其他用户"), "{text}");
            assert!(!text.contains("网络设置已恢复"), "{text}");
        }
        let text = render(
            &["stop"],
            json!({"host_routes":{
                "scope":"current_network_namespace",
                "ipv4":{"state":"observed","interface":"Meta","kind":"tun"},
                "warnings":["tun_owner_unconfirmed"]
            }}),
        );
        assert!(text.starts_with("内核已停止\n"));
        assert!(text.contains("外部 TUN"));
        assert!(text.contains("cor diagnose --output cor-diagnose.json"));
    }

    #[test]
    fn network_only_restart_does_not_claim_the_core_was_restarted() {
        let text = render(
            &["restart", "--network-only"],
            json!({"network_refreshed":true}),
        );
        assert!(text.contains("关闭旧连接"));
        assert!(!text.contains("内核已重启"));
    }

    #[test]
    fn display_escapes_terminal_controls_and_never_truncates_actionable_ids() {
        let name = "节点\u{1b}[31m\nnode";
        let text = render(
            &["node", "list"],
            json!({"total":1,"items":[{"name":name,"type":"AnyTLS","members":0,"latency_ms":42}]}),
        );
        assert!(!text.contains('\u{1b}'));
        assert!(text.contains("\\nnode"));
        let id = "12345678-1234-1234-1234-123456789abc";
        let connections = render(
            &["connection", "show", id],
            json!({"id":id,"name":"长域名.example.com:443","network":"tcp","chain":["德国01","Auto","Proxy"],"upload_rate":null,"download_rate":0,"upload":2048,"download":1024}),
        );
        assert!(connections.contains(id));
        assert!(connections.contains("Proxy → Auto → 德国01"));
        assert!(connections.contains("尚未采样"));
        assert!(connections.contains("0 B/s"));
    }

    #[test]
    fn start_summarizes_settings_and_failed_checks_keep_the_actual_reason() {
        let started = render(
            &["start"],
            json!({
                "settings":{"active_profile":"profile-id","run_mode":"rule","proxy_mode":"tun","mixed_port":7897,"controller_port":9090,"secret":"sensitive"},
                "profiles":[{"id":"profile-id","name":"我的订阅","source":"https://example.com/?token=private"}],
                "geo":{"files":[{"sha256":"irrelevant-manifest"}]}
            }),
        );
        assert!(started.contains("内核已启动") && started.contains("我的订阅"));
        assert!(started.contains("TUN") && started.contains("7897"));
        for hidden in [
            "sensitive",
            "token",
            "irrelevant-manifest",
            "active_profile",
        ] {
            assert!(!started.contains(hidden), "{started}");
        }
        let report = render(
            &["ip-check"],
            json!({"total":1,"confirmed_available":0,"non_red":0,"results":[
                {"name":"测试服务","state":"Failed","detail":"DNS 查询超时"}
            ]}),
        );
        assert!(report.contains("检测失败") && report.contains("DNS 查询超时"));
    }

    #[test]
    fn ip_report_displays_measured_and_unconfirmed_target_exits() {
        let report = render(
            &["ip-check"],
            json!({"total":2,"confirmed_available":0,"non_red":1,"results":[
                {"name":"Claude","state":"Reachable","summary":"网页可达",
                 "target_exit":{"host":"claude.ai","ip":"8.8.8.8","country":"美国"}},
                {"name":"ChatGPT","state":"Failed","detail":"连接失败","target_exit":null}
            ]}),
        );
        assert!(report.contains("同域探针"));
        assert!(report.contains("Claude：8.8.8.8"));
        assert!(report.contains("ChatGPT：未确认"));
    }
}
