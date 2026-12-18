use super::*;
use serde_json::json;

impl App {
    fn startup_diagnostics(&self) -> serde_json::Value {
        let session_type = std::env::var("XDG_SESSION_TYPE").ok();
        json!({
            "background_requested":background_start(),
            "update_restart":update_restart(),
            "window_visible":self.visible,
            "tray_state":if self.tray.is_some() {"created"}
                else if self.tray_startup.is_some() {"initializing"}
                else if self.tray_failure.is_some() {"failed"}
                else {"not_started"},
            "tray_error":self.tray_failure,
            "tray_initialization":self.tray_startup.as_ref()
                .map(tray::Startup::diagnostics).unwrap_or_else(||self.tray_startup_report.clone()),
            "history":self.startup_trace.snapshot(),
            "session_type":match session_type.as_deref() {
                Some("wayland") => "wayland",
                Some("x11") => "x11",
                Some("tty") => "tty",
                _ => "unknown",
            },
        })
    }

    pub(super) fn diagnostic_context(&self, context: &str) -> serde_json::Value {
        let language = Language::SimplifiedChinese;
        let languages = Language::SUPPORTED;
        let notice = if self.error { self.notice.as_str() } else { "" };
        let followups = if self.error && self.notice_visible {
            self.notice_followups.as_slice()
        } else {
            &[]
        };
        let claude_status = self.claude.status.display(language);
        let settings = Some(&self.settings);
        let network_alert = self.network_watch.notice(settings);
        let error = if self.error
            && !context.is_empty()
            && languages
                .iter()
                .copied()
                .any(|language| self.display_notice_in(language) == context)
        {
            if notice.is_empty() && self.notice_copy_failed {
                desktop_view::CopyFeedback::Failed.text(language)
            } else {
                notice
            }
        } else if self.claude.error
            && languages
                .iter()
                .copied()
                .any(|language| self.claude.status.display(language) == context)
        {
            claude_status.as_ref()
        } else if !network_alert.is_empty()
            && languages
                .iter()
                .copied()
                .any(|language| self.network_watch.notice_in(settings, language) == context)
        {
            network_alert.as_str()
        } else {
            [
                Some(self.fake_ip_error.as_str()),
                self.profile_editor
                    .as_ref()
                    .map(|editor| editor.error.as_str()),
                self.rule_state
                    .editor
                    .as_ref()
                    .map(|editor| editor.error.as_str()),
            ]
            .into_iter()
            .flatten()
            .filter(|error| !error.is_empty())
            .find(|error| {
                languages
                    .iter()
                    .copied()
                    .any(|language| notice::localize_notice(error, true, language) == context)
            })
            .unwrap_or(context)
        };
        let network_tests = self
            .network_result
            .as_ref()
            .map(|result| result.lines(language))
            .unwrap_or_default();
        json!({
            "error":error,"notice":notice,"notice_followups":followups,"core_failure":self.core_failure,
            "notice_level":if !self.error {"status"} else if self.notice_critical {"critical"} else {"recoverable"},
            "notice_visible":self.notice_visible,
            "update":{"checking":self.updates.checking,"status":self.updates.status,
                "failure":self.updates.failure,"pending_failure":self.pending_update_failure,
                "outcome":self.updates.outcome,
                "install_pending":self.updates.install_pending,
                "installer_active":self.updates.installing.is_some()},
            "page":format!("{:?}",self.page),"running":self.snapshot.running,
            "proxy":format!("{:?}",self.snapshot.proxy_mode()),
            "network_alert":network_alert,"network_tests":network_tests,
            "network_tool":network_tools::Tool::at(self.network_tool).ok().map(|tool| tool.id()),
            "network_test_codes":self.network_codes,
            "site_results":clash_client_core::support::ip_results(&self.site_results),
            "claude_status":claude_status.as_ref(),
            "geo_status":self.geo_status,
            "events":self.issue_events,
            "desktop_startup":self.startup_diagnostics(),
        })
    }

