use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    time::UNIX_EPOCH,
};

#[cfg(target_os = "linux")]
#[path = "support_linux.rs"]
mod linux_installation;

const JSON_LIMIT: u64 = 1024 * 1024;
const LOG_LIMIT: u64 = 64 * 1024;
pub const BUG_REPORT_URL: &str =
    "https://github.com/Fu021/Clash-of-Rust/issues/new?template=bug-report.yml";

pub fn gui_guide_url(language: crate::config::Language) -> &'static str {
    language.text(
        "https://cor.fu021.uk/guide",
        "https://cor.fu021.uk/en/guide",
    )
}

pub fn timestamp() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn incident(message: &str, critical: bool) -> Value {
    json!({"error":message,"time":timestamp(),"level":if critical {"critical"} else {"recoverable"}})
}

pub fn ip_result(result: &crate::ip_check::CheckResult) -> Value {
    json!({
        "state":format!("{:?}",result.state),"summary":result.summary,
        "country":result.country,"millis":result.millis,"detail":result.detail
    })
}

pub fn ip_results(results: &[crate::ip_report::ResultSlot]) -> Value {
    let services = crate::ip_check::services();
    Value::Array(
        results
            .iter()
            .enumerate()
            .map(|(index, result)| {
                let mut row = match result {
                    Some(Ok(result)) => ip_result(result),
                    Some(Err(error)) => json!({"state":"failed","error":error}),
                    None => json!({"state":"pending"}),
                };
                row["service"] = json!(services.get(index).map(|service| &service.id));
                row
            })
            .collect(),
    )
}

pub fn has_failure(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            (matches!(
                key.as_str(),
                "error" | "Err" | "backend_error" | "local_evidence_error"
            ) && !value.is_null()
                && value.as_bool() != Some(false)
                && value.as_str() != Some(""))
                || (matches!(key.as_str(), "state" | "status")
                    && value.as_str().is_some_and(|state| {
                        matches!(
                            state,
                            "failed" | "Failed" | "error" | "unavailable" | "withheld"
                        )
                    }))
                || (key == "status" && value.as_u64().is_some_and(|status| status >= 400))
                || has_failure(value)
        }),
        Value::Array(items) => items.iter().any(has_failure),
        _ => false,
    }
}

fn open_regular(path: &Path) -> Result<File> {
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(metadata.is_file(), "不是普通文件，不读取链接或特殊文件");
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    ensure!(file.metadata()?.is_file(), "文件类型发生变化");
    Ok(file)
}

fn read_json(path: &Path) -> Result<Value> {
    let file = open_regular(path)?;
    ensure!(file.metadata()?.len() <= JSON_LIMIT, "超过 1 MiB 读取上限");
    let mut bytes = Vec::new();
    file.take(JSON_LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= JSON_LIMIT, "超过 1 MiB 读取上限");
    Ok(serde_json::from_slice(&bytes)?)
}

fn failure(error: anyhow::Error) -> Value {
    let io = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>());
    let state = match io.map(std::io::Error::kind) {
        Some(std::io::ErrorKind::NotFound) => "missing",
        Some(std::io::ErrorKind::PermissionDenied) => "permission_denied",
        _ => "unavailable",
    };
    json!({"state":state,"error":format!("{error:#}")})
}

fn read_merge_yaml(path: &Path) -> Result<Value> {
    let limit = crate::config::overrides::EDIT_LIMIT as u64;
    let file = open_regular(path)?;
    ensure!(file.metadata()?.len() <= limit, "超过 128 KiB 读取上限");
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "超过 128 KiB 读取上限");
    let text = std::str::from_utf8(&bytes)?;
    let parsed = yaml_serde::from_str::<Option<Value>>(text)?;
    Ok(parsed.unwrap_or(Value::Null))
}

fn collect_yaml_secrets(value: &Value, hide_all: bool, secrets: &mut Vec<String>) {
    match value {
        Value::String(text) if hide_all && !text.is_empty() => {
            secrets.push(text.clone());
        }
        Value::Object(fields) => {
            for (key, value) in fields {
                let normalized = key.to_ascii_lowercase().replace('-', "_");
                let sensitive = hide_all
                    || sensitive_field(key)
                    || matches!(
                        normalized.as_str(),
                        "url"
                            | "source"
                            | "user"
                            | "username"
                            | "cookie"
                            | "header"
                            | "headers"
                            | "authentication"
                    );
                collect_yaml_secrets(value, sensitive, secrets);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_yaml_secrets(item, hide_all, secrets);
            }
        }
        _ => {}
    }
}

fn collect_secrets(value: &Value, secrets: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                if (sensitive_field(key) || key == "source")
                    && let Some(secret) = value.as_str().filter(|secret| !secret.is_empty())
                {
                    secrets.push(secret.into());
                } else {
                    collect_secrets(value, secrets);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_secrets(item, secrets);
            }
        }
        _ => {}
    }
}

