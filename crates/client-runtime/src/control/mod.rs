//! Authenticated, local-only commands shared by GUI and CLI owners.
#[cfg(windows)]
mod background;
mod dispatch;
#[cfg(windows)]
pub use background::helper_main as background_helper_main;
mod gui;
mod mutations;
pub(crate) mod network;
mod subscriptions;
mod transport;
use crate::{
    assets::GeoManifest,
    config::{Profile, Settings},
    engine::{ProxyMode, Scope},
};
#[cfg(all(test, any(windows, target_os = "macos")))]
pub(crate) use dispatch::prepare_update_handoff;
pub use gui::{GuiSession, gui_exit_requested, gui_pid, request_gui_exit};
pub use mutations::RuleChange;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
pub use transport::{Endpoint, Remote, Server, serve};

pub const PROTOCOL: u32 = 3;
pub const REQUEST_LIMIT: usize = 8 * 1024 * 1024;
pub const RESPONSE_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Owner {
    Gui,
    Daemon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    #[serde(default)]
    pub view_revision: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<clash_client_core::api::MeasurementDiagnostic>,
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub geo: GeoManifest,
    pub running: bool,
    pub version: String,
    pub owner: Owner,
    pub executable: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Poll {
    pub meta: Meta,
    pub snapshot: crate::engine::Snapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "kebab-case")]
pub enum Command {
    Meta,
    RuntimeDiagnostics,
    Snapshot {
        scope: Scope,
        header: bool,
    },
    Start,
    Stop,
    Restart,
    RecoverNetwork,
    RecoverUnreachable,
    Shutdown,
    Quit,
    Settings {
        settings: Box<Settings>,
        expected: Option<Value>,
    },
    RuleOverrides {
        overrides: crate::config::RuleOverrides,
    },
    ConfigSet {
        key: String,
        value: Value,
    },
    RuleChange {
        id: String,
        change: RuleChange,
    },
    ActiveShortcut {
        id: String,
        index: usize,
        enabled: bool,
    },
    Ports {
        mixed: u16,
    },
    Import {
        name: String,
        source: String,
        id: Option<String>,
        // Older clients omit this field and may intentionally replace the source.
        #[serde(default)]
        expect_current: bool,
    },
    EditProfile {
        id: String,
        name: String,
        source: String,
    },
    Activate {
        id: String,
    },
    DeleteProfile {
        id: String,
    },
    RuleDocument {
        id: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        summary_only: bool,
    },
    SaveRules {
        id: String,
        rules: crate::rule_manager::ProfileRules,
        expected: Option<String>,
    },
    GlobalOverrideDocument,
    SubscriptionSource {
        request: crate::config::source_view::Request,
    },
    SaveGlobalOverride {
        change: crate::config::overrides::Change,
    },
    CheckGlobalOverride {
        change: crate::config::overrides::Change,
    },
    Select {
        group: String,
        node: String,
    },
    Mode {
        mode: String,
    },
    Proxy {
        mode: ProxyMode,
        /// With `Off`: connect directly instead of keeping the local port
        /// routed through the nodes.
        #[serde(default)]
        direct: bool,
    },
    Protect {
        enabled: bool,
    },
    TrayNodes,
    Delay {
        name: Option<String>,
        group: bool,
    },
    Close {
        id: Option<String>,
    },
    Logs {
        clear: bool,
    },
    ExportLogs,
    RecordFailure {
        message: String,
    },
    GeoUpdate,
    MihomoStatus,
    MihomoCheck,
    MihomoUpdate,
    /// Same as selecting the bundled core; kept for older clients.
    MihomoReset,
    MihomoReleases,
    MihomoInstall {
        version: String,
    },
    MihomoSelect {
        version: clash_client_core::cores::Selection,
    },
    MihomoRemove {
        version: String,
    },
    OxidepathCheck,
    OxidepathUpdate,
    OxidepathReleases,
    OxidepathInstall {
        version: String,
    },
    OxidepathSelect {
        version: clash_client_core::cores::Selection,
    },
    OxidepathRemove {
        version: String,
    },
    GeoInstall {
        path: PathBuf,
    },
    CheckConfig,
    EffectiveConfig,
    Notify {
        title: String,
        message: String,
    },
    Autostart {
        enabled: Option<bool>,
        /// Together with `enabled`; an older owner ignores it.
        #[serde(default)]
        boot: bool,
    },
    UpdateInstall,
    UpdatePrepareTerminal,
    UpdateSelected {
        version: String,
        preview: bool,
        terminal: bool,
        #[serde(default)]
        start_after_install: bool,
    },
    UpdateCommitTerminal {
        directory: PathBuf,
    },
}