    pub(super) fn export_diagnostics(&mut self, context: &str) -> Task<Message> {
        self.prepare_diagnostics(context, false)
    }

    pub(super) fn theme_packages_available(&self) -> bool {
        clash_client_core::config::appearance::Appearance::current(
            &self.settings,
            self.installation_root.as_deref(),
        )
        .unlocked
    }

    pub(super) fn install_theme(&mut self, path: std::path::PathBuf) -> Task<Message> {
        if !self.theme_packages_available() {
            return Task::none();
        }
        let language = self.presentation_language;
        let Some(root) = self.installation_root.clone() else {
            self.show_notice(
                language
                    .text(
                        "无法确定应用数据目录",
                        "Cannot locate the application data directory",
                    )
                    .into(),
                true,
            );
            return Task::none();
        };
        self.picking_file = true;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    use clash_client_core::config::theme_pack;
                    theme_pack::read(&path)
                        .and_then(|bytes| theme_pack::install(&root, &bytes))
                        .map_err(|error| format!("{error:#}"))
                })
                .await
                .map_err(|error| error.to_string())?
            },
            Message::ThemeInstalled,
        )
    }

    pub(super) fn finish_theme_import(&mut self, result: &Result<String, String>) -> Task<Message> {
        match result {
            Ok(name) => {
                self.theme_pack_revision = self.theme_pack_revision.wrapping_add(1).max(1);
                self.show_notice(
                    match self.presentation_language {
                        Language::SimplifiedChinese => format!("已导入主题包“{name}”"),
                        Language::English => format!("Imported theme “{name}”"),
                    },
                    false,
                );
                if self.settings.theme_pack_disabled {
                    return self.dispatch(Action::ThemeChoice(
                        clash_client_core::config::appearance::ThemeChoice::Imported,
                    ));
                }
            }
            Err(error) => self.show_notice(error.clone(), true),
        }
        Task::none()
    }

    pub(super) fn remove_theme(&mut self) {
        if !self.theme_packages_available() {
            return;
        }
        let Some(root) = self
            .installation_root
            .as_deref()
            .filter(|_| !self.picking_file)
        else {
            return;
        };
        match clash_client_core::config::theme_pack::remove(root) {
            Ok(()) => {
                self.theme_pack_revision = 0;
                self.show_notice(
                    match self.presentation_language {
                        Language::SimplifiedChinese => "已移除主题包".into(),
                        Language::English => "Theme removed".into(),
                    },
                    false,
                );
            }
            Err(error) => self.show_notice(format!("{error:#}"), true),
        }
    }

    pub(super) fn export_theme_prompt(&mut self) {
        if !self.theme_packages_available() {
            return;
        }
        let Some(root) = self.installation_root.clone() else {
            self.show_notice("无法确定应用数据目录".into(), true);
            return;
        };
        let directory = root.join("exports");
        let path = directory.join(clash_client_core::config::theme_pack::PROMPT_NAME);
        match clash_client_core::config::atomic_write(
            &path,
            clash_client_core::config::theme_pack::AGENT_PROMPT.as_bytes(),
        ) {
            Ok(()) => {
                self.show_notice(
                    match self.presentation_language {
                        Language::SimplifiedChinese => format!("提示词已导出：{}", path.display()),
                        Language::English => format!("Prompt exported: {}", path.display()),
                    },
                    false,
                );
                let _ = clash_desktop_shell::platform::open_directory(&directory);
            }
            Err(error) => self.show_notice(format!("{error:#}"), true),
        }
    }

    pub(super) fn prepare_diagnostics(&mut self, context: &str, reporting: bool) -> Task<Message> {
        if self.diagnosing {
            return Task::none();
        }
        self.diagnosing = true;
        let engine = self.engine.clone();
        let context = self.diagnostic_context(context);
        Task::perform(
            async move {
                let routes = platform::host_network::diagnose(
                    platform::host_network::HolderScope::CurrentUser,
                )
                .await;
                let had_engine = engine.is_some();
                let engine = if let Some(engine) = engine {
                    tokio::time::timeout(Duration::from_secs(5), engine.lock_owned())
                        .await
                        .ok()
                } else {
                    None
                };
                let api = engine
                    .as_ref()
                    .filter(|engine| engine.running())
                    .map(|engine| engine.api.clone());
                let root = match &engine {
                    Some(engine) => engine.store.root.clone(),
                    None => Store::default_root().map_err(|e| format!("{e:#}"))?,
                };
                let measurements = engine
                    .as_ref()
                    .map(|engine| engine.api.measurement_diagnostics());
                let remote = engine.as_ref().and_then(|e| e.diagnostic_remote());
                let local = match &engine {
                    Some(engine) if remote.is_none() => {
                        engine.log_snapshot().map_err(|e| format!("{e:#}"))
                    }
                    None if had_engine => Err("读取后台日志超过 5 秒".into()),
                    _ => Err("后台尚未就绪".into()),
                };
                drop(engine);
                let read = async move {
                    use clash_client_runtime::control::Command;
                    let Some(remote) = remote else {
                        return (local, None);
                    };
                    let deadline = Duration::from_secs(5);
                    let (logs, details) = tokio::join!(
                        tokio::time::timeout(
                            deadline,
                            remote.request::<Vec<String>>(Command::Logs { clear: false })
                        ),
                        tokio::time::timeout(
                            deadline,
                            remote.request::<serde_json::Value>(Command::RuntimeDiagnostics)
                        )
                    );
                    let logs = match logs {
                        Ok(result) => result.map_err(|e| format!("{e:#}")),
                        Err(_) => Err("读取后台日志超过 5 秒".into()),
                    };
                    (
                        logs,
                        Some(
                            details
                                .ok()
                                .and_then(Result::ok)
                                .unwrap_or_else(|| json!({"state":"unavailable"})),
                        ),
                    )
                };
                let (paths, (logs, owner)) =
                    tokio::join!(clash_client_core::api::connection_paths(api.as_ref()), read);
                tokio::task::spawn_blocking(move || -> anyhow::Result<(String, Option<String>)> {
                    let mut context = context;
                    context["desktop_startup"]["autostart"] = match platform::autostart_enabled() {
                        Ok(enabled) => json!({"state":"collected","enabled":enabled}),
                        Err(error) => json!({"state":"unavailable","error":format!("{error:#}")}),
                    };
                    #[cfg(target_os = "linux")]
                    {
                        context["desktop_startup"]["linux"] =
                            platform::desktop_startup_diagnostics();
                    }
                    if let Some(owner) = owner {
                        context["backend_diagnostics"] = owner;
                    }
                    if let Some(measurements) = measurements {
                        context["measurements"] = json!(measurements);
                    }
                    context["connection_paths"] = paths;
                    context["outbound_dial_failures"] =
                        clash_client_core::api::dial_attempts(logs.as_deref().ok());
                    if let Err(error) = &logs {
                        context["log_error"] = json!(error);
                    }
                    let helper_log = platform::network_helper_log();
                    let mut report = clash_client_core::support::issue_report(
                        &root,
                        context,
                        logs.unwrap_or_default(),
                        helper_log.as_deref(),
                    );
                    report["data"]["host_routes"] = routes;
                    let path = root.join("diagnostics").join(format!(
                        "cor-diagnose-{}.json",
                        chrono::Utc::now().format("%Y%m%d-%H%M%S%.3f")
                    ));
                    let bytes = serde_json::to_vec_pretty(&report)?;
                    clash_of_rust::config::atomic_write(&path, &bytes)?;
                    let url =
                        reporting.then(|| clash_client_core::support::issue_draft_url(&report));
                    Ok((path.display().to_string(), url))
                })
                .await
                .map_err(|error| format!("{error:#}"))?
                .map_err(|error| format!("{error:#}"))
            },
            Message::DiagnosticsExported,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dismissing_a_tray_warning_keeps_the_failure_in_diagnostics() {
        let mut app = App::initial_state(Err(anyhow::anyhow!("initializing")), None);
        app.tray_failure = Some("当前桌面没有可用托盘宿主".into());
        app.prepare_initialization(None);
        app.dismiss_notice();
        let startup = app.startup_diagnostics();
        assert_eq!(startup["tray_state"], "failed");
        assert_eq!(startup["tray_error"], "当前桌面没有可用托盘宿主");
        assert!(!app.notice_visible);
        assert!(app.core_failure.is_none());
    }

    #[test]
    fn yaml_warnings_use_actual_recovery_and_keep_safe_diagnostics_after_dismissal() {
        use clash_client_core::config::documents::{ApplyStage, Failure, Operation, Recovery};

        let mut app = App::initial_state(Err(anyhow::anyhow!("initializing")), None);
        app.dismiss_notice();
        app.presentation_language = Language::English;
        let cause = anyhow::anyhow!("synthetic core details");
        app.show_yaml_failure(Failure::new(
            Operation::Apply,
            &Recovery::Restored.with_failure(ApplyStage::Reload, &cause),
        ));
        assert!(app.notice_visible && app.error && !app.notice_critical);
        assert!(app.notice.contains("Core reload failed"));
        app.show_yaml_failure(Failure::new(
            Operation::Apply,
            &Recovery::RuntimeFailed.with_failure(ApplyStage::HealthCheck, &cause),
        ));
        assert!(app.notice_visible && app.error && app.notice_critical);
        assert!(app.notice.contains("Core health check failed after reload"));
        app.show_yaml_failure(Failure::new(
            Operation::ReadExternal,
            &anyhow::anyhow!("synthetic path /fixture/private/view.yaml"),
        ));
        assert!(app.notice_critical);
        app.dismiss_notice();
        let context = app.diagnostic_context("");
        let events = context["events"].as_array().unwrap();
        assert_eq!(events[events.len() - 2]["level"], "critical");
        assert_eq!(events[events.len() - 2]["failed_stage"], "health_check");
        assert_eq!(events.last().unwrap()["code"], "yaml_external_read_failed");
        assert!(!context.to_string().contains("/fixture/private"));
        assert!(!context.to_string().contains("synthetic core details"));
    }

    #[test]
    fn exported_context_is_independent_of_the_notice_and_report_languages() {
        let snapshot = |language| {
            let mut app = App::initial_state(Err(anyhow::anyhow!("initializing")), None);
            app.dismiss_notice();
            app.presentation_language = language;
            let _ = app.claude_event(claude_view::Event::Cancel);
            app.network_tool = network_tools::Tool::Dns.index();
            app.set_network_result(NetworkResult::Report(network_tools::Report {
                schema: 1,
                tool: network_tools::Tool::Dns,
                target: "https://example.test".into(),
                elapsed_ms: 42,
                status: "partial",
                entries: vec![network_tools::Entry {
                    label: "系统 DNS".into(),
                    detail: "外部解析器诊断原文".into(),
                    success: Some(false),
                    code: "dns_failed",
                    detail_english: Some("display-only detail".into()),
                }],
            }));
            app.show_critical("系统通知失败：无法连接桌面通知会话: D-Bus: 原文".into());
            let _ = app.update(Message::DiagnosticsExported(Ok((
                "/tmp/诊断.json".into(),
                None,
            ))));
            let displayed = app.display_notice().into_owned();
            assert_eq!(
                app.test_results[0],
                language.text("检查状态 · 部分完成 · 42 ms", "Status · Partial · 42 ms")
            );
            assert!(displayed.contains(language.text("诊断已导出", "Diagnostics exported")));
            app.presentation_language = if language == Language::English {
                Language::SimplifiedChinese
            } else {
                Language::English
            };
            let context = app.diagnostic_context(&displayed);
            assert_eq!(context["error"], context["notice"]);
            assert_eq!(
                context["notice"],
                "系统通知失败：无法连接桌面通知会话: D-Bus: 原文"
            );
            assert_eq!(context["notice_level"], "critical");
            assert_eq!(context["network_tool"], "dns");
            assert_eq!(context["network_test_codes"], json!(["dns_failed"]));
            assert_eq!(context["network_tests"][2], "系统 DNS · 外部解析器诊断原文");
            assert_eq!(context["claude_status"], "已停止检测，已获得的报告保留。");
            json!({
                "error":context["error"],"notice":context["notice"],"notice_level":context["notice_level"],
                "network_tool":context["network_tool"],"network_tests":context["network_tests"],
                "network_test_codes":context["network_test_codes"],"claude_status":context["claude_status"],
            })
        };
        assert_eq!(
            snapshot(Language::English),
            snapshot(Language::SimplifiedChinese)
        );
    }

    #[test]
    fn repeated_diagnostics_keep_visible_notice_followups() {
        let mut app = App::initial_state(Err(anyhow::anyhow!("initializing")), None);
        app.dismiss_notice();
        app.presentation_language = Language::English;
        let primary = "界面与后台版本不一致，请重新安装完整客户端。";
        app.show_critical(primary.into());
        let first = app.diagnostic_context(&app.display_notice());

        let _ = app.update(Message::DiagnosticsExported(Ok((
            "/tmp/诊断.json".into(),
            None,
        ))));
        let _ = app.update(Message::IssueOpened(Err(
            "外部浏览器故障: diagnostic-test-credential".into(),
        )));
        let second = app.diagnostic_context(&app.display_notice());
        assert_eq!(second["error"], primary);
        assert_eq!(second["notice"], primary);
        assert_eq!(second["notice_level"], "critical");
        assert_eq!(
            second["notice_followups"],
            json!([
                "诊断已导出：/tmp/诊断.json",
                "无法打开问题反馈页面：外部浏览器故障: diagnostic-test-credential"
            ])
        );
        assert_eq!(first["notice_followups"], json!([]));

        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("settings.json"),
            br#"{"secret":"diagnostic-test-credential"}"#,
        )
        .unwrap();
        let report = clash_client_core::support::issue_report(root.path(), second, vec![], None);
        assert_eq!(
            report["data"]["context"]["notice_followups"][1],
            "无法打开问题反馈页面：外部浏览器故障: [已隐藏]"
        );
        assert!(!report.to_string().contains("diagnostic-test-credential"));

        app.dismiss_notice();
        let dismissed = app.diagnostic_context("");
        assert_eq!(dismissed["notice_followups"], json!([]));
        assert!(
            dismissed["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|event| event["error"].as_str().unwrap().contains("外部浏览器故障"))
        );
    }

    #[test]
    fn desktop_validation_and_update_errors_are_exported_without_display_translation() {
        let mut app = App::initial_state(Err(anyhow::anyhow!("initializing")), None);
        app.dismiss_notice();
        app.presentation_language = Language::English;
        app.mixed_port = "0".into();
        let _ = app.update(Message::SavePorts);
        let display = app.display_notice();
        assert_eq!(display, "Port must be an integer from 1 to 65535");
        let context = app.diagnostic_context(&display);
        assert_eq!(context["error"], "端口必须为 1–65535 的整数");
        assert_eq!(context["events"][0]["error"], context["error"]);
        assert_eq!(
            app.diagnostic_context("Enable DNS override first")["error"],
            "Enable DNS override first"
        );

        app.settings.dns_override = false;
        let _ = app.update(Message::FakeIpAdd);
        assert_eq!(
            app.diagnostic_context("Enable DNS override first")["error"],
            "请先开启 DNS 覆盖"
        );

        app.update_outcome("更新失败：安装助手无法启动，请重试".into(), true);
        let display = app.display_notice();
        assert_eq!(
            display,
            "Update failed: Could not start the installation helper; try again"
        );
        let context = app.diagnostic_context(&display);
        assert_eq!(context["error"], "更新失败：安装助手无法启动，请重试");
        assert_eq!(context["update"]["failure"], context["error"]);
        assert_eq!(context["update"]["pending_failure"], context["error"]);
    }
}