fn sanitize_log(contents: &str, secrets: &[String]) -> String {
    let mut sanitized = contents.to_owned();
    for secret in secrets {
        sanitized = sanitized.replace(secret, "[已隐藏]");
    }
    sanitized
        .lines()
        .map(|line| {
            let normalized = line.to_ascii_lowercase();
            if [
                "authorization",
                "bearer ",
                "cookie:",
                "password",
                "passphrase",
                "secret",
                "token=",
                "token:",
                "api_key",
                "private_key",
                "private-key",
                "auth-str",
                "auth_str",
                "auth-key",
                "auth_key",
                "tskey-",
                "hskey-",
                "login.tailscale.com/",
                "preshared",
                "pre-shared",
                "uuid",
            ]
            .iter()
            .any(|marker| normalized.contains(marker))
            {
                return "[已隐藏含凭据的日志行]".to_owned();
            }
            line.split_inclusive(char::is_whitespace)
                .map(|word| {
                    let start = word.find("https://").or_else(|| word.find("http://"));
                    if let Some(start) = start {
                        let trimmed = word[start..].trim_end();
                        let trailing = &word[start + trimmed.len()..];
                        format!(
                            "{}{}{}",
                            &word[..start],
                            crate::claude_check::preferences::redact_url(trimmed),
                            trailing
                        )
                    } else {
                        word.to_owned()
                    }
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn core_logs(lines: Vec<String>, credentials: &Value) -> Value {
    let mut secrets = Vec::new();
    collect_secrets(credentials, &mut secrets);
    secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    secrets.dedup();
    let mut start = lines.len();
    let mut size = 0;
    for line in lines.iter().rev() {
        let bytes = line.len() + usize::from(start != lines.len());
        if bytes > LOG_LIMIT as usize - size {
            break;
        }
        start -= 1;
        size += bytes;
    }
    json!({
        "state":"collected","truncated":start > 0,
        "contents":sanitize_log(&lines[start..].join("\n"), &secrets),
        "buffer_capacity":if cfg!(target_os="android"){300}else{crate::runtime::logging::LOG_LIMIT},
        "payload_char_limit":if cfg!(target_os="android"){8192}else{1000},
        "note":"仅含当前缓冲的日志"
    })
}

fn file_log(path: &Path, secrets: &[String], redaction_ready: bool) -> Value {
    if !redaction_ready {
        return json!({"state":"withheld","reason":"credential_files_unreadable"});
    }
    let result = (|| -> Result<Value> {
        let mut file = open_regular(path)?;
        let metadata = file.metadata()?;
        let size = metadata.len();
        let offset = size.saturating_sub(LOG_LIMIT);
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        file.take(LOG_LIMIT).read_to_end(&mut bytes)?;
        if offset > 0 {
            bytes = bytes
                .iter()
                .position(|byte| *byte == b'\n')
                .map(|newline| bytes[newline + 1..].to_vec())
                .unwrap_or_default();
        }
        Ok(json!({
            "state":"collected","size":size,"truncated":offset > 0,
            "modified_unix":metadata.modified().ok().and_then(|time|time.duration_since(UNIX_EPOCH).ok()).map(|time|time.as_secs()),
            "contents":sanitize_log(&String::from_utf8_lossy(&bytes), secrets)
        }))
    })();
    result.unwrap_or_else(failure)
}

fn file_inventory(directory: &Path, limit: usize) -> Value {
    let result = (|| -> Result<Value> {
        let mut entries = Vec::new();
        let mut truncated = false;
        for entry in std::fs::read_dir(directory)? {
            if entries.len() == limit {
                truncated = true;
                break;
            }
            let entry = entry?;
            let metadata = std::fs::symlink_metadata(entry.path())?;
            entries.push(json!({
                "name":entry.file_name().to_string_lossy(),
                "size":metadata.len(),
                "kind":if metadata.is_file() {"file"} else if metadata.is_dir() {"directory"} else {"other"},
                "modified_unix":metadata.modified().ok().and_then(|time|time.duration_since(UNIX_EPOCH).ok()).map(|time|time.as_secs())
            }));
        }
        entries.sort_by(|left, right| left["name"].as_str().cmp(&right["name"].as_str()));
        Ok(json!({"state":"collected","truncated":truncated,"files":entries}))
    })();
    result.unwrap_or_else(failure)
}

fn evidence(root: &Path, helper_log: Option<&Path>) -> Value {
    let mut secrets = Vec::new();
    let mut redaction_ready = true;
    let mut credential_files = serde_json::Map::new();
    for name in ["settings.json", "control.json", "profiles.json"] {
        match read_json(&root.join(name)) {
            Ok(value) => {
                collect_secrets(&value, &mut secrets);
                credential_files.insert(name.into(), json!({"state":"read_for_redaction"}));
            }
            Err(error) => {
                let state = failure(error);
                redaction_ready &= state["state"] == "missing";
                credential_files.insert(name.into(), state);
            }
        }
    }
    match read_merge_yaml(&root.join("merge.yaml")) {
        Ok(value) => {
            collect_yaml_secrets(&value, false, &mut secrets);
            credential_files.insert("merge.yaml".into(), json!({"state":"read_for_redaction"}));
        }
        Err(error) => {
            let state = failure(error);
            redaction_ready &= state["state"] == "missing";
            credential_files.insert("merge.yaml".into(), state);
        }
    }
    secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    secrets.dedup();
    let runtime = root.join("runtime");
    let inventory = file_inventory(&runtime, 128);
    let mut recovery = serde_json::Map::new();
    let mut geo = serde_json::Map::new();
    for entry in inventory["files"].as_array().into_iter().flatten() {
        if entry["kind"] == "file"
            && let Some(name) = entry["name"].as_str()
            && name.starts_with(".geo-backup-")
            && name.ends_with(".committed")
        {
            geo.insert(name.into(), json_record(&runtime.join(name)));
        }
        if entry["kind"] == "directory"
            && let Some(name) = entry["name"].as_str()
            && (name.starts_with(".geo-backup-") || name.starts_with(".geo-recovery-"))
        {
            let directory = runtime.join(name);
            if std::fs::symlink_metadata(&directory).is_ok_and(|metadata| metadata.is_dir()) {
                let mut files = file_inventory(&directory, 32);
                files["manifest"] = json_record(&directory.join("geodata.json"));
                if name.starts_with(".geo-recovery-") {
                    files["transaction"] = json_record(&directory.join("geo-transaction.json"));
                }
                recovery.insert(name.into(), files);
            }
        }
    }
    for name in ["geo-transaction.json", "geodata.json"] {
        geo.insert(name.into(), json_record(&runtime.join(name)));
    }
    let mut evidence = json!({
        "credential_files":credential_files,
        "daemon_log":file_log(&root.join("daemon.log"), &secrets, redaction_ready),
        "update_installation":json_record(&root.join("update-install.json")),
        "desktop_startup":json_record(&root.join("desktop-startup.json")),
        "previous_desktop_startup":json_record(&root.join("desktop-startup.previous.json")),
        "runtime_files":inventory,"geo_records":geo,"geo_recovery_files":recovery,
        "limits":{"daemon_log_bytes":LOG_LIMIT,"json_file_bytes":JSON_LIMIT,"runtime_entries":128,"recovery_entries":32},
        "note":"只读快照，采集中状态可能变化；日志已尽力脱敏，分享前仍须检查域名、IP、路径和第三方返回内容。未读取订阅正文或输出设置/控制凭据。"
    });
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        evidence["last_unexpected_exit"] = json_record(&root.join("core-exit.json"));
        evidence["core_startup"] = json_record(&root.join("core-startup.json"));
        evidence["last_core_startup_failure"] =
            json_record(&root.join("core-startup.failure.json"));
    }
    #[cfg(target_os = "linux")]
    {
        evidence["linux_installation"] = linux_installation::collect();
    }
    if let Some(path) = helper_log {
        evidence["network_helper_log"] = file_log(path, &secrets, redaction_ready);
        evidence["limits"]["network_helper_log_bytes"] = json!(LOG_LIMIT);
    }
    evidence
}

fn json_record(path: &Path) -> Value {
    read_json(path)
        .map(|value| json!({"state":"collected","data":redact(value)}))
        .unwrap_or_else(failure)
}

pub fn proxy_settings_summary(settings: &crate::config::Settings) -> Value {
    json!({
        "run_mode": settings.run_mode,
        "proxy_mode": settings.proxy_mode,
        "proxy_off_direct": settings.proxy_off_direct,
        "mixed_port": settings.mixed_port,
        "lan_sharing": settings.lan_sharing,
        "lan_proxy_when_off": settings.lan_proxy_when_off,
        "lan_port": settings.lan_port,
        "lan_password_required": settings.lan_password_required,
        "claude_protection": settings.claude_protection.is_some(),
        "dns_override": settings.dns_override,
        "fake_ip": settings.fake_ip_enabled(),
        "effective_routes_direct": settings.routes_direct(),
        "effective_lan_keeps_proxy": settings.lan_keeps_proxy(),
        "effective_core_mode": settings.core_mode(),
    })
}

fn proxy_settings_configuration(root: &Path) -> Value {
    match read_json(&root.join("settings.json")) {
        Ok(value) => match serde_json::from_value::<crate::config::Settings>(value) {
            Ok(mut settings) => {
                settings.normalize();
                let mut summary = proxy_settings_summary(&settings);
                summary["state"] = json!("collected");
                summary
            }
            Err(_) => json!({"state":"unavailable","reason":"invalid_settings"}),
        },
        Err(error) => {
            let missing = error.chain().any(|cause| {
                cause
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|cause| cause.kind() == std::io::ErrorKind::NotFound)
            });
            if missing {
                json!({"state":"missing"})
            } else {
                json!({"state":"unavailable","reason":"read_failed"})
            }
        }
    }
}

fn parse_proxy_runtime_configuration(raw: &str) -> Value {
    let Ok(config) = yaml_serde::from_str::<Value>(raw) else {
        return json!({"state":"unavailable","reason":"invalid_runtime_config"});
    };
    if !config.is_object() {
        return json!({"state":"unavailable","reason":"invalid_runtime_config"});
    }
    let listeners = config["listeners"].as_array();
    let lan_listener = listeners.and_then(|items| {
        items
            .iter()
            .find(|item| item["name"].as_str() == Some(crate::config::lan::LISTENER))
    });
    let direct_download_listener_present = listeners.is_some_and(|items| {
        items
            .iter()
            .any(|item| item["name"].as_str() == Some("cor-download-direct"))
    });
    let dns = &config["dns"];
    let dns_direct_nameserver_is_system_only = dns["direct-nameserver"]
        .as_array()
        .is_some_and(|items| items.len() == 1 && items[0].as_str() == Some("system"));
    json!({
        "state": "observed",
        "source": "generated_runtime_config",
        "mode": config["mode"],
        "mixed_port": config["mixed-port"],
        "allow_lan": config["allow-lan"],
        "bind_address": config["bind-address"],
        "lan_listener_present": lan_listener.is_some(),
        "lan_listener_port": lan_listener.and_then(|item| item["port"].as_u64()),
        "lan_listener_auth_configured": lan_listener.is_some_and(|item| {
            item["users"]
                .as_array()
                .is_some_and(|users| !users.is_empty())
        }),
        "direct_download_listener_present": direct_download_listener_present,
        "dns_use_system_hosts": dns["use-system-hosts"],
        "dns_direct_nameserver_is_system_only": dns_direct_nameserver_is_system_only,
        "dns_direct_nameserver_follow_policy": dns["direct-nameserver-follow-policy"],
    })
}

fn read_runtime_config_snapshot(root: &Path) -> Result<String, Value> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let path = root.join("runtime/config.yaml");
    let file = match open_regular(&path) {
        Ok(file) => file,
        Err(error) => {
            let missing = error.chain().any(|cause| {
                cause
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|cause| cause.kind() == std::io::ErrorKind::NotFound)
            });
            return Err(if missing {
                json!({"state":"not_generated"})
            } else {
                json!({"state":"unavailable","reason":"read_failed"})
            });
        }
    };
    if !file
        .metadata()
        .is_ok_and(|metadata| metadata.len() <= LIMIT)
    {
        return Err(json!({"state":"unavailable","reason":"file_invalid_or_too_large"}));
    }
    let mut raw = String::new();
    if file.take(LIMIT + 1).read_to_string(&mut raw).is_err() {
        return Err(json!({"state":"unavailable","reason":"read_failed"}));
    }
    if raw.len() as u64 > LIMIT {
        return Err(json!({"state":"unavailable","reason":"file_invalid_or_too_large"}));
    }
    Ok(raw)
}

fn proxy_configuration(root: &Path) -> Value {
    let runtime_config = match read_runtime_config_snapshot(root) {
        Ok(raw) => parse_proxy_runtime_configuration(&raw),
        Err(state) => state,
    };
    json!({
        "settings": proxy_settings_configuration(root),
        "runtime_config": runtime_config,
    })
}

fn tun_configuration(root: &Path) -> Value {
    match read_runtime_config_snapshot(root) {
        Ok(raw) => parse_tun_configuration(&raw),
        Err(state) => state,
    }
}

fn parse_tun_configuration(raw: &str) -> Value {
    let Ok(config) = yaml_serde::from_str::<Value>(raw) else {
        return json!({"state":"unavailable","reason":"invalid_runtime_config"});
    };
    let tun = &config["tun"];
    if !tun.is_object() {
        return json!({"state":"unavailable","reason":"invalid_tun_config"});
    }
    let dns = &config["dns"];
    json!({
        "state":"observed",
        "source":"generated_runtime_config",
        "ipv6_enabled":config["ipv6"],
        "inet4_address":tun["inet4-address"],
        "inet6_address":tun["inet6-address"],
        "stack":tun["stack"],
        "auto_route":tun["auto-route"],
        "auto_redirect":tun["auto-redirect"],
        "auto_detect_interface":tun["auto-detect-interface"],
        "strict_route":tun["strict-route"],
        "mtu":tun["mtu"],
        "route_address":tun["route-address"],
        "inet4_route_address":tun["inet4-route-address"],
        "inet6_route_address":tun["inet6-route-address"],
        "route_exclude_address":tun["route-exclude-address"],
        "include_uid":tun["include-uid"],
        "include_uid_range":tun["include-uid-range"],
        "exclude_uid":tun["exclude-uid"],
        "exclude_uid_range":tun["exclude-uid-range"],
        "include_interface":tun["include-interface"],
        "exclude_interface":tun["exclude-interface"],
        "dns_hijack":tun["dns-hijack"],
        "dns_enhanced_mode":dns["enhanced-mode"],
        "fake_ip_range":dns["fake-ip-range"]
    })
}

pub fn collect(root: &Path, helper_log: Option<&Path>) -> Value {
    json!({
        "version":crate::VERSION,
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "captured_at":timestamp(),
        "executable":std::env::current_exe().ok(),
        "data_directory":root,
        "local_evidence":evidence(root, helper_log),
        "proxy_configuration":proxy_configuration(root),
        "tun_configuration":tun_configuration(root)
    })
}

pub fn issue_report(
    root: &Path,
    context: Value,
    lines: Vec<String>,
    helper_log: Option<&Path>,
) -> Value {
    let mut report = collect(root, helper_log);
    let credentials =
        ["settings.json", "control.json", "profiles.json"].map(|name| read_json(&root.join(name)));
    let merge = read_merge_yaml(&root.join("merge.yaml"));
    let is_fatal_read = |result: &Result<Value>| {
        result.as_ref().is_err_and(|error| {
            !error.chain().any(|cause| {
                cause
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|cause| cause.kind() == std::io::ErrorKind::NotFound)
            })
        })
    };
    if credentials.iter().any(is_fatal_read) || is_fatal_read(&merge) {
        report["context"] = json!({"state":"withheld","reason":"credential_files_unreadable"});
        report["core_logs"] = json!({"state":"withheld","reason":"credential_files_unreadable"});
    } else {
        let mut credential_values: Vec<Value> =
            credentials.into_iter().filter_map(Result::ok).collect();
        let mut secrets = Vec::new();
        for value in &credential_values {
            collect_secrets(value, &mut secrets);
        }
        if let Ok(merge_value) = merge {
            collect_yaml_secrets(&merge_value, false, &mut secrets);
            credential_values.push(merge_value);
        }
        let credentials = Value::Array(credential_values);
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        secrets.dedup();
        report["core_logs"] = if context.get("log_error").is_some() {
            json!({"state":"unavailable","reason":"log_read_failed"})
        } else if context["log_state"] == "not_sampled" {
            json!({"state":"not_sampled"})
        } else {
            let mut log_secrets = secrets.clone();
            log_secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
            log_secrets.dedup();
            let mut start = lines.len();
            let mut size = 0;
            for line in lines.iter().rev() {
                let bytes = line.len() + usize::from(start != lines.len());
                if bytes > LOG_LIMIT as usize - size {
                    break;
                }
                start -= 1;
                size += bytes;
            }
            let _ = &credentials;
            json!({
                "state":"collected","truncated":start > 0,
                "contents":sanitize_log(&lines[start..].join("\n"), &log_secrets),
                "buffer_capacity":if cfg!(target_os="android"){300}else{crate::runtime::logging::LOG_LIMIT},
                "payload_char_limit":if cfg!(target_os="android"){8192}else{1000},
                "note":"仅含当前缓冲的日志"
            })
        };
        report["context"] = sanitize_value(redact(context), &secrets);
        report["runtime_diagnostics"] = crate::runtime::diagnostics::snapshot();
    }
    report["sharing"] = json!({
        "issue_url":BUG_REPORT_URL,
        "instructions":"填写问题反馈表，附上操作步骤、发生时间和检查过的诊断 JSON。附加前请检查域名、IP、路径及第三方内容。",
        "scope":"本地有界快照；不含完整历史日志，未自动上传或尝试修复故障。"
    });
    json!({"schema":1,"command":"diagnose","data":report})
}

