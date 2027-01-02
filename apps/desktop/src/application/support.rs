use super::*;
use serde_json::json;
use std::path::PathBuf;

pub(super) fn pick_file(
    language: Language,
    theme: bool,
    save_name: Option<String>,
) -> Task<Result<Option<PathBuf>, String>> {
    #[cfg(target_os = "macos")]
    {
        runtime::native::call(move |host| host.pick_file(theme, save_name)).then(move |session| {
            Task::perform(
                async move {
                    session?.await.unwrap_or_else(|_| {
                        Err(clash_of_rust::file_dialog::closed_message(language).into())
                    })
                },
                std::convert::identity,
            )
        })
    }
    #[cfg(not(target_os = "macos"))]
    Task::perform(
        clash_of_rust::file_dialog::choose(language, theme, save_name),
        std::convert::identity,
    )
}

#[derive(Clone)]
pub(super) enum Export {
    Diagnostics(Option<String>),
    Logs,
    Region,
}

impl Export {
    fn name(&self) -> String {
        let (prefix, extension) = match self {
            Self::Diagnostics(_) => ("cor-diagnose", "json"),
            Self::Logs => ("logs-export", "txt"),
            Self::Region => ("claude-region", "json"),
        };
        format!(
            "{prefix}-{}.{extension}",
            chrono::Utc::now().format("%Y%m%d-%H%M%S%.3f")
        )
    }

    fn completed(self, result: Result<String, String>) -> Message {
        match self {
            Self::Diagnostics(url) => Message::DiagnosticsExported(result.map(|path| (path, url))),
            Self::Logs => Message::LogsExported(result),
            Self::Region => Message::Claude(claude_view::Event::Completed(
                result.map(|path| format!("报告已导出：{path}")),
            )),
        }
    }
}

pub(super) fn save_export(
    language: Language,
    export: Export,
    bytes: Result<Vec<u8>, String>,
) -> Task<Message> {
    let bytes = match bytes {
        Ok(bytes) => Arc::new(bytes),
        Err(error) => return Task::done(export.completed(Err(error))),
    };
    pick_file(language, false, Some(export.name()))
        .then(move |choice| write_export(export.clone(), bytes.clone(), choice))
}

fn write_export(
    export: Export,
    bytes: Arc<Vec<u8>>,
    choice: Result<Option<PathBuf>, String>,
) -> Task<Message> {
    let path = match choice {
        Ok(Some(path)) => path,
        Ok(None) => return Task::done(Message::ExportCancelled),
        Err(error) => return Task::done(export.completed(Err(error))),
    };
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                clash_of_rust::config::atomic_write(&path, &bytes)
                    .map(|()| path.display().to_string())
                    .map_err(|e| format!("{e:#}"))
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| export.completed(result),
    )
}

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
            "mode":self.snapshot.mode,
            "proxy":format!("{:?}",self.snapshot.proxy_mode()),
            "proxy_settings":clash_client_core::support::proxy_settings_summary(&self.settings),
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
        clash_client_core::config::appearance::Appearance::current(&self.settings).unlocked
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

    pub(super) fn prepare_logs(&mut self) -> Task<Message> {
        if self.picking_file || self.exiting {
            return Task::none();
        }
        self.picking_file = true;
        let engine = self.engine.clone();
        let language = self.presentation_language;
        Task::perform(
            async move {
                // The background service only supplies a snapshot. It never receives the destination.
                let read = async {
                    let engine = engine.ok_or_else(|| {
                        language
                            .text("后台尚未就绪", "Backend is not ready")
                            .to_string()
                    })?;
                    let engine = engine.lock().await;
                    let logs = if let Some(remote) = engine.diagnostic_remote() {
                        drop(engine);
                        remote
                            .request::<Vec<String>>(clash_client_runtime::control::Command::Logs {
                                clear: false,
                            })
                            .await
                    } else {
                        engine.log_snapshot()
                    };
                    logs.map(|lines| lines.join("\n").into_bytes())
                        .map_err(|e| format!("{e:#}"))
                };
                tokio::time::timeout(Duration::from_secs(5), read)
                    .await
                    .map_err(|_| {
                        language
                            .text("读取后台日志超过 5 秒", "Timed out reading backend logs")
                            .to_string()
                    })?
            },
            std::convert::identity,
        )
        .then(move |bytes| save_export(language, Export::Logs, bytes))
    }

    pub(super) fn prepare_diagnostics(&mut self, context: &str, reporting: bool) -> Task<Message> {
        if self.diagnosing || self.picking_file || self.exiting {
            return Task::none();
        }
        self.diagnosing = true;
        self.picking_file = true;
        let language = self.presentation_language;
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
                tokio::task::spawn_blocking(move || -> anyhow::Result<(Vec<u8>, Option<String>)> {
                    let mut context = context;
                    context["desktop_startup"]["autostart"] =
                        match clash_of_rust::config::Store::default_root()
                            .and_then(|data| platform::autostart(&data))
                        {
                            Ok(mode) => json!({"state":"collected",
                            "enabled":mode != platform::Autostart::Off,"mode":mode}),
                            Err(error) => {
                                json!({"state":"unavailable","error":format!("{error:#}")})
                            }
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
                    let bytes = serde_json::to_vec_pretty(&report)?;
                    let url =
                        reporting.then(|| clash_client_core::support::issue_draft_url(&report));
                    Ok((bytes, url))
                })
                .await
                .map_err(|error| format!("{error:#}"))?
                .map_err(|error| format!("{error:#}"))
            },
            std::convert::identity,
        )
        .then(move |result| match result {
            Ok((bytes, url)) => save_export(language, Export::Diagnostics(url), Ok(bytes)),
            Err(error) => Task::done(Message::DiagnosticsExported(Err(error))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn exports_only_write_the_selected_path_and_report_success_after_persisting() {
        use futures_util::StreamExt;
        let dir = tempfile::tempdir().unwrap();
        let bytes = Arc::new(b"fixture".to_vec());
        let issue = Export::Diagnostics(Some("https://example.test".into()));
        for export in [issue.clone(), Export::Logs, Export::Region] {
            let mut cancel = write_export(export.clone(), bytes.clone(), Ok(None));
            assert!(matches!(
                cancel.0.next().await,
                Some(Message::ExportCancelled)
            ));
            assert!(cancel.0.next().await.is_none());
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
            let path = dir.path().join(format!("用户 自选 {}", export.name()));
            let mut task = write_export(export, bytes.clone(), Ok(Some(path.clone())));
            let message = task.0.next().await.unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), *bytes);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
            let expected = path.display().to_string();
            match message {
                Message::DiagnosticsExported(Ok((saved, Some(url)))) => {
                    assert_eq!(saved, expected);
                    assert_eq!(url, "https://example.test");
                }
                Message::LogsExported(Ok(saved)) => assert_eq!(saved, expected),
                Message::Claude(claude_view::Event::Completed(Ok(saved))) => {
                    assert!(saved.ends_with(&expected))
                }
                other => panic!("unexpected export result {other:?}"),
            }
            std::fs::remove_file(path).unwrap();
        }
        for choice in [
            Err("picker unavailable".into()),
            Ok(Some(dir.path().to_owned())),
        ] {
            let mut failed = write_export(issue.clone(), bytes.clone(), choice);
            assert!(matches!(
                failed.0.next().await,
                Some(Message::DiagnosticsExported(Err(_)))
            ));
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }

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