impl Command {
    pub(crate) fn check_protection(&self, settings: &Settings) -> anyhow::Result<()> {
        match self {
            Self::Settings { settings: next, .. } => settings.require_settings_change(next),
            Self::ConfigSet { key, value } => {
                let next = mutations::setting(settings, key, value.clone())?;
                settings.require_settings_change(&next)
            }
            Self::Meta
            | Self::MihomoStatus
            | Self::RuntimeDiagnostics
            | Self::Start
            | Self::Snapshot { .. }
            | Self::RuleDocument { .. }
            | Self::GlobalOverrideDocument
            | Self::SubscriptionSource { .. }
            | Self::TrayNodes
            | Self::Delay { .. }
            | Self::RecoverUnreachable
            | Self::Logs { .. }
            | Self::ExportLogs
            | Self::RecordFailure { .. }
            | Self::CheckConfig
            | Self::EffectiveConfig
            | Self::Notify { .. }
            | Self::Autostart { enabled: None, .. }
            | Self::Protect { enabled: false } => Ok(()),
            Self::Stop
            | Self::Restart
            | Self::RecoverNetwork
            | Self::Shutdown
            | Self::Quit
            | Self::RuleOverrides { .. }
            | Self::RuleChange { .. }
            | Self::ActiveShortcut { .. }
            | Self::Ports { .. }
            | Self::Import { .. }
            | Self::EditProfile { .. }
            | Self::Activate { .. }
            | Self::DeleteProfile { .. }
            | Self::SaveRules { .. }
            | Self::SaveGlobalOverride { .. }
            | Self::CheckGlobalOverride { .. }
            | Self::Select { .. }
            | Self::Mode { .. }
            | Self::Proxy { .. }
            | Self::Protect { enabled: true }
            | Self::Close { .. }
            | Self::GeoUpdate
            | Self::MihomoCheck
            | Self::MihomoUpdate
            | Self::MihomoReset
            | Self::MihomoReleases
            | Self::MihomoInstall { .. }
            | Self::MihomoSelect { .. }
            | Self::MihomoRemove { .. }
            | Self::OxidepathCheck
            | Self::OxidepathUpdate
            | Self::OxidepathReleases
            | Self::OxidepathInstall { .. }
            | Self::OxidepathSelect { .. }
            | Self::OxidepathRemove { .. }
            | Self::GeoInstall { .. }
            | Self::Autostart {
                enabled: Some(_), ..
            }
            | Self::UpdateInstall
            | Self::UpdatePrepareTerminal
            | Self::UpdateSelected { .. }
            | Self::UpdateCommitTerminal { .. } => settings.require_mutable(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Request {
    protocol: u32,
    token: String,
    operation: Command,
}
#[derive(Serialize, Deserialize)]
struct Reply<T = Value> {
    result: T,
    error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    geo_restore: Option<clash_client_core::geodata::Restore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    yaml_error: Option<YamlError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    yaml_details: Option<crate::config::documents::FailureDetails>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum YamlError {
    Recovery(crate::config::documents::Recovery),
    Syntax(crate::config::documents::SyntaxLocation),
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Payload {
    Json(Value),
    Snapshot(Box<Poll>),
    RuleDocument(Box<crate::rule_manager::Document>),
    RuleShortcutStatus {
        #[serde(flatten)]
        status: crate::rule_manager::ShortcutStatus,
        #[serde(skip)]
        source_bytes: usize,
    },
}

impl From<Value> for Payload {
    fn from(value: Value) -> Self {
        Self::Json(value)
    }
}

impl Payload {
    fn shutdown_requested(&self) -> bool {
        matches!(self, Self::Json(value) if value.get("shutdown").and_then(Value::as_bool) == Some(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additive_command_fields_keep_legacy_wire_defaults() {
        let legacy = serde_json::json!({
            "command": "import", "name": "example", "source": "https://example.invalid/sub",
            "id": null
        });
        let parsed: Command = serde_json::from_value(legacy).unwrap();
        assert!(matches!(
            parsed,
            Command::Import {
                expect_current: false,
                ..
            }
        ));
        let mut current = serde_json::to_value(parsed).unwrap();
        current["future_field"] = serde_json::json!(true);
        assert!(matches!(
            serde_json::from_value::<Command>(current).unwrap(),
            Command::Import {
                expect_current: false,
                ..
            }
        ));
        assert!(
            serde_json::from_value::<Command>(serde_json::json!({"command": "unknown-command"}))
                .is_err()
        );
    }

    #[test]
    fn terminal_update_start_preference_defaults_to_legacy_recovery() {
        let legacy = serde_json::json!({
            "command": "update-selected", "version": "0.7.2",
            "preview": false, "terminal": true,
        });
        assert!(matches!(
            serde_json::from_value::<Command>(legacy.clone()).unwrap(),
            Command::UpdateSelected {
                start_after_install: false,
                ..
            }
        ));
        let mut current = legacy;
        current["start_after_install"] = serde_json::json!(true);
        assert!(matches!(
            serde_json::from_value::<Command>(current).unwrap(),
            Command::UpdateSelected {
                start_after_install: true,
                ..
            }
        ));
    }

    fn protected_settings() -> Settings {
        use crate::claude_check::protection::{Previous, Protection};
        let profile = uuid::Uuid::new_v4().to_string();
        Settings {
            active_profile: Some(profile.clone()),
            claude_protection: Some(std::sync::Arc::new(Protection::new(
                profile,
                "node".into(),
                Previous {
                    mode: "rule".into(),
                    proxy_mode: ProxyMode::Off,
                    selectors: Default::default(),
                },
            ))),
            ..Settings::default()
        }
    }

    #[test]
    fn protection_accepts_display_patches_but_rejects_combined_network_changes() {
        let settings = protected_settings();
        for (key, value) in [
            ("theme_mode", serde_json::json!("light")),
            ("accent_color", serde_json::json!("blue")),
            ("text_scale", serde_json::json!(125)),
            ("tray_speed", serde_json::json!(true)),
        ] {
            assert!(
                Command::ConfigSet {
                    key: key.into(),
                    value
                }
                .check_protection(&settings)
                .is_ok(),
                "display setting {key} must remain available"
            );
        }
        let mut next = settings.clone();
        next.text_scale = 125;
        assert!(
            Command::Settings {
                settings: next.clone().into(),
                expected: None
            }
            .check_protection(&settings)
            .is_ok()
        );
        next.application_rules.insert(
            "profile".into(),
            std::sync::Arc::new(vec![clash_client_core::application_rules::Rule {
                package: "org.example.browser".into(),
                target: clash_client_core::application_rules::Target::default(),
                reject_missing: false,
                group: None,
            }]),
        );
        assert!(
            Command::Settings {
                settings: next.into(),
                expected: None
            }
            .check_protection(&settings)
            .is_err()
        );
    }

    #[test]
    fn protection_rejects_mutations_but_keeps_observation_and_disable_available() {
        let settings = protected_settings();
        for allowed in [
            Command::Meta,
            Command::MihomoStatus,
            Command::Start,
            Command::Snapshot {
                scope: Scope::Other,
                header: false,
            },
            Command::RuleDocument {
                id: "fixture".into(),
                summary_only: false,
            },
            Command::GlobalOverrideDocument,
            Command::TrayNodes,
            Command::Delay {
                name: None,
                group: false,
            },
            Command::RecoverUnreachable,
            Command::RuntimeDiagnostics,
            Command::Logs { clear: false },
            Command::Logs { clear: true },
            Command::ExportLogs,
            Command::RecordFailure {
                message: "fixture".into(),
            },
            Command::CheckConfig,
            Command::EffectiveConfig,
            Command::Notify {
                title: "fixture".into(),
                message: "fixture".into(),
            },
            Command::Autostart {
                enabled: None,
                boot: false,
            },
            Command::Protect { enabled: false },
            Command::ConfigSet {
                key: "ipv6".into(),
                value: serde_json::json!(settings.ipv6),
            },
        ] {
            assert!(allowed.check_protection(&settings).is_ok());
        }
        for blocked in [
            Command::Stop,
            Command::Restart,
            Command::RecoverNetwork,
            Command::Shutdown,
            Command::Quit,
            Command::GeoUpdate,
            Command::MihomoCheck,
            Command::MihomoUpdate,
            Command::MihomoReset,
            Command::MihomoReleases,
            Command::MihomoInstall {
                version: "v1.19.36".into(),
            },
            Command::MihomoSelect {
                version: clash_client_core::cores::Selection::Auto,
            },
            Command::MihomoRemove {
                version: "v1.19.36".into(),
            },
            Command::OxidepathCheck,
            Command::OxidepathUpdate,
            Command::OxidepathReleases,
            Command::OxidepathInstall {
                version: "v0.1.0-alpha.14".into(),
            },
            Command::OxidepathSelect {
                version: clash_client_core::cores::Selection::Auto,
            },
            Command::OxidepathRemove {
                version: "v0.1.0-alpha.14".into(),
            },
            Command::GeoInstall {
                path: "/tmp/geo".into(),
            },
            Command::UpdateInstall,
            Command::UpdatePrepareTerminal,
            Command::UpdateSelected {
                version: "0.7.1".into(),
                preview: false,
                terminal: true,
                start_after_install: true,
            },
            Command::UpdateCommitTerminal {
                directory: "/tmp/update".into(),
            },
            Command::RuleOverrides {
                overrides: crate::config::RuleOverrides::default(),
            },
            Command::SaveGlobalOverride {
                change: crate::config::overrides::Change {
                    text: "prepend-rules: []".into(),
                    enabled: true,
                    revision: "fixture".into(),
                    expected_enabled: false,
                },
            },
            Command::ConfigSet {
                key: "ipv6".into(),
                value: serde_json::json!(!settings.ipv6),
            },
            Command::RuleChange {
                id: "fixture".into(),
                change: RuleChange::Add {
                    raw: "MATCH,DIRECT".into(),
                    position: 1,
                    enabled: true,
                },
            },
            Command::ActiveShortcut {
                id: "fixture".into(),
                index: 0,
                enabled: true,
            },
            Command::Ports { mixed: 7897 },
            Command::Import {
                name: "fixture".into(),
                source: "https://example.test".into(),
                id: None,
                expect_current: false,
            },
            Command::EditProfile {
                id: "fixture".into(),
                name: "fixture".into(),
                source: "https://example.test".into(),
            },
            Command::Activate {
                id: "fixture".into(),
            },
            Command::DeleteProfile {
                id: "fixture".into(),
            },
            Command::SaveRules {
                id: "fixture".into(),
                rules: crate::rule_manager::ProfileRules::default(),
                expected: None,
            },
            Command::Settings {
                settings: Settings::default().into(),
                expected: None,
            },
            Command::Select {
                group: "GLOBAL".into(),
                node: "DIRECT".into(),
            },
            Command::Mode {
                mode: "rule".into(),
            },
            Command::Proxy {
                mode: ProxyMode::Off,
                direct: true,
            },
            Command::Protect { enabled: true },
            Command::Close { id: None },
            Command::Autostart {
                enabled: Some(false),
                boot: false,
            },
        ] {
            assert!(
                blocked.check_protection(&settings).is_err(),
                "{blocked:?} must be rejected during protection"
            );
        }
    }

    #[tokio::test]
    async fn active_shortcut_rechecks_profile_and_inclusion_at_the_owner() {
        use crate::config::Store;
        use std::sync::Arc;
        use tokio::sync::Mutex;

        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().into()).unwrap();
        let first = uuid::Uuid::new_v4().to_string();
        let second = uuid::Uuid::new_v4().to_string();
        let path = store.profile_path(&first).unwrap();
        let plain = "proxies: []\nrules:\n  - MATCH,DIRECT\n";
        let included =
            "proxies: []\nrules:\n  - GEOSITE,category-ads-all,REJECT\n  - MATCH,DIRECT\n";
        std::fs::write(&path, plain).unwrap();
        let mut engine = crate::engine::test_support::fixture(store.clone());
        engine.profiles = [first.clone(), second.clone()]
            .into_iter()
            .map(|id| Profile {
                id,
                name: "fixture".into(),
                source: "fixture.yaml".into(),
                updated: 0,
                usage: None,
                builtin: false,
            })
            .collect();
        engine.settings.active_profile = Some(first.clone());
        engine.settings.rule_profiles.insert(
            first.clone(),
            Arc::new(crate::rule_manager::ProfileRules::default()),
        );
        store.save_settings(&engine.settings).unwrap();
        let shared = Arc::new(Mutex::new(engine));
        let meta = dispatch::execute(&shared, Command::Meta, Owner::Daemon, None)
            .await
            .unwrap();
        let meta = serde_json::to_value(meta).unwrap();
        assert_eq!(
            meta["settings"]["active_profile"].as_str(),
            Some(first.as_str())
        );
        let document = dispatch::execute(
            &shared,
            Command::RuleDocument {
                id: first.clone(),
                summary_only: false,
            },
            Owner::Daemon,
            None,
        )
        .await
        .unwrap();
        assert!(matches!(&document, Payload::RuleDocument(_)));
        let bytes = serde_json::to_vec(&Reply {
            result: document,
            error: None,
            geo_restore: None,
            yaml_error: None,
            yaml_details: None,
        })
        .unwrap();
        let reply: Reply<crate::rule_manager::Document> = serde_json::from_slice(&bytes).unwrap();
        assert!(reply.error.is_none());
        let expected = crate::rule_manager::Document::from_raw(&first, false, plain).unwrap();
        assert_eq!(
            serde_json::to_value(reply.result).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
        let summary = dispatch::execute(
            &shared,
            Command::RuleDocument {
                id: first.clone(),
                summary_only: true,
            },
            Owner::Daemon,
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            serde_json::to_value(summary).unwrap(),
            serde_json::json!({"profile_id": first, "builtin": false, "included": expected.included})
        );
        let updated = format!(
            "proxies: []\nrules:\n  - '{}'\n",
            clash_client_core::config::SUBSCRIPTION_RULES[0]
        );
        std::fs::write(&path, &updated).unwrap();
        let summary = dispatch::execute(
            &shared,
            Command::RuleDocument {
                id: first.clone(),
                summary_only: true,
            },
            Owner::Daemon,
            None,
        )
        .await
        .unwrap();
        assert_eq!(serde_json::to_value(summary).unwrap()["included"][0], true);
        std::fs::write(&path, plain).unwrap();

        {
            let mut engine = shared.lock().await;
            engine.settings.active_profile = Some(second);
            store.save_settings(&engine.settings).unwrap();
        }
        let saved = std::fs::read(store.root.join("settings.json")).unwrap();
        let command = || Command::ActiveShortcut {
            id: first.clone(),
            index: 0,
            enabled: true,
        };
        let error = dispatch::execute(&shared, command(), Owner::Daemon, None)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("当前订阅已变化"), "{error:#}");
        assert_eq!(
            std::fs::read(store.root.join("settings.json")).unwrap(),
            saved
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), plain);

        {
            let mut engine = shared.lock().await;
            engine.settings.active_profile = Some(first.clone());
            store.save_settings(&engine.settings).unwrap();
        }
        std::fs::write(&path, included).unwrap();
        let saved = std::fs::read(store.root.join("settings.json")).unwrap();
        let error = dispatch::execute(&shared, command(), Owner::Daemon, None)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("订阅已包含此规则"), "{error:#}");
        assert_eq!(
            std::fs::read(store.root.join("settings.json")).unwrap(),
            saved
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), included);
        let error = dispatch::execute(
            &shared,
            Command::ActiveShortcut {
                id: first,
                index: 5,
                enabled: true,
            },
            Owner::Daemon,
            None,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("未知快捷规则"), "{error:#}");
        assert_eq!(
            std::fs::read(store.root.join("settings.json")).unwrap(),
            saved
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), included);
    }
}