pub fn issue_draft_url(report: &Value) -> String {
    let data = &report["data"];
    let context = &data["context"];
    let metadata = |key: &str| {
        data[key]
            .as_str()
            .unwrap_or("Unknown")
            .chars()
            .take(80)
            .collect::<String>()
    };
    let running = match context["running"]
        .as_bool()
        .or(context["core_running"].as_bool())
    {
        Some(true) => "Running",
        Some(false) => "Stopped",
        None => "Unknown",
    };
    let environment = format!(
        "Version / 版本: {}\nOS and architecture / 系统与架构: {} {}\nCore status / 内核状态: {running}\nCaptured at / 采集时间: {}",
        metadata("version"),
        metadata("os"),
        metadata("arch"),
        metadata("captured_at"),
    );
    let mut url = reqwest::Url::parse(BUG_REPORT_URL).unwrap();
    url.query_pairs_mut()
        .append_pair("environment", &environment);
    url.to_string()
}

fn sanitize_value(value: Value, secrets: &[String]) -> Value {
    match value {
        Value::String(text) => Value::String(sanitize_log(&text, secrets)),
        Value::Array(values) => Value::Array(
            values
                .into_iter()
                .map(|value| sanitize_value(value, secrets))
                .collect(),
        ),
        Value::Object(values) => Value::Object(
            values
                .into_iter()
                .map(|(key, value)| (key, sanitize_value(value, secrets)))
                .collect(),
        ),
        other => other,
    }
}

pub fn sensitive_field(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase().replace('-', "_");
    [
        "password",
        "passphrase",
        "secret",
        "token",
        "uuid",
        "private_key",
        "ip_reputation_key",
        "authorization",
        "auth",
        "auth_str",
        "auth_key",
        "psk",
        "preshared_key",
        "pre_shared_key",
        "short_id",
        "client_key",
        "cipher_key",
        "encryption_key",
        "hmac_key",
        "api_key",
    ]
    .iter()
    .any(|suffix| normalized == *suffix || normalized.ends_with(&format!("_{suffix}")))
}

pub fn redact(mut value: Value) -> Value {
    match &mut value {
        Value::Object(map) => {
            for (key, field) in map {
                let normalized = key.to_ascii_lowercase().replace('-', "_");
                if sensitive_field(key) {
                    if !field.is_null() {
                        *field = Value::String("[已隐藏]".into());
                    }
                } else if matches!(normalized.as_str(), "source" | "url")
                    && field.as_str().is_some_and(|text| {
                        text.starts_with("http://") || text.starts_with("https://")
                    })
                {
                    *field = Value::String(crate::claude_check::preferences::redact_url(
                        field.as_str().unwrap(),
                    ));
                } else {
                    *field = redact(std::mem::take(field));
                }
            }
        }
        Value::Array(items) => {
            for field in items {
                *field = redact(std::mem::take(field));
            }
        }
        _ => {}
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incident_level_is_explicit_and_never_inferred_from_its_text() {
        assert_eq!(
            incident("内核启动失败的历史报告已保留", false)["level"],
            "recoverable"
        );
        assert_eq!(incident("连接已终止", true)["level"], "critical");
    }

    #[test]
    fn report_keeps_partial_results_failures_and_pending_distinct() {
        let results = vec![
            Some(Ok(crate::ip_check::CheckResult {
                state: crate::ip_check::State::Partial,
                summary: "partial".into(),
                country: String::new(),
                millis: Some(12),
                detail: "sampling incomplete".into(),
                target_exit: None,
            })),
            Some(Err("connection timed out".into())),
            None,
        ];
        let report = ip_results(&results);
        assert_eq!(report[0]["state"], "Partial");
        assert_eq!(report[1]["error"], "connection timed out");
        assert_eq!(report[2]["state"], "pending");
        assert!(!report[0]["service"].is_null());
    }

    #[test]
    fn ip_report_preserves_json_duration_types() {
        let measured = crate::ip_check::CheckResult {
            state: crate::ip_check::State::Unknown,
            summary: "fixture".into(),
            country: String::new(),
            millis: Some(0),
            detail: "fixture · 原始证据".into(),
            target_exit: None,
        };
        let failed_after_response = crate::ip_check::CheckResult {
            state: crate::ip_check::State::Failed,
            ..measured.clone()
        };
        let failed_without_response = crate::ip_check::CheckResult {
            millis: None,
            ..failed_after_response.clone()
        };
        let report = redact(ip_results(&[
            Some(Ok(measured)),
            Some(Ok(failed_without_response)),
            Some(Ok(failed_after_response)),
        ]));
        assert_eq!(report[0]["millis"], 0);
        assert_eq!(report[1].get("millis"), Some(&Value::Null));
        assert_eq!(report[2]["millis"], 0);
        assert_eq!(report[0]["detail"], "fixture · 原始证据");
    }

    #[test]
    fn update_success_with_false_error_flag_does_not_request_a_diagnostic_report() {
        assert!(!has_failure(&json!({
            "state":"succeeded","version":"0.7.1","error":false
        })));
        assert!(!has_failure(&json!([{"result":{"error":false}}])));
        assert!(has_failure(&json!({"error":true})));
        assert!(has_failure(&json!({"state":"failed","error":false})));
        assert!(has_failure(&json!({"error":"installation failed"})));
    }

    #[test]
    fn partial_failures_are_actionable_without_treating_unknown_routes_as_errors() {
        assert!(has_failure(
            &json!([{"name":"example","updated":false,"error":"HTTP 503"}])
        ));
        assert!(has_failure(&json!({"system_dns":{"Err":"lookup failed"}})));
        assert!(has_failure(&json!({"http":{"status":403}})));
        assert!(!has_failure(
            &json!({"error":null,"ipv6":{"state":"unknown"}})
        ));
        assert!(!has_failure(
            &json!({"state":"collected","http":{"status":200}})
        ));
    }

    #[test]
    fn offline_evidence_does_not_initialize_or_recover_a_data_directory() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("missing-data");
        let value = evidence(&root, None);
        assert_eq!(value["runtime_files"]["state"], "missing");
        assert!(!root.exists());
    }

    #[test]
    fn tun_diagnostic_keeps_address_families_and_drops_resolvers_and_credentials() {
        let temporary = tempfile::tempdir().unwrap();
        std::fs::create_dir(temporary.path().join("runtime")).unwrap();
        std::fs::write(
            temporary.path().join("runtime/config.yaml"),
            "ipv6: true\nsecret: private-controller-key\nproxies: [{name: private-node, password: private-password}]\ntun:\n  stack: mips\n  auto-route: true\n  strict-route: false\n  inet6-address: []\n  route-address: [0.0.0.0/1, 128.0.0.0/1]\n  dns-hijack: [any:53]\ndns:\n  enhanced-mode: fake-ip\n  fake-ip-range: 198.18.0.1/16\n  nameserver: ['https://private.example/dns-query']\n",
        )
        .unwrap();
        let report = collect(temporary.path(), None);
        let tun = &report["tun_configuration"];
        assert_eq!(tun["state"], "observed");
        assert_eq!(tun["source"], "generated_runtime_config");
        assert_eq!(tun["ipv6_enabled"], true);
        assert_eq!(tun["inet6_address"], json!([]));
        assert_eq!(tun["auto_route"], true);
        assert_eq!(tun["strict_route"], false);
        assert_eq!(tun["dns_hijack"][0], "any:53");
        assert_eq!(tun["dns_enhanced_mode"], "fake-ip");
        for secret in [
            "private-controller-key",
            "private-node",
            "private-password",
            "private.example",
        ] {
            assert!(!report.to_string().contains(secret));
        }
    }

    #[test]
    fn tun_diagnostic_keeps_user_and_interface_routing_restrictions() {
        let value = parse_tun_configuration(
            "tun:\n  auto-redirect: true\n  include-uid: [0]\n  exclude-uid: [1000]\n  include-uid-range: ['0:999']\n  exclude-uid-range: ['1000:65535']\n  include-interface: [eth0]\n  exclude-interface: [tailscale0]\n  route-exclude-address: [10.0.0.0/8]\n",
        );
        assert_eq!(value["auto_redirect"], true);
        assert_eq!(value["include_uid"], json!([0]));
        assert_eq!(value["exclude_uid"], json!([1000]));
        assert_eq!(value["include_uid_range"], json!(["0:999"]));
        assert_eq!(value["exclude_uid_range"], json!(["1000:65535"]));
        assert_eq!(value["include_interface"], json!(["eth0"]));
        assert_eq!(value["exclude_interface"], json!(["tailscale0"]));
        assert_eq!(value["route_exclude_address"], json!(["10.0.0.0/8"]));
    }

    #[test]
    fn tun_diagnostics_distinguish_missing_invalid_and_oversized_configuration() {
        let temporary = tempfile::tempdir().unwrap();
        assert_eq!(
            tun_configuration(temporary.path())["state"],
            "not_generated"
        );
        std::fs::create_dir(temporary.path().join("runtime")).unwrap();
        let path = temporary.path().join("runtime/config.yaml");
        std::fs::write(&path, "tun: [").unwrap();
        assert_eq!(
            tun_configuration(temporary.path())["reason"],
            "invalid_runtime_config"
        );
        std::fs::write(&path, "tun: []").unwrap();
        assert_eq!(
            tun_configuration(temporary.path())["reason"],
            "invalid_tun_config"
        );
        File::create(&path)
            .unwrap()
            .set_len(4 * 1024 * 1024 + 1)
            .unwrap();
        assert_eq!(
            tun_configuration(temporary.path())["reason"],
            "file_invalid_or_too_large"
        );
    }

    #[test]
    fn proxy_configuration_diagnostic_captures_direct_and_lan_state_without_secrets() {
        let temporary = tempfile::tempdir().unwrap();
        std::fs::create_dir(temporary.path().join("runtime")).unwrap();
        let mut settings = crate::config::Settings {
            run_mode: "rule".into(),
            proxy_mode: crate::model::ProxyMode::Off,
            proxy_off_direct: true,
            secret: "super-secret-controller-key".into(),
            lan_username: "private-lan-user".into(),
            lan_password: "private-lan-password".into(),
            lan_proxy_when_off: true,
            ..Default::default()
        };
        settings.set_lan_sharing(true);
        std::fs::write(
            temporary.path().join("settings.json"),
            serde_json::to_vec_pretty(&settings).unwrap(),
        )
        .unwrap();
        let runtime = crate::config::runtime_config(
            "proxies: []\ndns:\n  enable: true\n  nameserver: ['https://private-dns.example/dns-query']\n",
            &settings,
        )
        .unwrap();
        std::fs::write(temporary.path().join("runtime/config.yaml"), runtime).unwrap();

        let report = collect(temporary.path(), None);
        let proxy = &report["proxy_configuration"];
        assert_eq!(proxy["settings"]["state"], "collected");
        assert_eq!(proxy["settings"]["proxy_mode"], "off");
        assert_eq!(proxy["settings"]["proxy_off_direct"], true);
        assert_eq!(proxy["settings"]["lan_sharing"], true);
        assert_eq!(proxy["settings"]["lan_proxy_when_off"], true);
        assert_eq!(proxy["settings"]["lan_password_required"], true);
        assert_eq!(proxy["settings"]["effective_routes_direct"], false);
        assert_eq!(proxy["settings"]["effective_lan_keeps_proxy"], true);
        assert_eq!(proxy["settings"]["effective_core_mode"], "rule");

        assert_eq!(proxy["runtime_config"]["state"], "observed");
        assert_eq!(proxy["runtime_config"]["mode"], "rule");
        assert_eq!(proxy["runtime_config"]["lan_listener_present"], true);
        assert_eq!(
            proxy["runtime_config"]["lan_listener_port"],
            json!(settings.lan_port)
        );
        assert_eq!(
            proxy["runtime_config"]["lan_listener_auth_configured"],
            true
        );
        assert_eq!(
            proxy["runtime_config"]["dns_direct_nameserver_is_system_only"],
            false
        );

        let serialized = report.to_string();
        for secret in [
            "super-secret-controller-key",
            "private-lan-user",
            "private-lan-password",
            "private-dns.example",
        ] {
            assert!(!serialized.contains(secret), "leaked {secret}");
        }

        settings.lan_proxy_when_off = false;
        std::fs::write(
            temporary.path().join("settings.json"),
            serde_json::to_vec_pretty(&settings).unwrap(),
        )
        .unwrap();
        let direct_runtime = crate::config::runtime_config("proxies: []\n", &settings).unwrap();
        std::fs::write(temporary.path().join("runtime/config.yaml"), direct_runtime).unwrap();
        let direct_report = collect(temporary.path(), None);
        let direct_proxy = &direct_report["proxy_configuration"];
        assert_eq!(direct_proxy["settings"]["effective_routes_direct"], true);
        assert_eq!(direct_proxy["settings"]["effective_lan_keeps_proxy"], false);
        assert_eq!(direct_proxy["settings"]["effective_core_mode"], "direct");
        assert_eq!(direct_proxy["runtime_config"]["mode"], "direct");
        assert_eq!(direct_proxy["runtime_config"]["dns_use_system_hosts"], true);
        assert_eq!(
            direct_proxy["runtime_config"]["dns_direct_nameserver_is_system_only"],
            true
        );
    }

    #[test]
    fn log_unavailable_is_distinct_from_an_empty_buffer() {
        let root = tempfile::tempdir().unwrap();
        for (context, state) in [
            (json!({"log_error":"timeout"}), "unavailable"),
            (json!({"log_state":"not_sampled"}), "not_sampled"),
            (json!({}), "collected"),
        ] {
            let report = issue_report(root.path(), context, vec![], None);
            assert_eq!(report["data"]["core_logs"]["state"], state);
        }
    }

    #[test]
    fn issue_reports_preserve_failures_and_redact_context_and_buffer() {
        let temporary = tempfile::tempdir().unwrap();
        std::fs::write(
            temporary.path().join("settings.json"),
            br#"{"secret":"controller-credential"}"#,
        )
        .unwrap();
        let report = issue_report(
            temporary.path(),
            json!({"error":"connect controller-credential https://subscription.test/private?key=abc"}),
            vec!["[ERROR] controller-credential connect failed".into()],
            None,
        );
        let text = report.to_string();
        assert!(!text.contains("controller-credential"));
        assert!(!text.contains("key=abc"));
        assert!(text.contains("connect failed"));
        assert_eq!(report["data"]["core_logs"]["state"], "collected");
        std::fs::write(temporary.path().join("settings.json"), b"broken").unwrap();
        let report = issue_report(
            temporary.path(),
            json!({"error":"controller-credential"}),
            vec![],
            None,
        );
        assert_eq!(report["data"]["context"]["state"], "withheld");
        assert!(!report.to_string().contains("controller-credential"));
    }

    #[test]
    fn issue_drafts_open_the_bug_form_with_only_public_environment_fields() {
        let temporary = tempfile::tempdir().unwrap();
        std::fs::write(
            temporary.path().join("settings.json"),
            br#"{"secret":"controller-credential"}"#,
        )
        .unwrap();
        let report = issue_report(
            temporary.path(),
            json!({"error":format!("connect controller-credential {}\nhttps://example.test/sub?token=private",temporary.path().display()),"running":false}),
            vec!["private full log entry".into()],
            None,
        );
        let url = reqwest::Url::parse(&issue_draft_url(&report)).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("github.com"));
        assert_eq!(url.path(), "/Fu021/Clash-of-Rust/issues/new");
        let pairs: Vec<_> = url.query_pairs().collect();
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0], ("template".into(), "bug-report.yml".into()));
        let (key, environment) = &pairs[1];
        assert_eq!(key, "environment");
        assert!(environment.contains(crate::VERSION));
        assert!(environment.contains("Core status / 内核状态: Stopped"));
        for private in [
            "connect",
            "controller-credential",
            "example.test",
            "token=private",
            "private full log entry",
            temporary.path().to_str().unwrap(),
        ] {
            assert!(!environment.contains(private), "{private}");
        }
    }

    #[test]
    fn issue_drafts_bound_the_encoded_url_and_keep_unicode_valid() {
        let report = json!({"data":{"version":"测试版本😀".repeat(5000),"os":"android",
            "arch":"aarch64","context":{"core_running":true,"error":"网络连接超时"}}});
        let text = issue_draft_url(&report);
        assert!(text.len() <= 6500);
        let url = reqwest::Url::parse(&text).unwrap();
        let environment = url
            .query_pairs()
            .find(|(key, _)| key == "environment")
            .unwrap()
            .1;
        assert!(!environment.contains('\u{fffd}'));
        assert!(environment.contains("测试版本😀"));
        assert!(environment.contains("Core status / 内核状态: Running"));
        assert!(!environment.contains("网络连接超时"));
    }

    #[test]
    fn report_preserves_geo_state_and_masks_known_secrets_and_subscription_urls() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        std::fs::create_dir(root.join("runtime")).unwrap();
        std::fs::write(
            root.join("settings.json"),
            br#"{"secret":"local-controller-credential"}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("profiles.json"),
            br#"[{"source":"https://subscription.test/private-path"}]"#,
        )
        .unwrap();
        std::fs::write(
            root.join("control.json"),
            br#"{"token":"control-credential"}"#,
        )
        .unwrap();
        let journal = br#"{"backup":".geo-backup-absent","files":[]}"#;
        std::fs::write(root.join("runtime/geo-transaction.json"), journal).unwrap();
        std::fs::create_dir(root.join("runtime/.geo-backup-original")).unwrap();
        std::fs::write(
            root.join("runtime/.geo-backup-original/geodata.json"),
            br#"{"version":"previous","files":[]}"#,
        )
        .unwrap();
        std::fs::write(root.join("daemon.log"), "failed: local-controller-credential control-credential\nfetch https://subscription.test/private-path\nfailed https://user:example-password@example.test/get?key=abc\nAuthorization: Bearer other-value\nGeo backup missing\n").unwrap();
        let value = evidence(root, None);
        let serialized = value.to_string();
        for secret in [
            "local-controller-credential",
            "control-credential",
            "private-path",
            "example-password",
            "key=abc",
            "other-value",
        ] {
            assert!(!serialized.contains(secret), "{serialized}");
        }
        assert!(serialized.contains("Geo backup missing"));
        assert_eq!(
            std::fs::read(root.join("runtime/geo-transaction.json")).unwrap(),
            journal
        );
        assert_eq!(
            value["geo_records"]["geo-transaction.json"]["state"],
            "collected"
        );
        assert_eq!(
            value["geo_recovery_files"][".geo-backup-original"]["manifest"]["data"]["version"],
            "previous"
        );
    }

    #[test]
    fn log_capture_is_bounded_and_unreadable_credentials_withhold_the_log() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        std::fs::write(
            root.join("daemon.log"),
            format!("{}\nlast line\n", "x".repeat(LOG_LIMIT as usize)),
        )
        .unwrap();
        let helper = root.join("network-service.log");
        assert_eq!(
            evidence(root, Some(&helper))["network_helper_log"]["state"],
            "missing"
        );
        std::fs::write(
            root.join("settings.json"),
            br#"{"secret":"test-helper-credential"}"#,
        )
        .unwrap();
        std::fs::write(
            &helper,
            format!(
                "{}\nhandshake failed test-helper-credential https://example.test/private?key=hidden\n",
                "x".repeat(LOG_LIMIT as usize)
            ),
        )
        .unwrap();
        let value = evidence(root, Some(&helper));
        assert_eq!(value["daemon_log"]["truncated"], true);
        assert_eq!(value["daemon_log"]["contents"], "last line");
        let log = &value["network_helper_log"];
        assert_eq!(log["state"], "collected");
        assert_eq!(log["truncated"], true);
        assert_eq!(
            log["contents"],
            "handshake failed [已隐藏] https://example.test/"
        );
        std::fs::write(root.join("settings.json"), b"broken settings").unwrap();
        let value = evidence(root, Some(&helper));
        for key in ["daemon_log", "network_helper_log"] {
            assert_eq!(value[key]["state"], "withheld");
            assert!(value[key]["contents"].is_null());
        }
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(failure(denied.into())["state"], "permission_denied");
    }

    #[test]
    fn merge_yaml_credentials_and_urls_are_redacted_in_evidence_and_issue_reports() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        std::fs::write(
            root.join("merge.yaml"),
            "\
proxy-providers:
  custom-feed:
    type: http
    url: 'https://provider.example/feed?secret_token=override-provider-url'
    header:
      X-Api-Key: ['header-secret-value']
prepend-proxies:
  - name: custom-hy2
    type: hysteria2
    server: 192.0.2.10
    port: 443
    password: override-hy2-password
    obfs-password: override-obfs-password
  - name: custom-hy1
    type: hysteria
    server: 192.0.2.11
    port: 443
    auth-str: override-auth-str
  - name: custom-wg
    type: wireguard
    server: 192.0.2.12
    port: 51820
    private-key: override-wg-private-key
    pre-shared-key: override-wg-psk
",
        )
        .unwrap();
        std::fs::write(
            root.join("daemon.log"),
            "dial failed override-hy2-password override-obfs-password override-auth-str override-wg-private-key override-wg-psk header-secret-value\nfetch https://provider.example/feed?secret_token=override-provider-url\nkeep normal status line\n",
        )
        .unwrap();
        let report = issue_report(
            root,
            json!({"error": "failed override-hy2-password override-wg-private-key"}),
            vec![
                "log override-auth-str override-wg-psk header-secret-value".into(),
                "[Tailscale](node) go to: https://login.tailscale.com/a/device-login-code".into(),
                "normal core line".into(),
            ],
            None,
        );
        let serialized = report.to_string();
        for secret in [
            "device-login-code",
            "override-provider-url",
            "header-secret-value",
            "override-hy2-password",
            "override-obfs-password",
            "override-auth-str",
            "override-wg-private-key",
            "override-wg-psk",
        ] {
            assert!(
                !serialized.contains(secret),
                "{secret} leaked in {serialized}"
            );
        }
        assert!(serialized.contains("keep normal status line"));
        assert!(serialized.contains("normal core line"));

        // Corrupt merge.yaml fails closed for log collection just like broken settings.json.
        std::fs::write(root.join("merge.yaml"), "prepend-proxies: [").unwrap();
        let failed = issue_report(
            root,
            json!({"error": "override-hy2-password"}),
            vec![],
            None,
        );
        assert_eq!(failed["data"]["context"]["state"], "withheld");
        assert_eq!(
            failed["data"]["local_evidence"]["daemon_log"]["state"],
            "withheld"
        );
    }

    #[cfg(unix)]
    #[test]
    fn evidence_does_not_follow_a_log_symlink() {
        let temporary = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/etc/passwd", temporary.path().join("daemon.log")).unwrap();
        assert_eq!(
            evidence(temporary.path(), None)["daemon_log"]["state"],
            "unavailable"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_installation_diagnostics_record_permissions_and_do_not_trigger_false_failures() {
        use std::os::unix::fs::PermissionsExt;

        let temporary = tempfile::tempdir().unwrap();
        let execute_only_dir = temporary.path().join("exec-only");
        std::fs::create_dir(&execute_only_dir).unwrap();
        std::fs::set_permissions(&execute_only_dir, std::fs::Permissions::from_mode(0o111))
            .unwrap();
        let dir_report = linux_installation::inspect_path(&execute_only_dir, true, false);
        assert_eq!(dir_report["state"], "present");
        assert_eq!(dir_report["kind"], "directory");
        assert_eq!(dir_report["mode"], "0111");
        assert_eq!(dir_report["open_path"], "ok");
        assert!(dir_report["changed_unix"].is_i64());
        // Restore directory permissions so tempdir cleanup succeeds.
        std::fs::set_permissions(&execute_only_dir, std::fs::Permissions::from_mode(0o755))
            .unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(dir_report["open_read"], "permission_denied");
        }

        let missing_report =
            linux_installation::inspect_path(&temporary.path().join("absent"), false, true);
        assert_eq!(missing_report["state"], "missing");
        assert!(!has_failure(&missing_report));

        let collected = linux_installation::collect();
        assert_eq!(collected["state"], "collected");
        assert_eq!(collected["paths"].as_array().unwrap().len(), 8);
        assert!(!has_failure(&collected));

        let mounts = "/dev/nvme0n1p2 / ext4 rw,relatime,errors=remount-ro 0 0\n\
                      /dev/nvme0n1p3 /opt btrfs rw,nosuid,nodev,subvol=/@opt 0 0\n";
        let mount = linux_installation::parse_mount_for_path(mounts, "/opt").unwrap();
        assert_eq!(mount["mount_point"], "/opt");
        assert_eq!(mount["fs_type"], "btrfs");
        assert_eq!(mount["flags"], json!(["rw", "nosuid", "nodev"]));
        assert!(!mount.to_string().contains("nvme0n1p3"));
        assert!(!mount.to_string().contains("@opt"));
    }
}
