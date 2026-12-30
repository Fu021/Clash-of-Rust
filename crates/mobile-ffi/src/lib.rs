//! Platform-neutral mobile session. JNI, VpnService and Slint stay in their hosts.
use anyhow::{Context, Result, ensure};
pub use clash_client_core as core;
use core::{
    api::{Api, Connections, Proxies},
    config::{
        Profile, Settings, Store, atomic_write,
        documents::{ApplyStage, Recovery},
    },
    rule_manager::{CustomRule, Document, ProfileRules},
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Instant};

pub mod application_rules;
pub mod cores;
pub mod documents;
pub mod overview;

pub const PROTECTION_RECOVERY_FILE: &str = "protection-recovery.json";

pub enum ProtectionRecoveryCommit {
    Committed,
    Unconfirmed(anyhow::Error),
}

pub trait NativeHost: Send + Sync + 'static {
    fn request(&self, value: Value) -> Result<Value>;
    fn notify(&self, title: &str, message: &str, interactive: bool) -> Result<()> {
        ensure!(
            title.len() <= 128
                && message.len() <= 2048
                && !title.contains('\0')
                && !message.contains('\0'),
            "系统通知内容无效"
        );
        self.request(
            json!({"op":"notify","title":title,"message":message,"request_permission":interactive}),
        )?;
        Ok(())
    }
}

/// Native status objects may contain an empty error; only actual failures fail a request.
pub fn native_response(value: Value) -> Result<Value> {
    if let Some(message) = value
        .get("error")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        anyhow::bail!("{message}");
    }
    Ok(value)
}

pub fn protection_request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Controller I/O runs outside the presentation loop. A host can cancel an old
/// snapshot when navigating or replacing the controller without losing UI events.
pub struct Snapshot {
    proxies: Option<Proxies>,
    connections: Option<Connections>,
    stats: core::api::ConnectionStats,
    at: Instant,
}
impl Snapshot {
    pub fn has_proxies(&self) -> bool {
        self.proxies.is_some()
    }

    pub async fn fetch(api: &Api, page: i32, refresh_route: bool) -> Result<Self> {
        let proxies = async {
            if refresh_route || matches!(page, 0 | 1) {
                api.get("proxies").await.map(Some)
            } else {
                Ok(None)
            }
        };
        let connections = async {
            if page == 0 {
                let preview: core::api::ConnectionPreview = api.get("connections").await?;
                let stats = core::api::ConnectionStats {
                    count: preview.count,
                    upload_total: preview.connections.upload_total,
                    download_total: preview.connections.download_total,
                };
                Ok::<_, anyhow::Error>((Some(preview.connections), stats))
            } else if matches!(page, 3 | 8) {
                let connections: Connections = api.get("connections").await?;
                let stats = core::api::ConnectionStats {
                    count: connections.connections.len(),
                    upload_total: connections.upload_total,
                    download_total: connections.download_total,
                };
                Ok::<_, anyhow::Error>((Some(connections), stats))
            } else {
                Ok((None, api.get("connections").await?))
            }
        };
        let (proxies, (connections, stats)) = tokio::try_join!(proxies, connections)?;
        Ok(Self {
            proxies,
            connections,
            stats,
            at: Instant::now(),
        })
    }
}

pub struct Session {
    pub store: Store,
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub api: Api,
    pub running: bool,
    pub vpn: bool,
    pub proxies: Proxies,
    pub connections: Connections,
    pub sampled: Option<Instant>,
    connection_sampled: Option<Instant>,
    pub count: usize,
    pub rates: (u64, u64),
    pub platform: Value,
    pub node: String,
    pub rule_profile: String,
    rule_document: Document,
    route: String,
    pub draft: ProfileRules,
    pub native: Arc<dyn NativeHost>,
}

impl Session {
    pub fn open(root: PathBuf, native: Arc<dyn NativeHost>) -> Result<Self> {
        let store = Store::at(root)?;
        core::profile_transaction::recover(&store.root)?;
        let saved_profiles = has_saved_profile_files(&store.root)?;
        if saved_profiles {
            for name in ["settings.json", "profiles.json"] {
                let path = store.root.join(name);
                match std::fs::symlink_metadata(&path) {
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        anyhow::bail!("订阅索引或设置缺失，但订阅文件仍在；请恢复原文件后重试");
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        }
        core::geodata::recover(&store.runtime())?;
        let protection_pending =
            match std::fs::symlink_metadata(store.root.join(PROTECTION_RECOVERY_FILE)) {
                Ok(_) => true,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
                Err(error) => return Err(error).context("Could not check for protection recovery"),
            };
        let mut settings = if protection_pending {
            read_saved_settings(&store.root)?
        } else {
            store.load_settings()?
        };
        let mut profiles = store.profiles()?;
        if saved_profiles {
            ensure!(
                !profiles.is_empty(),
                "订阅索引为空，但订阅文件仍在；请恢复原索引后重试"
            );
        }
        let first_profile =
            !protection_pending && profiles.is_empty() && settings.active_profile.is_none();
        if !first_profile {
            let has_active = |profiles: &[Profile]| {
                profiles
                    .iter()
                    .any(|profile| Some(&profile.id) == settings.active_profile.as_ref())
            };
            ensure!(has_active(&profiles), "当前订阅已丢失");
            if !protection_pending {
                profiles = store.migrate_profiles()?;
                ensure!(has_active(&profiles), "当前订阅已丢失");
            }
        }
        if !protection_pending && !profiles.iter().any(Profile::is_default) {
            let mut tx = core::profile_transaction::Transaction::new(&store.root)?;
            let id = uuid::Uuid::new_v4().to_string();
            profiles.push(Profile {
                builtin: true,
                id: id.clone(),
                name: "默认直连".into(),
                source: "default.yaml".into(),
                updated: 0,
                usage: None,
            });
            if first_profile {
                settings.active_profile = Some(id.clone());
            }
            tx.stage(
                &store.profile_path(&id)?,
                include_bytes!("../../../resources/default.yaml"),
            )?;
            tx.stage(
                &store.root.join("profiles.json"),
                &serde_json::to_vec_pretty(&profiles)?,
            )?;
            tx.stage(
                &store.root.join("settings.json"),
                &serde_json::to_vec_pretty(&settings)?,
            )?;
            tx.prepare()?;
            if let Err(error) = tx.commit() {
                tx.rollback()?;
                return Err(error);
            }
        }
        let id = settings.active_profile.as_deref().context("尚未选择订阅")?;
        let builtin = profiles
            .iter()
            .any(|profile| profile.id == id && profile.is_default());
        let draft = ProfileRules::for_profile(&settings, id, builtin)
            .as_ref()
            .clone();
        let document = Document::from_raw(
            id,
            builtin,
            &core::config::read_profile(&store.profile_path(id)?)?,
        )?;
        let rule_profile = id.to_owned();
        let route =
            core::active_route::root(&core::config::read_profile(&store.profile_path(id)?)?)?;
        let api = Api::new(&settings)?;
        Ok(Self {
            store,
            settings,
            profiles,
            api,
            running: false,
            vpn: false,
            proxies: Proxies::default(),
            connections: Connections::default(),
            sampled: None,
            connection_sampled: None,
            count: 0,
            rates: (0, 0),
            platform: json!({}),
            node: String::new(),
            rule_profile,
            rule_document: document,
            route,
            draft,
            native,
        })
    }

    fn ensure_storage_ready(&self) -> Result<()> {
        ensure!(
            !core::profile_transaction::pending(&self.store.root)?,
            "上次配置提交尚未恢复，请重新启动客户端"
        );
        Ok(())
    }

    /// Persist settings that do not change the generated runtime configuration.
    /// Use `commit_settings` when the change may affect networking, protection,
    /// the active profile, or the running core.
    pub fn save_preferences(&mut self, settings: Settings) -> Result<()> {
        self.ensure_storage_ready()?;
        settings.validate()?;
        self.settings.require_settings_change(&settings)?;
        ensure!(
            settings.global_override_enabled == self.settings.global_override_enabled,
            "请使用全局覆写编辑器"
        );
        ensure!(
            self.runtime(&settings)? == self.runtime(&self.settings)?,
            "此设置修改需要重载网络，请使用完整保存入口"
        );
        self.store.save_settings(&settings)?;
        self.settings = settings;
        Ok(())
    }

    pub fn profile(&self) -> &Profile {
        self.profiles
            .iter()
            .find(|p| Some(&p.id) == self.settings.active_profile.as_ref())
            .expect("validated profile")
    }
    pub fn profile_builtin(&self, id: &str) -> bool {
        self.profiles
            .iter()
            .any(|profile| profile.id == id && profile.is_default())
    }
    pub fn raw(&self) -> Result<String> {
        core::config::read_profile(&self.store.profile_path(&self.profile().id)?)
    }
    pub fn document(&self) -> &Document {
        &self.rule_document
    }
    pub fn runtime(&self, settings: &Settings) -> Result<String> {
        let id = settings.active_profile.as_deref().context("尚未选择订阅")?;
        let raw = core::config::read_profile(&self.store.profile_path(id)?)?;
        let runtime = mobile_runtime(&self.store, &raw, settings, id, self.profile_builtin(id))?;
        let runtime = self.application_runtime(&raw, &runtime, settings, id)?;
        Ok(with_core(self.downloaded_core(settings), runtime))
    }
    fn downloaded_core(&self, settings: &Settings) -> Option<std::path::PathBuf> {
        let preview = core::config::oxidepath_preview_enabled(settings, Some(&self.store.root));
        downloaded_core(&self.store, settings, preview)
    }

    pub fn cold_android_runtime(
        root: &std::path::Path,
        application_rules_supported: bool,
    ) -> Result<(String, Settings)> {
        let store = Store { root: root.into() };
        let settings = read_saved_settings(root)?;
        let profile = settings
            .active_profile
            .as_deref()
            .context("Missing active profile")?;
        let builtin = store
            .profiles()?
            .iter()
            .find(|item| item.id == profile)
            .context("当前订阅已丢失")?
            .is_default();
        let source = core::config::read_profile(&store.profile_path(profile)?)?;
        let runtime = mobile_runtime(&store, &source, &settings, profile, builtin)?;
        let expected = core::application_rules::runtime(
            &source,
            &runtime,
            &settings,
            profile,
            application_rules_supported,
        )?;
        let preview = core::config::oxidepath_preview_enabled(&settings, Some(root));
        let expected = with_core(downloaded_core(&store, &settings, preview), expected);
        let path = store.runtime().join("config.yaml");
        let saved = read_saved_configuration(&path, 20 * 1024 * 1024)?;
        // Another core may be chosen by now, for example after files were removed.
        let same = |saved: &[u8], expected: &str| {
            std::str::from_utf8(saved)
                .is_ok_and(|saved| without_core(saved) == without_core(expected))
        };
        if saved != expected.as_bytes() {
            let legacy = if builtin {
                let runtime =
                    mobile_runtime_with_override(&source, &settings, profile, false, None)?;
                Some(core::application_rules::runtime(
                    &source,
                    &runtime,
                    &settings,
                    profile,
                    application_rules_supported,
                )?)
            } else {
                None
            };
            ensure!(
                same(&saved, &expected)
                    || legacy.as_deref().is_some_and(|legacy| same(&saved, legacy)),
                "The saved runtime configuration does not match the active profile and settings"
            );
            atomic_write(&path, expected.as_bytes())?;
        }
        Ok((expected, settings))
    }
    pub fn initialize(&mut self) -> Result<()> {
        self.initialize_with_protection_sync(true)
    }
    fn initialize_with_protection_sync(&mut self, sync: bool) -> Result<()> {
        self.ensure_storage_ready()?;
        let native_running = self.native.request(json!({"op":"state"}))?["running"] == true;
        let controller = if native_running {
            None
        } else {
            Some(core::config::reserve_controller(
                self.settings.controller_port,
                self.settings.mixed_port,
            )?)
        };
        if let Some(listener) = &controller {
            let port = listener.local_addr()?.port();
            if port != self.settings.controller_port {
                let mut settings = self.settings.clone();
                settings.controller_port = port;
                self.store.save_settings(&settings)?;
                self.api = self.api.reconfigured(&settings)?;
                self.settings = settings;
            }
        }
        let direct = if native_running || self.settings.claude_protection.is_some() {
            None
        } else {
            Some(core::config::reserve_controller(
                self.settings.direct_download_port,
                self.settings.mixed_port,
            )?)
        };
        if let Some(listener) = &direct {
            let mut settings = self.settings.clone();
            settings.direct_download_port = listener.local_addr()?.port();
            self.store.save_settings(&settings)?;
            self.settings = settings;
        }
        let raw = self.runtime(&self.settings)?;
        drop(controller);
        drop(direct);
        self.native.request(json!({
            "op":"initialize",
            "config":raw,
            "ipv6":effective_ipv6(&self.settings),
            "connect_from_tile":sync,
        }))?;
        atomic_write(&self.store.runtime().join("config.yaml"), raw.as_bytes())?;
        self.running = true;
        self.route = core::active_route::root(&raw)?;
        if sync && self.settings.claude_protection.is_some() {
            self.native.request(json!({"op":"protection-sync"}))?;
        }
        Ok(())
    }
    pub fn attach_or_initialize(&mut self) -> Result<()> {
        self.attach_or_initialize_with_protection_sync(true)
    }
    pub fn attach_or_initialize_for_protection_recovery(&mut self) -> Result<()> {
        self.attach_or_initialize_with_protection_sync(false)
    }
    fn attach_or_initialize_with_protection_sync(&mut self, sync: bool) -> Result<()> {
        if self.native.request(json!({"op":"state"}))?["running"] != true {
            return self.initialize_with_protection_sync(sync);
        }
        // A recreated Activity must not reload a core owned by the VPN service.
        self.route = core::active_route::root(&self.runtime(&self.settings)?)?;
        self.running = true;
        if sync && self.settings.claude_protection.is_some() {
            self.native.request(json!({"op":"protection-sync"}))?;
        }
        Ok(())
    }
    pub fn install_geo(&mut self, staged: &std::path::Path) -> Result<core::geodata::GeoManifest> {
        self.settings.require_mutable()?;
        let raw = self.runtime(&self.settings)?;
        let runtime = self.store.runtime();
        core::geodata::begin_install(staged, &runtime)?;
        let result = (|| {
            if self.running {
                self.native.request(
                    json!({"op":"reload","config":raw,"ipv6":effective_ipv6(&self.settings)}),
                )?;
            }
            let manifest = core::geodata::record_install(&runtime)?;
            core::geodata::commit(&runtime)?;
            Ok::<_, anyhow::Error>(manifest)
        })();
        let manifest = match result {
            Ok(manifest) => manifest,
            Err(error) => {
                core::geodata::recover(&runtime).context(core::geodata::Restore::FilesFailed)?;
                if self.running {
                    self.native
                        .request(json!({"op":"reload","config":raw,"ipv6":effective_ipv6(&self.settings)}))
                        .context(core::geodata::Restore::ReloadFailed)?;
                }
                return Err(error.context(core::geodata::Restore::Restored));
            }
        };
        Ok(manifest)
    }
    pub fn commit_settings(&mut self, settings: Settings) -> Result<()> {
        self.ensure_storage_ready()?;
        self.settings.require_settings_change(&settings)?;
        ensure!(
            settings.claude_protection == self.settings.claude_protection,
            "请使用 Claude 保护开关"
        );
        ensure!(
            settings.global_override_enabled == self.settings.global_override_enabled,
            "请使用全局覆写编辑器"
        );
        if self.settings.presentation_change_only(&settings) {
            settings.validate()?;
            self.store.save_settings(&settings)?;
            self.settings = settings;
            return Ok(());
        }
        self.settings.check_lan_port(&settings)?;
        self.apply_settings(settings, None)
    }

    pub fn global_override_document(&self) -> Result<core::config::overrides::Document> {
        core::config::overrides::Document::read(&self.store, self.settings.global_override_enabled)
    }

    pub fn save_global_override(&mut self, change: core::config::overrides::Change) -> Result<()> {
        self.ensure_storage_ready()?;
        self.settings.require_mutable()?;
        let saved = read_saved_settings(&self.store.root)?;
        saved.require_mutable()?;
        ensure!(saved == self.settings, "设置已变更，请重新打开全局覆写");
        let settings = Settings {
            global_override_enabled: change.enabled,
            ..self.settings.clone()
        };
        self.apply_settings(settings, Some(change))
    }

    pub fn commit_protection(
        &mut self,
        protection: Option<Arc<core::claude_check::protection::Protection>>,
        run_mode: String,
    ) -> Result<()> {
        self.apply_settings(
            Settings {
                claude_protection: protection,
                run_mode,
                ..self.settings.clone()
            },
            None,
        )
    }

    pub fn restore_protection(
        &mut self,
        protection: Option<Arc<core::claude_check::protection::Protection>>,
        run_mode: String,
    ) -> Result<()> {
        core::profile_transaction::recover(&self.store.root)?;
        let saved = read_saved_settings(&self.store.root)?;
        ensure!(
            saved.active_profile == self.settings.active_profile,
            "The active profile changed before protection recovery"
        );
        let settings = Settings {
            claude_protection: protection,
            run_mode,
            ..saved.clone()
        };
        settings.validate()?;
        let settings_changed = settings != saved;
        let pause_guard = self.settings.claude_protection != settings.claude_protection
            && self.settings.claude_protection.is_some();
        let api = self.api.reconfigured(&settings)?;
        let raw = self.runtime(&settings).context("runtime config")?;
        let route = core::active_route::root(&raw)?;
        let path = self.store.runtime().join("config.yaml");
        let runtime_changed = if self.running && !settings_changed {
            match std::fs::read(&path) {
                Ok(saved) => saved != raw.as_bytes(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
                Err(error) => {
                    return Err(error).context("Could not read the saved runtime configuration");
                }
            }
        } else {
            false
        };
        if settings_changed || runtime_changed {
            let mut tx = core::profile_transaction::Transaction::new(&self.store.root)?;
            if settings_changed {
                tx.stage(
                    &self.store.root.join("settings.json"),
                    &serde_json::to_vec_pretty(&settings)?,
                )?;
            }
            tx.stage(&path, raw.as_bytes())?;
            tx.prepare()?;
            if let Err(error) = tx.commit() {
                if let Err(restore) = tx.rollback() {
                    anyhow::bail!("settings commit: {error:#} · settings rollback: {restore:#}");
                }
                return Err(error).context("settings commit");
            }
        }
        self.settings = settings;
        self.api = api;
        if pause_guard {
            self.native
                .request(json!({"op":"protection-pause"}))
                .context("protection-pause")?;
        }
        if self.running {
            self.native
                .request(json!({
                    "op": "reload",
                    "config": raw,
                    "ipv6": effective_ipv6(&self.settings),
                    "allow_route_change": true
                }))
                .context("reload")?;
        }
        self.route = route;
        if self.running {
            self.native
                .request(json!({"op":"protection-sync"}))
                .context("protection-sync")?;
        }
        Ok(())
    }

    pub fn finish_protection_recovery(
        &self,
        request: &str,
        connected: bool,
        deadline_elapsed_ms: u64,
    ) -> Result<ProtectionRecoveryCommit> {
        let saved = read_saved_settings(&self.store.root)?;
        ensure!(
            saved.claude_protection == self.settings.claude_protection
                && saved.run_mode == self.settings.run_mode
                && saved.active_profile == self.settings.active_profile,
            "The saved configuration changed before the protection transition could be confirmed"
        );
        let raw = self.runtime(&self.settings)?;
        ensure!(
            std::fs::read(self.store.runtime().join("config.yaml"))? == raw.as_bytes(),
            "The saved runtime configuration does not match the protection settings"
        );
        let result = self
            .native
            .request(json!({
                "op": "finish-protection-recovery",
                "config": raw,
                "ipv6": effective_ipv6(&self.settings),
                "request": request,
                "deadline_elapsed_ms": deadline_elapsed_ms,
                "connected": connected,
                "desired": self.platform["vpn_desired"],
                "generation": self.platform["vpn_generation"],
                "protected": connected && self.settings.claude_protection.is_some(),
            }))
            .and_then(Self::check_protection_completion);
        match result {
            Ok(()) => Ok(ProtectionRecoveryCommit::Committed),
            Err(error) => match self.protection_recovery_completed(request) {
                Ok(true) => Ok(ProtectionRecoveryCommit::Committed),
                Ok(false) => Err(error),
                Err(_) => Ok(ProtectionRecoveryCommit::Unconfirmed(error)),
            },
        }
    }

    pub fn protection_recovery_completed(&self, request: &str) -> Result<bool> {
        self.native
            .request(json!({"op":"protection-recovery-receipt", "request":request}))?["committed"]
            .as_bool()
            .context("Missing protection recovery receipt")
    }

    fn check_protection_completion(response: Value) -> Result<()> {
        ensure!(
            response["vpn_matches"] == true,
            "The VPN changed before the protection transition could be confirmed"
        );
        ensure!(
            response["matches"] == true,
            "The running core configuration does not match the saved settings"
        );
        ensure!(
            response["guard_matches"] == true,
            "The live protection guard changed before the transition could be confirmed"
        );
        ensure!(
            response["record_cleared"] == true,
            "Could not remove the verified protection recovery record"
        );
        Ok(())
    }

    fn apply_settings(
        &mut self,
        mut settings: Settings,
        change: Option<core::config::overrides::Change>,
    ) -> Result<()> {
        settings.normalize();
        settings.direct_download_port = self.settings.direct_download_port;
        if settings.mixed_port == settings.controller_port {
            settings.controller_port = core::config::reserve_controller(0, settings.mixed_port)?
                .local_addr()?
                .port();
        }
        settings.validate()?;
        let mut tx = core::profile_transaction::Transaction::new(&self.store.root)?;
        let global_override = change.is_some();
        let raw = if let Some(change) = change {
            let config = change.checked(&self.store, self.settings.global_override_enabled)?;
            tx.stage(&self.store.root.join("merge.yaml"), change.text.as_bytes())?;
            let id = settings.active_profile.as_deref().context("尚未选择订阅")?;
            let builtin = self.profile_builtin(id);
            if change.enabled && !config.route_exclusions().is_empty() {
                self.check_vpn_routes(config.route_exclusions(), !builtin)?;
            } else if !builtin && self.settings.global_override_enabled {
                self.check_vpn_routes(&[], true)?;
            }
            let preview = change.enabled
                && core::config::preview::declared(
                    &change.text,
                    core::config::OXIDEPATH_PREVIEW_FEATURE,
                );
            let core = downloaded_core(&self.store, &settings, preview);
            if (builtin || (!change.enabled && !self.settings.global_override_enabled))
                && core == self.downloaded_core(&self.settings)
            {
                tx.stage(
                    &self.store.root.join("settings.json"),
                    &serde_json::to_vec_pretty(&settings)?,
                )?;
                tx.prepare()?;
                if let Err(error) = tx.commit() {
                    return Err(Recovery::after_attempt(tx.rollback().is_ok(), true)
                        .with_failure(ApplyStage::Commit, &error));
                }
                self.settings = settings;
                return Ok(());
            }
            let source = core::config::read_profile(&self.store.profile_path(id)?)?;
            let candidate = mobile_runtime_with_override(
                &source,
                &settings,
                id,
                builtin,
                (change.enabled && !builtin).then_some(&config),
            )?;
            let candidate = self.application_runtime(&source, &candidate, &settings, id)?;
            with_core(core, candidate)
        } else {
            self.runtime(&settings)?
        };
        let api = self.api.reconfigured(&settings)?;
        let route = core::active_route::root(&raw)?;
        let path = self.store.runtime().join("config.yaml");
        let old_raw = self
            .running
            .then(|| core::config::read_runtime_config(&path))
            .transpose()?;
        tx.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )?;
        tx.stage(&path, raw.as_bytes())?;
        tx.prepare()?;
        let protection_changed = self.settings.claude_protection != settings.claude_protection;
        if protection_changed
            && self.settings.claude_protection.is_some()
            && let Err(error) = self.native.request(json!({"op":"protection-pause"}))
        {
            tx.rollback()?;
            return Err(error);
        }
        if let Some(old_raw) = &old_raw
            && let Err(error) = self.native.request(json!({
                "op": "reload",
                "config": raw,
                "ipv6": effective_ipv6(&settings),
                "allow_route_change": protection_changed
            }))
        {
            let disk = tx.rollback();
            let runtime = self.native.request(json!({
                "op": "reload",
                "config": old_raw,
                "ipv6": effective_ipv6(&self.settings),
                "allow_route_change": protection_changed
            }));
            if global_override {
                return Err(Recovery::after_attempt(disk.is_ok(), runtime.is_ok())
                    .with_failure(ApplyStage::Reload, &error));
            }
            disk.context("配置写入失败，磁盘恢复也失败")?;
            runtime.context("内核拒绝配置后恢复失败")?;
            if protection_changed {
                self.native.request(json!({"op":"protection-sync"}))?;
            }
            return Err(error);
        }
        if let Err(error) = tx.commit() {
            let disk = tx.rollback();
            let runtime = old_raw
                .as_ref()
                .map(|old_raw| {
                    self.native.request(json!({
                        "op": "reload",
                        "config": old_raw,
                        "ipv6": effective_ipv6(&self.settings),
                        "allow_route_change": protection_changed
                    }))
                })
                .transpose();
            if global_override {
                return Err(Recovery::after_attempt(disk.is_ok(), runtime.is_ok())
                    .with_failure(ApplyStage::Commit, &error));
            }
            disk.context("配置写入失败，磁盘恢复也失败")?;
            runtime.context("配置保存失败，内核恢复也失败")?;
            if protection_changed {
                self.native.request(json!({"op":"protection-sync"}))?;
            }
            return Err(error);
        }
        self.api = api;
        self.route = route;
        self.settings = settings;
        if protection_changed {
            self.native.request(json!({"op":"protection-sync"}))?;
        }
        Ok(())
    }
    pub fn set_fake_ip(&mut self, enabled: bool) -> Result<()> {
        ensure!(
            self.settings.claude_protection.is_none(),
            "请先关闭 Claude 保护，再修改 Fake-IP"
        );
        ensure!(!enabled || self.settings.dns_override, "请先开启 DNS 覆盖");
        let mut next = self.settings.clone();
        next.fake_ip = enabled;
        self.commit_settings(next)
    }
    pub fn edit_fake_ip_exclusions(&mut self, input: &str, action: &str) -> Result<()> {
        ensure!(
            self.settings.claude_protection.is_none(),
            "请先关闭 Claude 保护，再编辑排除项"
        );
        let mut next = self.settings.clone();
        match action {
            "add" => {
                next.add_fake_ip_exclusions(&core::config::parse_fake_ip_exclusions(input)?)?
            }
            "remove" => next.remove_fake_ip_exclusion(input)?,
            "restore" => next.restore_fake_ip_defaults()?,
            _ => anyhow::bail!("排除项操作无效"),
        }
        self.commit_settings(next)
    }
    pub fn observe_native(&mut self) -> Result<()> {
        let state = self.native.request(json!({"op":"state"}))?;
        self.running = state["running"].as_bool().unwrap_or(false);
        self.vpn = state["vpn"].as_bool().unwrap_or(false);
        self.platform = state;
        if !self.running {
            self.clear_snapshot();
        }
        Ok(())
    }
    /// Keep enforcement failures visible even when the native worker has stopped.
    /// An ordinary disabled snapshot leaves the host's previous ledger intact.
    pub fn protection_snapshot(&self) -> Result<Option<core::claude_check::guard::Snapshot>> {
        let native = &self.platform["protection"];
        let enabled = native["enabled"].as_bool().unwrap_or(false);
        let failed = native["snapshot"]["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty());
        if enabled || failed {
            Ok(Some(serde_json::from_value(native["snapshot"].clone())?))
        } else {
            Ok(None)
        }
    }
    pub fn clear_snapshot(&mut self) {
        self.proxies = Proxies::default();
        self.connections = Connections::default();
        self.count = 0;
        self.rates = (0, 0);
        self.sampled = None;
        self.connection_sampled = None;
    }
    /// The home page represents the default outbound route. Do not infer its
    /// group from alphabetical order or from a leaf shared by several groups.
    pub fn active_group(&self) -> Option<&str> {
        core::active_route::group(&self.settings.run_mode, &self.route, &self.proxies)
    }
    /// The group rule mode starts from, ranked last when another mode ignores it.
    pub fn rule_group(&self) -> Option<&str> {
        core::active_route::group("rule", &self.route, &self.proxies)
    }
    pub fn apply_snapshot(&mut self, snapshot: Snapshot) {
        if let Some(proxies) = snapshot.proxies {
            self.proxies = proxies;
            let root = core::active_route::start(&self.settings.run_mode, &self.route);
            if let Some(node) = self
                .settings
                .claude_protection
                .as_ref()
                .map(|p| p.node.clone())
                .or_else(|| core::active_route::from_snapshot(root, &self.proxies))
            {
                self.node = node;
            }
        } else {
            self.proxies = Proxies::default();
        }
        if let Some(previous) = self.sampled {
            let elapsed = snapshot.at.duration_since(previous).as_secs_f64();
            if elapsed > 0.0 {
                self.rates = (
                    (snapshot
                        .stats
                        .upload_total
                        .saturating_sub(self.connections.upload_total) as f64
                        / elapsed) as u64,
                    (snapshot
                        .stats
                        .download_total
                        .saturating_sub(self.connections.download_total)
                        as f64
                        / elapsed) as u64,
                );
            }
        }
        if let Some(mut next) = snapshot.connections {
            if let Some(previous) = self.connection_sampled {
                core::connection::sample_rates(
                    &mut next.connections,
                    &self.connections.connections,
                    snapshot.at.duration_since(previous),
                );
            }
            self.connections = next;
            self.connection_sampled = Some(snapshot.at);
        } else {
            // A bounded first screen stays available during navigation. Do not
            // retain a full busy connection table on unrelated mobile pages.
            self.connections.connections.truncate(50);
            self.connections.connections.shrink_to_fit();
        }
        self.count = snapshot.stats.count;
        self.connections.upload_total = snapshot.stats.upload_total;
        self.connections.download_total = snapshot.stats.download_total;
        self.sampled = Some(snapshot.at);
    }
    pub async fn save_profile(
        &mut self,
        id: Option<&str>,
        name: &str,
        source: &str,
        content: Option<&str>,
    ) -> Result<()> {
        self.settings.require_mutable()?;
        if let (Some(id), None) = (id, content) {
            return self.edit_profile(id, name, source);
        }
        ensure!(!name.trim().is_empty(), "订阅名称不能为空");
        ensure!(
            !self
                .profiles
                .iter()
                .any(|p| p.name == name.trim() && Some(p.id.as_str()) != id),
            "订阅名称已存在"
        );
        let (raw, usage) = if let Some(raw) = content {
            (raw.to_owned(), None)
        } else {
            ensure!(!source.is_empty(), "本地配置需要导入文件");
            self.download_subscription(source)
                .await
                .context("订阅下载失败")?
        };
        self.save_profile_content(id, name, source, raw, usage)
    }

    async fn download_subscription(&self, source: &str) -> Result<(String, Option<String>)> {
        let url = core::probe::validate_url(source)?;
        core::subscription::download_routes(
            &url,
            &core::network::download_routes(
                self.running.then_some(self.settings.download_ports()),
                None,
            ),
        )
        .await
    }

    /// Editing subscription metadata never downloads or replaces the cached YAML.
    /// A changed source is loaded only by the explicit update action.
    pub fn edit_profile(&mut self, id: &str, name: &str, source: &str) -> Result<()> {
        self.ensure_storage_ready()?;
        self.require_unprotected_profile(id)?;
        let name = name.trim();
        let source = source.trim();
        ensure!(!name.is_empty(), "订阅名称不能为空");
        ensure!(
            !self
                .profiles
                .iter()
                .any(|profile| profile.name == name && profile.id != id),
            "订阅名称已存在"
        );
        let mut profiles = self.profiles.clone();
        let profile = profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .context("订阅不存在")?;
        ensure!(!profile.is_default(), "默认直连配置不能编辑");
        if source.is_empty() && !profile.source.is_empty() {
            anyhow::bail!("配置名称与来源不能为空");
        }
        if source.split_once(':').is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        }) {
            core::probe::validate_url(source).context("订阅 URL 无效")?;
        } else if source.contains("://") {
            anyhow::bail!("订阅链接仅支持 HTTP 或 HTTPS");
        }
        profile.name = name.to_owned();
        profile.source = source.to_owned();
        self.store.save_profiles(&profiles)?;
        self.profiles = profiles;
        Ok(())
    }

    pub fn update_subscription(
        &mut self,
        pending: &core::subscription::schedule::PendingUpdate,
        raw: String,
        usage: Option<String>,
    ) -> Result<bool> {
        if !pending.is_current(&self.settings, &self.profiles, &self.store)? {
            return Ok(false);
        }
        self.save_profile_content(
            Some(&pending.profile.id),
            &pending.profile.name,
            &pending.profile.source,
            raw,
            usage,
        )?;
        Ok(true)
    }

    fn save_profile_content(
        &mut self,
        id: Option<&str>,
        name: &str,
        source: &str,
        raw: String,
        usage: Option<String>,
    ) -> Result<()> {
        self.ensure_storage_ready()?;
        self.settings.require_mutable()?;
        if let Some(id) = id {
            ensure!(
                self.profiles
                    .iter()
                    .any(|profile| profile.id == id && !profile.is_default()),
                "默认直连配置不能编辑，或订阅已不存在"
            );
        }
        core::config::parse_profile(&raw)?;
        let id = id
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let mut profiles = self.profiles.clone();
        let profile = Profile {
            builtin: false,
            id: id.clone(),
            name: name.trim().into(),
            source: source.into(),
            updated: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs(),
            usage,
        };
        if let Some(old) = profiles.iter_mut().find(|p| p.id == id) {
            *old = profile;
        } else {
            profiles.push(profile);
        }
        let active = self.settings.active_profile.as_deref() == Some(&id);
        let path = self.store.runtime().join("config.yaml");
        let old_raw = (active && self.running)
            .then(|| core::config::read_runtime_config(&path))
            .transpose()?;
        let runtime = mobile_runtime(&self.store, &raw, &self.settings, &id, false)?;
        let new_runtime = active
            .then(|| self.application_runtime(&raw, &runtime, &self.settings, &id))
            .transpose()?
            .map(|runtime| with_core(self.downloaded_core(&self.settings), runtime));
        let new_route = new_runtime
            .as_deref()
            .map(core::active_route::root)
            .transpose()?;
        let document = Document::from_raw(&id, false, &raw)?;
        let mut tx = core::profile_transaction::Transaction::new(&self.store.root)?;
        tx.stage(&self.store.profile_path(&id)?, raw.as_bytes())?;
        tx.stage(
            &self.store.root.join("profiles.json"),
            &serde_json::to_vec_pretty(&profiles)?,
        )?;
        if let Some(raw) = &new_runtime {
            tx.stage(&path, raw.as_bytes())?;
        }
        tx.prepare()?;
        let mut stage = ApplyStage::Reload;
        let result = (|| {
            if self.running
                && let Some(raw) = &new_runtime
            {
                self.native.request(
                    json!({"op":"reload","config":raw,"ipv6":effective_ipv6(&self.settings)}),
                )?;
            }
            stage = ApplyStage::Commit;
            tx.commit()
        })();
        if let Err(error) = result {
            let disk = tx.rollback();
            let runtime = old_raw
                .as_ref()
                .map(|raw| {
                    self.native.request(
                        json!({"op":"reload","config":raw,"ipv6":effective_ipv6(&self.settings)}),
                    )
                })
                .transpose();
            return Err(error
                .context(stage)
                .context(Recovery::after_attempt(disk.is_ok(), runtime.is_ok())));
        }
        self.profiles = profiles;
        if let Some(route) = new_route {
            self.route = route;
            self.node.clear();
            self.clear_snapshot();
        }
        if self.rule_profile == id {
            self.rule_document = document;
        }
        Ok(())
    }
    fn require_unprotected_profile(&self, _id: &str) -> Result<()> {
        self.settings.require_mutable()
    }
    pub async fn update_profile(&mut self, id: &str) -> Result<()> {
        self.require_unprotected_profile(id)?;
        let profile = self
            .profiles
            .iter()
            .find(|p| p.id == id)
            .context("订阅不存在")?
            .clone();
        ensure!(!profile.is_default(), "默认直连配置不能编辑");
        ensure!(!profile.is_local(), "本地配置没有更新地址");
        let (raw, usage) = self
            .download_subscription(&profile.source)
            .await
            .context("订阅更新失败，已保留原配置与运行状态")?;
        core::runtime::diagnostics::stage("apply");
        self.save_profile_content(Some(id), &profile.name, &profile.source, raw, usage)
    }
    pub fn activate(&mut self, id: &str) -> Result<()> {
        ensure!(
            self.settings.claude_protection.is_none(),
            "请先关闭 Claude 保护"
        );
        ensure!(self.profiles.iter().any(|p| p.id == id), "订阅不存在");
        let mut next = self.settings.clone();
        next.active_profile = Some(id.into());
        // Keep an unapplied rules draft attached to its original subscription.
        // Otherwise the rule page follows the newly active subscription.
        let follow = self.draft
            == *ProfileRules::for_profile(
                &self.settings,
                &self.rule_profile,
                self.profile_builtin(&self.rule_profile),
            );
        let document = if follow {
            Some(Document::from_raw(
                id,
                self.profile_builtin(id),
                &core::config::read_profile(&self.store.profile_path(id)?)?,
            )?)
        } else {
            None
        };
        self.commit_settings(next)?;
        self.node.clear();
        self.clear_snapshot();
        if let Some(document) = document {
            self.rule_profile = id.to_owned();
            self.rule_document = document;
            self.draft = ProfileRules::for_profile(&self.settings, id, self.profile_builtin(id))
                .as_ref()
                .clone();
        }
        Ok(())
    }
    pub fn delete(&mut self, id: &str) -> Result<()> {
        self.require_unprotected_profile(id)?;
        let profile = self
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .context("订阅不存在")?;
        ensure!(!profile.is_default(), "默认直连配置不能删除");
        let active = self.settings.active_profile.as_deref() == Some(id);
        let mut settings = self.settings.clone();
        settings.rule_profiles.remove(id);
        settings.application_rules.remove(id);
        if active {
            let default = self
                .profiles
                .iter()
                .find(|profile| profile.is_default())
                .context("默认配置缺失")?;
            settings.active_profile = Some(default.id.clone());
        }
        let old_runtime = active.then(|| self.runtime(&self.settings)).transpose()?;
        let new_runtime = active.then(|| self.runtime(&settings)).transpose()?;
        let new_route = new_runtime
            .as_deref()
            .map(core::active_route::root)
            .transpose()?;
        let replacement = if self.rule_profile == id {
            let next_id = settings.active_profile.as_deref().context("尚未选择订阅")?;
            let document = Document::from_raw(
                next_id,
                self.profile_builtin(next_id),
                &core::config::read_profile(&self.store.profile_path(next_id)?)?,
            )?;
            Some((
                next_id.to_owned(),
                document,
                ProfileRules::for_profile(&settings, next_id, self.profile_builtin(next_id))
                    .as_ref()
                    .clone(),
            ))
        } else {
            None
        };
        let profiles: Vec<_> = self
            .profiles
            .iter()
            .filter(|p| p.id != id)
            .cloned()
            .collect();
        let mut tx = core::profile_transaction::Transaction::new(&self.store.root)?;
        tx.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )?;
        tx.stage_remove(&self.store.profile_path(id)?)?;
        tx.stage(
            &self.store.root.join("profiles.json"),
            &serde_json::to_vec_pretty(&profiles)?,
        )?;
        if let Some(raw) = &new_runtime {
            tx.stage(&self.store.runtime().join("config.yaml"), raw.as_bytes())?;
        }
        tx.prepare()?;
        if self.running
            && let Some(raw) = &new_runtime
            && let Err(error) = self
                .native
                .request(json!({"op":"reload","config":raw,"ipv6":effective_ipv6(&settings)}))
        {
            let disk = tx.rollback();
            let runtime = old_runtime.as_ref().map_or(Ok(()), |raw| {
                self.native
                    .request(
                        json!({"op":"reload","config":raw,"ipv6":effective_ipv6(&self.settings)}),
                    )
                    .map(|_| ())
            });
            disk.context("删除订阅失败，磁盘恢复也失败")?;
            runtime.context("删除订阅失败，原运行配置恢复失败")?;
            return Err(error);
        }
        if let Err(error) = tx.commit() {
            let disk = tx.rollback();
            let runtime = if self.running {
                old_runtime.as_ref().map_or(Ok(()), |raw| {
                    self.native
                        .request(
                            json!({"op":"reload","config":raw,"ipv6":effective_ipv6(&self.settings)}),
                        )
                        .map(|_| ())
                })
            } else {
                Ok(())
            };
            disk.context("删除订阅失败，磁盘恢复也失败")?;
            runtime.context("删除订阅失败，原运行配置恢复失败")?;
            return Err(error);
        }
        self.profiles = profiles;
        self.settings = settings;
        if let Some(route) = new_route {
            self.route = route;
            self.node.clear();
            self.clear_snapshot();
        }
        if let Some((id, document, draft)) = replacement {
            self.rule_profile = id;
            self.rule_document = document;
            self.draft = draft;
        }
        Ok(())
    }
    pub fn select_rules(&mut self, id: &str) -> Result<()> {
        ensure!(self.profiles.iter().any(|p| p.id == id), "订阅不存在");
        let saved = ProfileRules::for_profile(
            &self.settings,
            &self.rule_profile,
            self.profile_builtin(&self.rule_profile),
        );
        ensure!(self.draft == *saved, "请先应用或放弃当前规则修改");
        self.rule_document = Document::from_raw(
            id,
            self.profile_builtin(id),
            &core::config::read_profile(&self.store.profile_path(id)?)?,
        )?;
        self.rule_profile = id.to_owned();
        self.draft = ProfileRules::for_profile(&self.settings, id, self.profile_builtin(id))
            .as_ref()
            .clone();
        Ok(())
    }
    pub fn save_rule(&mut self, selected: &str, raw: &str, position: usize) -> Result<()> {
        let id = selected.strip_prefix("c:").unwrap_or(selected);
        let enabled = self
            .draft
            .custom
            .iter()
            .find(|rule| rule.id == id)
            .is_none_or(|rule| rule.enabled);
        self.save_rule_state(selected, raw, position, enabled)
    }
    pub fn save_rule_state(
        &mut self,
        selected: &str,
        raw: &str,
        position: usize,
        enabled: bool,
    ) -> Result<()> {
        let raw = raw.trim();
        core::rule_manager::parts(raw)?;
        let custom_id = selected.strip_prefix("c:");
        let selected = custom_id.unwrap_or(selected);
        let existing = self.draft.custom.iter().any(|r| r.id == selected);
        ensure!(custom_id.is_none() || existing, "规则已变化，请重新选择");
        let (rows, _) = self.document().rows(&self.draft);
        let max = (rows.len() + usize::from(!existing)).max(1);
        let selected_key = format!("c:{selected}");
        ensure!((1..=max).contains(&position), "插入位置应为 1-{max}");
        if enabled {
            core::rule_manager::ensure_unique_enabled(&rows, raw, Some(&selected_key))?;
        }
        let id = if existing {
            selected.to_owned()
        } else {
            uuid::Uuid::new_v4().to_string()
        };
        let rule = CustomRule {
            id: id.clone(),
            rule: raw.into(),
            enabled,
        };
        let mut draft = self.draft.clone();
        if let Some(old) = draft.custom.iter_mut().find(|r| r.id == id) {
            *old = rule;
        } else {
            draft.custom.push(rule);
        }
        let key = format!("c:{id}");
        let (rows, _) = self.document().rows(&draft);
        let mut order: Vec<_> = rows
            .into_iter()
            .map(|r| r.id)
            .filter(|old| old != &key)
            .collect();
        let index = position.saturating_sub(1).min(order.len());
        order.insert(index, key);
        draft.order = order;
        draft.validate()?;
        self.draft = draft;
        Ok(())
    }
    pub fn move_rule(&mut self, source: &str, target: &str) -> Result<()> {
        let (rows, _) = self.document().rows(&self.draft);
        let position = rows
            .iter()
            .position(|row| row.id == target)
            .context("目标规则已变化，请重新拖动")?;
        self.move_rule_to(source, position + 1)
    }
    pub fn move_rule_to(&mut self, source: &str, position: usize) -> Result<()> {
        let (rows, _) = self.document().rows(&self.draft);
        let mut order: Vec<_> = rows.into_iter().map(|row| row.id).collect();
        ensure!(
            (1..=order.len()).contains(&position),
            "移动位置应为 1-{}",
            order.len()
        );
        let index = order
            .iter()
            .position(|id| id == source)
            .context("规则已变化，请重新选择")?;
        let id = order.remove(index);
        order.insert(position.saturating_sub(1).min(order.len()), id);
        self.draft.order = order;
        Ok(())
    }
    pub fn toggle_rule(&mut self, selected: &str) -> Result<()> {
        let id = selected
            .strip_prefix("c:")
            .context("只有自定义规则可以停用")?;
        let (rows, _) = self.document().rows(&self.draft);
        let row = rows
            .iter()
            .find(|row| row.id == selected)
            .context("规则已变化，请重新选择")?;
        let enabled = !row.enabled;
        if enabled {
            core::rule_manager::ensure_unique_enabled(&rows, &row.raw, Some(selected))?;
        }
        let rule = self
            .draft
            .custom
            .iter_mut()
            .find(|rule| rule.id == id)
            .context("规则已变化，请重新选择")?;
        rule.enabled = enabled;
        Ok(())
    }
    pub fn apply_rules(&mut self) -> Result<()> {
        self.ensure_storage_ready()?;
        self.settings.require_mutable()?;
        let profile = self
            .profiles
            .iter()
            .find(|profile| profile.id == self.rule_profile)
            .context("订阅不存在")?;
        let mut next = self.settings.clone();
        next.rule_profiles
            .insert(profile.id.clone(), Arc::new(self.draft.clone()));
        let active = next.active_profile.as_deref() == Some(profile.id.as_str());
        if !active || !self.running {
            let raw = core::config::read_profile(&self.store.profile_path(&profile.id)?)?;
            let runtime =
                mobile_runtime(&self.store, &raw, &next, &profile.id, profile.is_default())?;
            let runtime = self.application_runtime(&raw, &runtime, &next, &profile.id)?;
            validate_custom_rule_references(&runtime, &self.draft)?;
        }
        if active {
            self.commit_settings(next)
        } else {
            self.store.save_settings(&next)?;
            self.settings = next;
            Ok(())
        }
    }
}

pub fn effective_ipv6(settings: &Settings) -> bool {
    settings.ipv6 || settings.claude_protection.is_some()
}

fn mobile_runtime(
    store: &Store,
    source: &str,
    settings: &Settings,
    profile: &str,
    builtin: bool,
) -> Result<String> {
    let overrides = core::config::overrides::GlobalOverride::applied(
        store,
        settings.global_override_enabled,
        builtin,
    )?;
    mobile_runtime_with_override(source, settings, profile, builtin, overrides.as_ref())
}

fn mobile_runtime_with_override(
    source: &str,
    settings: &Settings,
    profile: &str,
    builtin: bool,
    overrides: Option<&core::config::overrides::GlobalOverride>,
) -> Result<String> {
    let rules = ProfileRules::for_profile(settings, profile, builtin);
    let raw = core::config::runtime_config_with_override(
        source,
        settings,
        Some(&rules),
        builtin,
        overrides,
    )?;
    // Only a local, explicitly enabled override can change VpnService routes.
    let exclusions = overrides
        .filter(|_| !builtin && settings.claude_protection.is_none())
        .map(|config| config.route_exclusions())
        .unwrap_or_default();
    android_config_with_exclusions(
        &raw,
        exclusions,
        settings.tailscale_active().then_some(settings.udp),
    )
}

fn validate_custom_rule_references(runtime: &str, draft: &ProfileRules) -> Result<()> {
    if !draft.custom.iter().any(|rule| rule.enabled) {
        return Ok(());
    }
    let mut config: yaml_serde::Value = yaml_serde::from_str(runtime)?;
    config.apply_merge()?;
    let targets: std::collections::BTreeSet<_> = ["proxies", "proxy-groups"]
        .into_iter()
        .filter_map(|key| config[key].as_sequence())
        .flatten()
        .filter_map(|entry| entry["name"].as_str())
        .chain([
            "DIRECT",
            "REJECT",
            "REJECT-DROP",
            "COMPATIBLE",
            "PASS",
            "PASS-RULE",
            "GLOBAL",
        ])
        .collect();
    for rule in draft.custom.iter().filter(|rule| rule.enabled) {
        let parts = core::rule_manager::parts(&rule.rule)?;
        if parts.kind == "SUB-RULE" {
            ensure!(
                config["sub-rules"].get(parts.policy).is_some(),
                "sub-rule [{}] not found",
                parts.policy
            );
        } else {
            ensure!(
                targets.contains(parts.policy),
                "proxy [{}] not found",
                parts.policy
            );
        }
        if parts.kind == "RULE-SET" {
            ensure!(
                config["rule-providers"].get(parts.payload).is_some(),
                "rule set [{}] not found",
                parts.payload
            );
        }
    }
    Ok(())
}

fn read_saved_configuration(path: &std::path::Path, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read as _;
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && metadata.len() <= limit,
        "Invalid saved configuration"
    );
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "Saved configuration exceeds its size limit"
    );
    Ok(bytes)
}

fn has_saved_profile_files(root: &std::path::Path) -> Result<bool> {
    for entry in std::fs::read_dir(root.join("profiles"))? {
        let entry = entry?;
        if !entry.file_type()?.is_dir()
            && entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "yaml")
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn read_saved_settings(root: &std::path::Path) -> Result<Settings> {
    let bytes = read_saved_configuration(&root.join("settings.json"), 10 * 1024 * 1024)
        .context("Could not read saved settings for protection recovery")?;
    let mut settings: Settings = serde_json::from_slice(&bytes)?;
    settings.normalize();
    settings.validate()?;
    Ok(settings)
}

/// Both mobile hosts reuse the desktop overlay, provider resolution and guard.
pub async fn prepare_protection(
    api: &Api,
    settings: &Settings,
    raw: &str,
) -> Result<core::claude_check::protection::Protection> {
    use crate::core::claude_check::protection::{Previous, Protection};
    let proxies: Proxies = api.get("proxies").await?;
    let root = core::active_route::root(raw)?;
    let mode = if settings.run_mode == "direct" {
        "rule"
    } else {
        &settings.run_mode
    };
    let mut node = core::active_route::start(mode, &root).to_owned();
    let mut visited = std::collections::BTreeSet::new();
    let mut provider = None;
    let mut route_groups = std::collections::BTreeMap::new();
    loop {
        ensure!(
            mode != "global" || node != "DIRECT",
            "当前全局出口为 DIRECT，请先选择代理节点再开启 Claude 保护"
        );
        ensure!(
            !core::active_route::terminal(&node)
                && visited.len() < core::active_route::MAX_DEPTH
                && visited.insert(node.clone()),
            "请先选择具体代理节点"
        );
        match api.proxy_nodes(&node).await {
            Ok(proxy) if !proxy.now.is_empty() => {
                if matches!(proxy.kind.as_str(), "URLTest" | "Fallback" | "LoadBalance") {
                    route_groups.insert(node.clone(), proxy.now.to_string());
                }
                node = proxy.now.to_string();
            }
            Ok(proxy) => {
                ensure!(
                    proxy.all.is_empty()
                        && !matches!(
                            proxy.kind.as_str(),
                            "" | "Direct"
                                | "Reject"
                                | "Pass"
                                | "Compatible"
                                | "Selector"
                                | "URLTest"
                                | "Fallback"
                                | "LoadBalance"
                        ),
                    "请选择具体代理节点"
                );
                break;
            }
            Err(_) => {
                let (source, kind) = api
                    .provider_leaf(&node)
                    .await?
                    .context("当前代理节点不存在")?;
                ensure!(
                    !matches!(
                        kind.as_str(),
                        "Direct"
                            | "Reject"
                            | "Pass"
                            | "Selector"
                            | "URLTest"
                            | "Fallback"
                            | "LoadBalance"
                    ),
                    "请选择具体代理节点"
                );
                provider = Some(source);
                break;
            }
        }
    }
    let mut protection = Protection::new(
        settings.active_profile.clone().context("请先选择订阅")?,
        node,
        Previous {
            mode: settings.run_mode.clone(),
            proxy_mode: core::model::ProxyMode::Off,
            selectors: proxies
                .proxies
                .iter()
                .filter(|(_, p)| p.kind.as_str() == "Selector" && !p.now.is_empty())
                .map(|(name, p)| (name.to_string(), p.now.to_string()))
                .collect(),
        },
    );
    protection.provider = provider;
    protection.capture_automatic_groups(&proxies);
    protection.locked_groups.extend(route_groups);
    protection.validate()?;
    Ok(protection)
}

/// Names the downloaded core on the first line of a configuration. Without it
/// the configuration is for the core inside the app.
pub const DOWNLOADED_CORE: &str = "# cor-core: ";

/// The downloaded core to run, or `None` for the bundled one. Claude protection
/// relies on hooks in the bundled core.
fn downloaded_core(
    store: &Store,
    settings: &Settings,
    preview: bool,
) -> Option<std::path::PathBuf> {
    use core::config::CoreEngine;
    if !preview
        || settings.claude_protection.is_some()
        || settings.core_engine == CoreEngine::Mihomo
    {
        return None;
    }
    let family = settings.core_engine.family();
    let core = family.resolve_selection(&store.root, &family.selection(&store.root), None)?;
    Some(family.binary_path(&store.root, &core.tag))
}

fn with_core(core: Option<std::path::PathBuf>, runtime: String) -> String {
    match core {
        Some(core) => format!("{DOWNLOADED_CORE}{}\n{runtime}", core.display()),
        None => runtime,
    }
}

fn without_core(runtime: &str) -> &str {
    match runtime.strip_prefix(DOWNLOADED_CORE) {
        Some(rest) => rest.split_once('\n').map_or("", |(_, runtime)| runtime),
        None => runtime,
    }
}

/// The configuration a downloaded core receives. `tunnel` is the descriptor of
/// the VPN interface it inherits.
pub fn downloaded_core_config(raw: &str, tunnel: Option<i32>) -> Result<String> {
    let mut value: yaml_serde::Value = yaml_serde::from_str(raw)?;
    let map = value.as_mapping_mut().context("配置无效")?;
    // Only the bundled core understands these.
    for name in ["cor-application-rules", "cor-tailscale"] {
        map.remove(yaml_serde::Value::from(name));
    }
    let tun = match tunnel {
        // Android routes traffic into the interface and keeps this app out of it.
        Some(descriptor) => json!({
            "enable": true, "file-descriptor": descriptor, "stack": "gvisor", "mtu": 1500,
            "auto-route": false, "auto-detect-interface": false,
            "dns-hijack": ["any:53", "tcp://any:53"],
        }),
        None => json!({"enable": false}),
    };
    map.insert("tun".into(), yaml_serde::to_value(tun)?);
    Ok(yaml_serde::to_string(&value)?)
}

/// The local control address and secret of a generated configuration.
pub fn runtime_controller(raw: &str) -> Result<(String, String)> {
    let value: yaml_serde::Value = yaml_serde::from_str(raw)?;
    let text = |name: &str| value[name].as_str().map(str::to_owned);
    Ok((
        text("external-controller").context("控制地址无效")?,
        text("secret").unwrap_or_default(),
    ))
}

/// OS routing belongs to VpnService, never to subscription YAML or Linux ioctls.
pub fn android_safe_config(raw: &str) -> Result<String> {
    android_config_with_exclusions(raw, &[], None)
}

fn android_config_with_exclusions(
    raw: &str,
    exclusions: &[String],
    tailscale_udp: Option<bool>,
) -> Result<String> {
    let mut value: yaml_serde::Value = yaml_serde::from_str(raw)?;
    // Only local settings may ask the bridge to install this outbound.
    if let Some(udp) = tailscale_udp {
        value["cor-tailscale"] = yaml_serde::to_value(serde_json::json!({"udp": udp}))?;
    } else if let Some(map) = value.as_mapping_mut() {
        map.remove(yaml_serde::Value::from("cor-tailscale"));
    }
    let tun = value["tun"].as_mapping_mut().context("TUN 配置无效")?;
    tun.clear();
    tun.insert("enable".into(), false.into());
    if !exclusions.is_empty() {
        tun.insert(
            "route-exclude-address".into(),
            yaml_serde::to_value(exclusions)?,
        );
    }
    // VpnService supplies our TUN address as the system DNS. Disabling the
    // controller's DNS service would leave every VPN client without a resolver.
    // Keep subscription upstreams/policies when the user's DNS override is off.
    let dns = value["dns"].as_mapping_mut().context("DNS 配置无效")?;
    dns.insert("enable".into(), true.into());
    dns.insert("listen".into(), "127.0.0.1:0".into());
    if dns
        .get("nameserver")
        .is_none_or(|v| v.is_null() || v.as_sequence().is_some_and(Vec::is_empty))
    {
        dns.insert(
            "nameserver".into(),
            yaml_serde::to_value(core::config::DEFAULT_DNS_NAMESERVERS)?,
        );
    }
    value["profile"]["store-selected"] = true.into();
    value["profile"]["store-fake-ip"] = true.into();
    Ok(yaml_serde::to_string(&value)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn global_override_preserves_runtime_and_document_on_reload_failure() {
        use super::core::config::documents::{Failure, Operation};
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Default)]
        struct Host(AtomicUsize);

        impl NativeHost for Host {
            fn request(&self, request: Value) -> Result<Value> {
                if request["op"] == "check-vpn-routes"
                    && request["config"].as_str().unwrap().contains("192.0.2.0/24")
                {
                    return Ok(json!({"disconnect":true}));
                }
                if request["op"] == "reload"
                    && self
                        .0
                        .try_update(Ordering::AcqRel, Ordering::Acquire, |left| {
                            left.checked_sub(1)
                        })
                        .is_ok()
                {
                    anyhow::bail!("simulated reload failure");
                }
                Ok(json!({"running":true}))
            }
        }

        let root = tempfile::tempdir().unwrap();
        let host = Arc::new(Host::default());
        let mut session = Session::open(root.path().into(), host.clone()).unwrap();
        let original = "# retain this comment\nproxies: []\nrules: ['MATCH,DIRECT']\n";
        session
            .save_profile(None, "Fixture", "", Some(original))
            .await
            .unwrap();
        let id = session.profiles.last().unwrap().id.clone();
        session.activate(&id).unwrap();
        session.attach_or_initialize().unwrap();
        let document = session.global_override_document().unwrap();
        let path = session.store.runtime().join("config.yaml");
        let old = std::fs::read(&path).unwrap();
        let change = || core::config::overrides::Change {
            text: "append-rules: ['DOMAIN,fixture.invalid,REJECT']".into(),
            enabled: true,
            revision: document.revision.clone(),
            expected_enabled: false,
        };

        let route_change = || core::config::overrides::Change {
            text: "tun: {route-exclude-address: ['192.0.2.0/24']}".into(),
            ..change()
        };
        session.check_global_override(route_change()).unwrap();
        let error = session.save_global_override(route_change()).unwrap_err();
        assert!(error.to_string().contains("断开 VPN"));
        assert_eq!(std::fs::read(&path).unwrap(), old);
        assert!(!session.store.root.join("merge.yaml").exists());
        assert!(!core::profile_transaction::pending(root.path()).unwrap());

        host.0.store(1, Ordering::Release);
        let error = session.save_global_override(change()).unwrap_err();
        assert_eq!(error.downcast_ref::<Recovery>(), Some(&Recovery::Restored));
        let incident = Failure::new(Operation::Apply, &error).incident();
        assert_eq!(incident["failed_stage"], "reload");
        assert_eq!(incident["level"], "recoverable");
        assert!(!format!("{error:#}").contains("simulated reload failure"));
        assert_eq!(std::fs::read(&path).unwrap(), old);
        assert!(!session.store.root.join("merge.yaml").exists());
        assert!(!session.settings.global_override_enabled);
        assert!(!core::profile_transaction::pending(root.path()).unwrap());

        host.0.store(2, Ordering::Release);
        let error = session.save_global_override(change()).unwrap_err();
        assert_eq!(
            error.downcast_ref::<Recovery>(),
            Some(&Recovery::RuntimeFailed)
        );
        let incident = Failure::new(Operation::Apply, &error).incident();
        assert_eq!(incident["failed_stage"], "reload");
        assert_eq!(incident["level"], "critical");
        assert_eq!(std::fs::read(&path).unwrap(), old);
        assert!(!session.store.root.join("merge.yaml").exists());
        assert!(!session.settings.global_override_enabled);
        assert!(!core::profile_transaction::pending(root.path()).unwrap());

        session.save_global_override(change()).unwrap();
        assert!(session.settings.global_override_enabled);
        assert_eq!(session.raw().unwrap(), original);
        let (runtime, _) = Session::cold_android_runtime(root.path(), false).unwrap();
        assert!(runtime.contains("DOMAIN,fixture.invalid,REJECT"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), runtime);
        assert!(session.save_global_override(change()).is_err());
    }

    #[tokio::test]
    async fn cold_android_runtime_rejects_valid_but_stale_yaml_and_malformed_settings() {
        struct Host;
        impl NativeHost for Host {
            fn request(&self, _: Value) -> Result<Value> {
                Ok(json!({"ok":true}))
            }
        }
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Host)).unwrap();
        session
            .save_profile(None, "Fixture", "", Some("proxies: [{name: Fixture, type: socks5, server: 127.0.0.1, port: 9}]\nrules: ['MATCH,Fixture']\n"))
            .await.unwrap();
        let profile = session.profiles.last().unwrap().id.clone();
        session.activate(&profile).unwrap();
        let stale = session.runtime(&session.settings).unwrap();
        let protection = core::protection::Protection::new(
            profile,
            "Fixture".into(),
            core::protection::Previous {
                mode: "rule".into(),
                proxy_mode: core::model::ProxyMode::Off,
                selectors: vec![],
            },
        );
        session
            .commit_protection(Some(Arc::new(protection)), "rule".into())
            .unwrap();
        let path = session.store.runtime().join("config.yaml");
        let correct = std::fs::read(&path).unwrap();
        assert!(Session::cold_android_runtime(root.path(), true).is_ok());
        std::fs::write(&path, &stale).unwrap();
        assert!(Session::cold_android_runtime(root.path(), true).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), stale);
        session.running = true;
        session
            .restore_protection(session.settings.claude_protection.clone(), "rule".into())
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), correct);
        let path = root.path().join("settings.json");
        let mut value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        value["claude_protection"] = json!("malformed");
        std::fs::write(&path, value.to_string()).unwrap();
        assert!(Session::cold_android_runtime(root.path(), true).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), value.to_string());
    }

    #[test]
    fn cold_android_runtime_migrates_legacy_builtin_shortcuts_without_accepting_stale_yaml() {
        struct Host;
        impl NativeHost for Host {
            fn request(&self, _: Value) -> Result<Value> {
                Ok(json!({"ok":true}))
            }
        }
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Host)).unwrap();
        let profile = session.profile().id.clone();
        let mut settings = session.settings.clone();
        settings.rule_overrides.enabled = [true; 5];
        session.commit_settings(settings.clone()).unwrap();
        let source = session.raw().unwrap();
        let legacy_runtime =
            mobile_runtime_with_override(&source, &settings, &profile, false, None).unwrap();
        let legacy = session
            .application_runtime(&source, &legacy_runtime, &settings, &profile)
            .unwrap();
        let expected = session.runtime(&settings).unwrap();
        assert_ne!(legacy, expected);
        let path = session.store.runtime().join("config.yaml");
        atomic_write(&path, legacy.as_bytes()).unwrap();

        let (migrated, _) = Session::cold_android_runtime(root.path(), false).unwrap();
        assert_eq!(migrated, expected);
        assert_eq!(std::fs::read(&path).unwrap(), expected.as_bytes());

        atomic_write(
            &path,
            legacy
                .replacen("rules:", "rules:\n  - DOMAIN,stale.example.test,DIRECT", 1)
                .as_bytes(),
        )
        .unwrap();
        assert!(Session::cold_android_runtime(root.path(), false).is_err());
    }

    #[test]
    fn pending_protection_recovery_does_not_replace_missing_settings_with_defaults() {
        struct Host;
        impl NativeHost for Host {
            fn request(&self, _: Value) -> Result<Value> {
                panic!("opening storage must not call the host");
            }
        }
        let root = tempfile::tempdir().unwrap();
        let native = Arc::new(Host);
        let session = Session::open(root.path().into(), native.clone()).unwrap();
        let record = root.path().join(PROTECTION_RECOVERY_FILE);
        std::fs::write(&record, b"original recovery record").unwrap();
        let saved = root.path().join("settings.json");
        let original = std::fs::read(&saved).unwrap();
        std::fs::remove_file(&saved).unwrap();
        assert!(Session::open(root.path().into(), native).is_err());
        assert!(!saved.exists());
        assert!(
            session
                .store
                .profile_path(&session.profile().id)
                .unwrap()
                .is_file()
        );
        assert_eq!(std::fs::read(record).unwrap(), b"original recovery record");
        std::fs::write(saved, original).unwrap();
    }
    #[tokio::test]
    async fn protection_checks_the_actual_global_chain_and_rejects_nested_direct() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for (mode, global, nested, allowed) in [
            ("global", "DIRECT", "Node", false),
            ("global", "Main", "DIRECT", false),
            ("global", "Main", "Node", true),
            ("rule", "DIRECT", "Node", true),
        ] {
            let proxies = json!({
                "GLOBAL":{"type":"Selector","now":global,"all":["DIRECT","Main"]},
                "Main":{"type":"URLTest","now":nested,"all":["DIRECT","Node"]},
                "DIRECT":{"type":"Direct"},
                "Node":{"type":"Trojan"}
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = tokio::spawn(async move {
                loop {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        let mut chunk = [0; 512];
                        let count = stream.read(&mut chunk).await.unwrap();
                        assert!(count > 0 && request.len() + count <= 8192);
                        request.extend_from_slice(&chunk[..count]);
                    }
                    let request = String::from_utf8_lossy(&request);
                    assert!(request.starts_with("GET "));
                    let path = request.split_whitespace().nth(1).unwrap();
                    let body = if path == "/proxies" {
                        json!({"proxies":proxies}).to_string()
                    } else {
                        proxies[path.strip_prefix("/proxies/").unwrap()].to_string()
                    };
                    stream.write_all(format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(), body
                    ).as_bytes()).await.unwrap();
                }
            });
            let settings = Settings {
                active_profile: Some(uuid::Uuid::new_v4().to_string()),
                run_mode: mode.into(),
                controller_port: port,
                ..Default::default()
            };
            let result = prepare_protection(
                &Api::new(&settings).unwrap(),
                &settings,
                "proxies: []\nrules: ['MATCH,Main']\n",
            )
            .await;
            server.abort();
            if allowed {
                let saved = result.unwrap();
                assert_eq!(saved.node, "Node");
                assert_eq!(saved.run_mode(), mode);
                assert_eq!(
                    saved.locked_groups.get("Main").map(String::as_str),
                    Some("Node")
                );
            } else {
                assert!(result.unwrap_err().to_string().contains("DIRECT"));
                assert!(settings.claude_protection.is_none());
            }
        }
    }

    #[test]
    fn normal_native_status_is_not_an_error_and_vpn_errors_do_not_hide_the_core() {
        for value in [
            json!({"running":true,"error":""}),
            json!({"running":true,"vpn_error":"VPN denied"}),
        ] {
            assert_eq!(native_response(value).unwrap()["running"], true);
        }
        assert!(native_response(json!({"error":"Failed to initialize"})).is_err());
    }
    struct Fake;
    impl NativeHost for Fake {
        fn request(&self, _: Value) -> Result<Value> {
            Ok(json!({"ok":true}))
        }
    }

    #[test]
    fn first_launch_seeds_the_default_with_a_missing_or_empty_profile_index() {
        for empty_index in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let index = root.path().join("profiles.json");
            if empty_index {
                std::fs::write(&index, b"[]").unwrap();
            }

            let session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
            let id = session.profile().id.as_str();
            assert!(session.profile().is_default());
            assert_eq!(session.store.profiles().unwrap().len(), 1);
            assert_eq!(
                session
                    .store
                    .load_settings()
                    .unwrap()
                    .active_profile
                    .as_deref(),
                Some(id)
            );
            assert_eq!(
                std::fs::read(session.store.profile_path(id).unwrap()).unwrap(),
                include_bytes!("../../../resources/default.yaml").as_slice()
            );
        }
    }

    #[test]
    fn preference_save_honors_pending_recovery_and_preserves_existing_settings() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let settings_path = root.path().join("settings.json");
        let original = std::fs::read(&settings_path).unwrap();
        let original_session = session.settings.clone();
        let mut transaction =
            core::profile_transaction::Transaction::new(&session.store.root).unwrap();
        transaction.stage(&settings_path, b"{}").unwrap();
        transaction.prepare().unwrap();

        let mut next = session.settings.clone();
        next.delay_interval_minutes = next.delay_interval_minutes.saturating_add(1);
        let error = session.save_preferences(next).unwrap_err();
        assert!(error.to_string().contains("尚未恢复"), "{error:#}");
        assert_eq!(session.settings, original_session);
        assert_eq!(std::fs::read(&settings_path).unwrap(), original);

        drop(transaction);
        assert!(core::profile_transaction::recover(&session.store.root).unwrap());
        let mut next = session.settings.clone();
        next.delay_interval_minutes = next.delay_interval_minutes.saturating_add(1);
        session.save_preferences(next.clone()).unwrap();
        assert_eq!(session.settings, next);
        assert_eq!(session.store.load_settings().unwrap(), next);
    }

    #[test]
    fn preference_save_rejects_settings_that_change_the_runtime() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let settings_path = root.path().join("settings.json");
        let original = std::fs::read(&settings_path).unwrap();
        let mut next = session.settings.clone();
        next.ipv6 = !next.ipv6;
        let error = session.save_preferences(next).unwrap_err();
        assert!(error.to_string().contains("完整保存入口"), "{error:#}");
        assert_eq!(std::fs::read(settings_path).unwrap(), original);
    }

    #[test]
    fn missing_settings_or_empty_index_with_saved_profiles_refuses_to_seed_a_new_active_profile() {
        for empty_index in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
            let id = session.profile().id.clone();
            let profile = session.store.profile_path(&id).unwrap();
            let original = std::fs::read(&profile).unwrap();
            drop(session);

            let settings = root.path().join("settings.json");
            let index = root.path().join("profiles.json");
            if empty_index {
                std::fs::write(&index, b"[]").unwrap();
            } else {
                std::fs::remove_file(&settings).unwrap();
                std::fs::remove_file(&index).unwrap();
            }

            let error = Session::open(root.path().into(), Arc::new(Fake))
                .err()
                .expect("saved profile files without an index must stop startup");
            assert!(error.to_string().contains("订阅文件仍在"), "{error:#}");
            assert_eq!(std::fs::read(&profile).unwrap(), original);
            if empty_index {
                assert!(settings.exists());
                assert_eq!(std::fs::read(&index).unwrap(), b"[]");
            } else {
                assert!(!settings.exists());
                assert!(!index.exists());
            }
        }
    }

    #[test]
    fn pending_recovery_blocks_direct_profile_and_settings_writes() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let id = session.profile().id.clone();
        let settings = session.store.root.join("settings.json");
        let index = session.store.root.join("profiles.json");
        let settings_before = std::fs::read(&settings).unwrap();
        let index_before = std::fs::read(&index).unwrap();

        let mut tx = core::profile_transaction::Transaction::new(&session.store.root).unwrap();
        tx.stage(&settings, b"{}").unwrap();
        tx.prepare().unwrap();
        drop(tx);
        assert!(core::profile_transaction::pending(&session.store.root).unwrap());

        for error in [
            session.edit_profile(&id, "Blocked", "").unwrap_err(),
            session.apply_rules().unwrap_err(),
            session
                .commit_settings(session.settings.clone())
                .unwrap_err(),
        ] {
            assert!(
                error.to_string().contains("上次配置提交尚未恢复"),
                "{error:#}"
            );
        }
        assert_eq!(std::fs::read(settings).unwrap(), settings_before);
        assert_eq!(std::fs::read(index).unwrap(), index_before);
    }

    #[tokio::test]
    async fn delete_restores_the_old_runtime_even_when_disk_rollback_fails() {
        struct Host {
            reloads: std::sync::Mutex<Vec<String>>,
            block: std::sync::Mutex<Option<PathBuf>>,
        }
        impl NativeHost for Host {
            fn request(&self, request: Value) -> Result<Value> {
                if request["op"] == "reload" {
                    let config = request["config"].as_str().unwrap().to_owned();
                    self.reloads.lock().unwrap().push(config);
                    if let Some(path) = self.block.lock().unwrap().take() {
                        std::fs::remove_file(&path)?;
                        std::fs::create_dir(&path)?;
                        anyhow::bail!("simulated reload failure");
                    }
                }
                Ok(json!({"running":false}))
            }
        }

        let root = tempfile::tempdir().unwrap();
        let native = Arc::new(Host {
            reloads: Default::default(),
            block: Default::default(),
        });
        let mut session = Session::open(root.path().into(), native.clone()).unwrap();
        session
            .save_profile(
                None,
                "Active",
                "",
                Some("proxies: []\nrules: ['MATCH,DIRECT']\n"),
            )
            .await
            .unwrap();
        let active = session.profiles.last().unwrap().id.clone();
        session.activate(&active).unwrap();
        session.initialize().unwrap();
        let old_runtime = session.runtime(&session.settings).unwrap();
        *native.block.lock().unwrap() = Some(root.path().join("runtime/config.yaml"));

        let error = session.delete(&active).unwrap_err();
        assert!(error.to_string().contains("磁盘恢复也失败"), "{error:#}");
        let reloads = native.reloads.lock().unwrap();
        assert_eq!(reloads.len(), 2);
        assert_eq!(reloads[1], old_runtime);
        assert_eq!(
            session.settings.active_profile.as_deref(),
            Some(active.as_str())
        );
        assert!(session.profiles.iter().any(|profile| profile.id == active));
    }

    #[test]
    fn invalid_profile_indexes_preserve_the_active_profile_and_live_core() {
        #[derive(Default)]
        struct RunningHost(std::sync::Mutex<Vec<String>>);
        impl NativeHost for RunningHost {
            fn request(&self, value: Value) -> Result<Value> {
                self.0
                    .lock()
                    .unwrap()
                    .push(value["op"].as_str().unwrap().to_owned());
                Ok(json!({"running":true,"vpn":true}))
            }
        }

        let root = tempfile::tempdir().unwrap();
        let host = Arc::new(RunningHost::default());
        let mut original = Session::open(root.path().into(), host.clone()).unwrap();
        let raw = "# user profile\nproxies: []\nrules: ['MATCH,DIRECT']\n";
        original
            .save_profile_content(None, "Imported", "", raw.into(), None)
            .unwrap();
        let id = original.profiles.last().unwrap().id.clone();
        original.activate(&id).unwrap();
        original.initialize().unwrap();
        let profile = original.store.profile_path(&id).unwrap();
        let runtime = original.store.runtime().join("config.yaml");
        let settings = root.path().join("settings.json");
        let index = root.path().join("profiles.json");
        let runtime_bytes = std::fs::read(&runtime).unwrap();
        let settings_bytes = std::fs::read(&settings).unwrap();
        let index_bytes = std::fs::read(&index).unwrap();
        let profile_count = original.profiles.len();
        let mut incomplete = serde_json::to_value(&original.profiles[..1]).unwrap();
        incomplete[0]["name"] = json!("Other");
        incomplete[0]["source"] = json!("");
        incomplete[0]["builtin"] = json!(false);
        let incomplete_index = serde_json::to_vec(&incomplete).unwrap();
        incomplete[0].as_object_mut().unwrap().remove("builtin");
        let incomplete_legacy_index = serde_json::to_vec(&incomplete).unwrap();
        drop(original);

        for (contents, reason) in [
            (None, "订阅索引或设置缺失，但订阅文件仍在"),
            (Some(b"[]".as_slice()), "订阅索引为空，但订阅文件仍在"),
            (Some(incomplete_index.as_slice()), "当前订阅已丢失"),
            (Some(incomplete_legacy_index.as_slice()), "当前订阅已丢失"),
            (Some(b"[{invalid index".as_slice()), "订阅索引格式错误"),
        ] {
            host.0.lock().unwrap().clear();
            match contents {
                Some(bytes) => std::fs::write(&index, bytes).unwrap(),
                None => std::fs::remove_file(&index).unwrap(),
            }

            let error = Session::open(root.path().into(), host.clone())
                .err()
                .expect("a missing active profile must stop session startup");
            assert!(error.to_string().contains(reason), "{error:#}");
            assert_eq!(std::fs::read(&settings).unwrap(), settings_bytes);
            match contents {
                Some(bytes) => assert_eq!(std::fs::read(&index).unwrap(), bytes),
                None => assert_eq!(
                    std::fs::metadata(&index).unwrap_err().kind(),
                    std::io::ErrorKind::NotFound
                ),
            }
            assert_eq!(std::fs::read(&profile).unwrap(), raw.as_bytes());
            assert_eq!(std::fs::read(&runtime).unwrap(), runtime_bytes);
            assert!(host.0.lock().unwrap().is_empty());

            std::fs::write(&index, &index_bytes).unwrap();
            let mut reopened = Session::open(root.path().into(), host.clone()).unwrap();
            reopened.attach_or_initialize().unwrap();
            reopened.observe_native().unwrap();
            assert!(reopened.running && reopened.vpn);
            assert_eq!(reopened.profile().id, id);
            assert_eq!(reopened.profiles.len(), profile_count);
            assert_eq!(
                std::fs::read_dir(profile.parent().unwrap())
                    .unwrap()
                    .count(),
                profile_count
            );
            assert_eq!(std::fs::read(&index).unwrap(), index_bytes);
            assert_eq!(std::fs::read(&settings).unwrap(), settings_bytes);
            assert_eq!(std::fs::read(&profile).unwrap(), raw.as_bytes());
            assert_eq!(std::fs::read(&runtime).unwrap(), runtime_bytes);
            assert_eq!(*host.0.lock().unwrap(), ["state", "state"]);
        }
    }

    #[test]
    fn invalid_settings_are_preserved_and_session_can_open_after_repair() {
        #[derive(Default)]
        struct RunningHost(std::sync::Mutex<Vec<String>>);
        impl NativeHost for RunningHost {
            fn request(&self, value: Value) -> Result<Value> {
                self.0
                    .lock()
                    .unwrap()
                    .push(value["op"].as_str().unwrap().to_owned());
                Ok(json!({"running":true,"vpn":true}))
            }
        }
        let root = tempfile::tempdir().unwrap();
        let native = Arc::new(RunningHost::default());
        let original = Session::open(root.path().into(), native.clone()).unwrap();
        let profile = original.store.profile_path(&original.profile().id).unwrap();
        let profile_bytes = std::fs::read(&profile).unwrap();
        let runtime = original.store.runtime().join("config.yaml");
        std::fs::write(&runtime, "existing live config").unwrap();
        let settings = root.path().join("settings.json");
        let valid = std::fs::read(&settings).unwrap();
        let invalid = b"{invalid settings";
        std::fs::write(&settings, invalid).unwrap();

        assert!(Session::open(root.path().into(), native.clone()).is_err());
        assert_eq!(std::fs::read(&settings).unwrap(), invalid);
        assert_eq!(std::fs::read(&profile).unwrap(), profile_bytes);
        assert!(native.0.lock().unwrap().is_empty());

        std::fs::write(&settings, &valid).unwrap();
        let mut reopened = Session::open(root.path().into(), native.clone()).unwrap();
        reopened.attach_or_initialize().unwrap();
        reopened.observe_native().unwrap();
        assert!(reopened.running && reopened.vpn);
        assert_eq!(reopened.profile().id, original.profile().id);
        assert_eq!(std::fs::read(profile).unwrap(), profile_bytes);
        assert_eq!(
            std::fs::read_to_string(runtime).unwrap(),
            "existing live config"
        );
        assert_eq!(*native.0.lock().unwrap(), ["state", "state"]);
    }

    #[test]
    fn attaching_a_recreated_ui_preserves_the_running_core_and_runtime_file() {
        #[derive(Default)]
        struct RunningHost(std::sync::Mutex<Vec<String>>);
        impl NativeHost for RunningHost {
            fn request(&self, value: Value) -> Result<Value> {
                let op = value["op"].as_str().unwrap().to_owned();
                self.0.lock().unwrap().push(op.clone());
                Ok(if op == "state" {
                    json!({"running":true,"vpn":true})
                } else {
                    json!({"ok":true})
                })
            }
        }
        let root = tempfile::tempdir().unwrap();
        let host = Arc::new(RunningHost::default());
        let mut session = Session::open(root.path().into(), host.clone()).unwrap();
        let runtime = session.store.runtime().join("config.yaml");
        std::fs::create_dir_all(runtime.parent().unwrap()).unwrap();
        std::fs::write(&runtime, "existing live config").unwrap();
        session.attach_or_initialize().unwrap();
        assert!(session.running);
        assert_eq!(
            std::fs::read_to_string(runtime).unwrap(),
            "existing live config"
        );
        assert_eq!(*host.0.lock().unwrap(), ["state"]);
    }

    fn geo_fixture(path: &std::path::Path, contents: &[u8]) {
        use crate::core::geodata::{GEO_FILES, GeoFile, GeoManifest, MANIFEST, hash_file};
        std::fs::create_dir_all(path).unwrap();
        let mut manifest = GeoManifest {
            version: String::from_utf8(contents.to_vec()).unwrap(),
            updated: 1,
            installed_at: None,
            files: Vec::new(),
        };
        for name in GEO_FILES {
            std::fs::write(path.join(name), contents).unwrap();
            let (sha256, size) = hash_file(&path.join(name)).unwrap();
            manifest.files.push(GeoFile {
                name: name.into(),
                source: "test".into(),
                sha256,
                size,
            });
        }
        atomic_write(
            &path.join(MANIFEST),
            &serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn geo_install_rolls_back_a_rejected_reload_and_never_reconnects_the_vpn() {
        use std::sync::{
            Mutex,
            atomic::{AtomicBool, Ordering},
        };
        #[derive(Default)]
        struct Host {
            reject: AtomicBool,
            calls: Mutex<Vec<String>>,
        }
        impl NativeHost for Host {
            fn request(&self, value: Value) -> Result<Value> {
                let op = value["op"].as_str().unwrap().to_owned();
                self.calls.lock().unwrap().push(op.clone());
                if op == "reload" && self.reject.swap(false, Ordering::AcqRel) {
                    anyhow::bail!("simulated Geo reload failure");
                }
                Ok(json!({"ok":true}))
            }
        }
        for (reject, inconsistent) in [(false, false), (true, false), (false, true), (true, true)] {
            let root = tempfile::tempdir().unwrap();
            let native = Arc::new(Host::default());
            let mut session = Session::open(root.path().into(), native.clone()).unwrap();
            session.initialize().unwrap();
            session.vpn = true;
            session
                .save_rule("", "DOMAIN,draft.example,DIRECT", 1)
                .unwrap();
            let draft = session.draft.clone();
            let config = std::fs::read(session.store.runtime().join("config.yaml")).unwrap();
            let settings = std::fs::read(session.store.root.join("settings.json")).unwrap();
            let staged = tempfile::tempdir().unwrap();
            geo_fixture(&session.store.runtime(), b"old");
            geo_fixture(staged.path(), b"new");
            if inconsistent {
                std::fs::write(session.store.runtime().join("GeoIP.dat"), b"changed").unwrap();
            }
            let old_manifest =
                std::fs::read(session.store.runtime().join(core::geodata::MANIFEST)).unwrap();
            native.calls.lock().unwrap().clear();
            native.reject.store(reject, Ordering::Release);
            let result = session.install_geo(staged.path());
            assert_eq!(result.is_err(), reject);
            if let Err(error) = &result {
                let raw = format!("{error:#}");
                assert_eq!(
                    core::error_message::localize(&raw, core::config::Language::English),
                    "Geo update failed; previous data restored: simulated Geo reload failure"
                );
                assert!(raw.starts_with("Geo 更新失败，已恢复旧数据"));
            }
            if reject && inconsistent {
                assert_eq!(
                    std::fs::read(session.store.runtime().join("GeoIP.dat")).unwrap(),
                    b"changed"
                );
                assert_eq!(
                    std::fs::read(session.store.runtime().join(core::geodata::MANIFEST)).unwrap(),
                    old_manifest
                );
            } else {
                let current = core::geodata::verify_geo(&session.store.runtime()).unwrap();
                assert_eq!(current.version, if reject { "old" } else { "new" });
                assert_eq!(current.installed_at.is_some(), !reject);
            }
            let reopened = Session::open(root.path().into(), native.clone()).unwrap();
            let current = core::geodata::read_manifest(&reopened.store.runtime()).unwrap();
            assert_eq!(current.installed_at.is_some(), !reject);
            assert_eq!(current.display_status().contains("暂无记录"), reject);
            let calls = native.calls.lock().unwrap();
            assert_eq!(
                calls.as_slice(),
                if reject {
                    &["reload", "reload"][..]
                } else {
                    &["reload"][..]
                }
            );
            assert!(session.running && session.vpn);
            assert_eq!(session.draft, draft);
            assert_eq!(
                std::fs::read(session.store.runtime().join("config.yaml")).unwrap(),
                config
            );
            assert_eq!(
                std::fs::read(session.store.root.join("settings.json")).unwrap(),
                settings
            );
            assert!(
                !session
                    .store
                    .runtime()
                    .join("geo-transaction.json")
                    .exists()
            );
        }
    }

    #[test]
    fn reopening_a_mobile_session_recovers_an_interrupted_geo_install() {
        let root = tempfile::tempdir().unwrap();
        let session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let staged = tempfile::tempdir().unwrap();
        geo_fixture(&session.store.runtime(), b"old");
        geo_fixture(staged.path(), b"new");
        core::geodata::begin_install(staged.path(), &session.store.runtime()).unwrap();
        drop(session);
        let reopened = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert_eq!(
            core::geodata::verify_geo(&reopened.store.runtime())
                .unwrap()
                .version,
            "old"
        );
    }

    #[test]
    fn legacy_mobile_default_keeps_its_identity_and_a_missing_default_is_recreated() {
        let root = tempfile::tempdir().unwrap();
        let session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let id = session.profile().id.clone();
        let mut profiles = session.profiles.clone();
        profiles[0].source.clear();
        let mut legacy = serde_json::to_value(&profiles).unwrap();
        legacy[0].as_object_mut().unwrap().remove("builtin");
        core::config::atomic_write(
            &session.store.root.join("profiles.json"),
            &serde_json::to_vec(&legacy).unwrap(),
        )
        .unwrap();
        let migrated = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert_eq!(migrated.profiles.len(), 1);
        assert_eq!(migrated.profile().id, id);
        assert!(migrated.profile().is_default());
        assert!(migrated.store.profiles().unwrap()[0].is_default());
        let migrated_index: Value = serde_json::from_slice(
            &std::fs::read(migrated.store.root.join("profiles.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(migrated_index[0]["builtin"], true);

        profiles[0].name = "Local configuration".into();
        migrated.store.save_profiles(&profiles).unwrap();
        let restored = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert_eq!(restored.profile().id, id);
        assert_eq!(restored.profiles.len(), 1);
        assert_eq!(
            restored
                .profiles
                .iter()
                .filter(|profile| profile.is_default())
                .count(),
            1
        );
        profiles[0].builtin = false;
        restored.store.save_profiles(&profiles).unwrap();
        let restored = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert_eq!(restored.profiles.len(), 2);
    }

    #[tokio::test]
    async fn renaming_an_imported_profile_preserves_its_content_after_reopen() {
        for source in ["", "/no-longer-present/imported.yaml"] {
            let root = tempfile::tempdir().unwrap();
            let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
            let raw = "proxies: []\nrules: ['MATCH,DIRECT']\n";
            session
                .save_profile(None, "Imported", source, Some(raw))
                .await
                .unwrap();
            let id = session.profiles.last().unwrap().id.clone();
            assert!(
                session
                    .update_profile(&id)
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("本地配置没有更新地址")
            );
            session
                .save_profile(Some(&id), "Renamed", source, None)
                .await
                .unwrap();
            let reopened = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
            let profile = reopened
                .profiles
                .iter()
                .find(|profile| profile.id == id)
                .unwrap();
            assert_eq!(profile.name, "Renamed");
            assert_eq!(profile.source, source);
            assert!(profile.is_local());
            assert_eq!(
                core::config::read_profile(&reopened.store.profile_path(&id).unwrap()).unwrap(),
                raw
            );
        }
    }

    #[tokio::test]
    async fn editing_subscription_metadata_keeps_the_cache_and_invalidates_old_downloads() {
        struct Offline;
        impl NativeHost for Offline {
            fn request(&self, _: Value) -> Result<Value> {
                panic!("editing subscription metadata must not touch the core");
            }
        }
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Offline)).unwrap();
        let original = "proxies: []\nrules: ['MATCH,DIRECT']\n";
        session
            .save_profile_content(
                None,
                "Remote",
                "https://old.example.test/sub",
                original.into(),
                Some("fixture usage".into()),
            )
            .unwrap();
        let id = session.profiles[1].id.clone();
        session.profiles[1].updated = 42;
        session.store.save_profiles(&session.profiles).unwrap();
        session.activate(&id).unwrap();
        session.running = true;
        session.vpn = true;
        session.node = "retained node".into();
        session
            .save_rule("", "DOMAIN,draft.example.test,REJECT", 1)
            .unwrap();
        let draft = session.draft.clone();
        let document = serde_json::to_value(session.document()).unwrap();
        let profile = session.profile().clone();
        let pending =
            core::subscription::schedule::PendingUpdate::capture(profile.clone(), &session.store)
                .unwrap();
        let index = root.path().join("profiles.json");
        let old_index = std::fs::read(&index).unwrap();
        let settings = root.path().join("settings.json");
        let old_settings = std::fs::read(&settings).unwrap();
        let runtime = session.store.runtime().join("config.yaml");
        let old_runtime = std::fs::read(&runtime).unwrap();
        let source = "http://127.0.0.1:1/new";
        for invalid in [
            "",
            "https://[",
            "ftp://host.test/sub",
            "HTTPS://user@host.test/sub",
        ] {
            assert!(session.edit_profile(&id, "Renamed", invalid).is_err());
            assert_eq!(std::fs::read(&index).unwrap(), old_index);
            assert_eq!(session.profile(), &profile);
        }
        let default = session.profiles[0].id.clone();
        assert!(session.edit_profile(&default, "Renamed", source).is_err());

        let backup = root.path().join("index-backup");
        std::fs::rename(&index, &backup).unwrap();
        std::fs::create_dir(&index).unwrap();
        assert!(session.edit_profile(&id, "Renamed", source).is_err());
        assert_eq!(session.profile(), &profile);
        assert_eq!(std::fs::read(&backup).unwrap(), old_index);
        std::fs::remove_dir(&index).unwrap();
        std::fs::rename(backup, &index).unwrap();

        session
            .save_profile(Some(&id), "  Renamed  ", &format!(" {source} "), None)
            .await
            .unwrap();
        assert!(
            !session
                .update_subscription(&pending, "proxies: {}\n".into(), None)
                .unwrap()
        );
        let expected = Profile {
            name: "Renamed".into(),
            source: source.into(),
            ..profile
        };
        assert_eq!(session.profile(), &expected);
        assert_eq!(session.raw().unwrap(), original);
        assert_eq!(session.draft, draft);
        assert_eq!(session.rule_profile, id);
        assert_eq!(serde_json::to_value(session.document()).unwrap(), document);
        assert_eq!(session.node, "retained node");
        assert!(session.running && session.vpn);
        assert_eq!(std::fs::read(settings).unwrap(), old_settings);
        assert_eq!(std::fs::read(runtime).unwrap(), old_runtime);
        let reopened = Session::open(root.path().into(), Arc::new(Offline)).unwrap();
        assert_eq!(reopened.profile(), &expected);
        assert_eq!(reopened.raw().unwrap(), original);
    }

    #[tokio::test]
    async fn deleting_the_active_profile_uses_default_without_losing_another_profiles_draft() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let default = session.profile().id.clone();
        assert!(session.delete(&default).is_err());
        assert!(
            session
                .save_profile(Some(&default), "Changed", "", Some("rules: [MATCH,DIRECT]"))
                .await
                .is_err()
        );
        for name in ["Active", "Other"] {
            session
                .save_profile(
                    None,
                    name,
                    "",
                    Some("proxies: []\nrules: ['MATCH,DIRECT']\n"),
                )
                .await
                .unwrap();
        }
        let active = session.profiles[1].id.clone();
        let other = session.profiles[2].id.clone();
        session.activate(&active).unwrap();
        session.select_rules(&other).unwrap();
        session
            .save_rule("", "DOMAIN,keep-draft.example,REJECT", 1)
            .unwrap();
        let draft = session.draft.clone();
        session.initialize().unwrap();
        session.vpn = true;
        session.delete(&active).unwrap();
        assert_eq!(
            session.settings.active_profile.as_deref(),
            Some(default.as_str())
        );
        assert_eq!(session.rule_profile, other);
        assert_eq!(session.draft, draft);
        assert!(session.running && session.vpn);
        assert!(!session.store.profile_path(&active).unwrap().exists());
        assert!(!session.profiles.iter().any(|profile| profile.id == active));
        assert_eq!(
            std::fs::read_to_string(session.store.runtime().join("config.yaml")).unwrap(),
            session.runtime(&session.settings).unwrap()
        );
        let reopened = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert_eq!(reopened.profile().id, default);
        assert!(!reopened.profiles.iter().any(|profile| profile.id == active));
        assert!(!core::profile_transaction::recover(&session.store.root).unwrap());
    }

    #[tokio::test]
    async fn a_failed_default_reload_keeps_the_active_subscription_files_and_session() {
        use std::sync::atomic::{AtomicBool, Ordering};
        #[derive(Default)]
        struct RejectOnce(AtomicBool);
        impl NativeHost for RejectOnce {
            fn request(&self, value: Value) -> Result<Value> {
                if value["op"] == "reload" && self.0.swap(false, Ordering::AcqRel) {
                    anyhow::bail!("simulated default reload failure");
                }
                Ok(json!({"ok": true}))
            }
        }
        let root = tempfile::tempdir().unwrap();
        let native = Arc::new(RejectOnce::default());
        let mut session = Session::open(root.path().into(), native.clone()).unwrap();
        session
            .save_profile(
                None,
                "Active",
                "",
                Some("proxies: []\nrules: ['MATCH,REJECT']\n"),
            )
            .await
            .unwrap();
        let id = session.profiles.last().unwrap().id.clone();
        session.activate(&id).unwrap();
        session
            .save_rule("", "DOMAIN,draft.example,DIRECT", 1)
            .unwrap();
        session.initialize().unwrap();
        session.vpn = true;
        let before = json!({"settings": session.settings, "profiles": session.profiles, "draft": session.draft, "document": session.rule_document, "route": session.route});
        let paths = [
            session.store.profile_path(&id).unwrap(),
            session.store.root.join("settings.json"),
            session.store.root.join("profiles.json"),
            session.store.runtime().join("config.yaml"),
        ];
        let files: Vec<_> = paths
            .iter()
            .map(|path| std::fs::read(path).unwrap())
            .collect();
        native.0.store(true, Ordering::Release);
        assert!(session.delete(&id).is_err());
        assert_eq!(
            json!({"settings": session.settings, "profiles": session.profiles, "draft": session.draft, "document": session.rule_document, "route": session.route}),
            before
        );
        assert!(session.running && session.vpn);
        for (path, original) in paths.iter().zip(files) {
            assert_eq!(std::fs::read(path).unwrap(), original);
        }
        assert!(!core::profile_transaction::recover(&session.store.root).unwrap());
    }

    #[tokio::test]
    async fn failed_subscription_updates_keep_files_session_drafts_and_the_running_vpn() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        struct Recorder(std::sync::Mutex<Vec<Value>>);
        impl NativeHost for Recorder {
            fn request(&self, value: Value) -> Result<Value> {
                self.0.lock().unwrap().push(value);
                Ok(json!({"ok":true}))
            }
        }
        for wire in [
            b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\npartial".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n<html/>".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\ndmxlc3M6Ly9maXh0dXJl".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\n\r\n{\"outbounds\":[]}".to_vec(),
            Vec::new(),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut request = [0; 4096];
                    if socket.read(&mut request).await.unwrap() == 0 {
                        continue;
                    }
                    let _ = socket.write_all(&wire).await;
                }
            });
            let root = tempfile::tempdir().unwrap();
            let native = Arc::new(Recorder(Default::default()));
            let mut session = Session::open(root.path().into(), native.clone()).unwrap();
            session
                .save_profile(
                    None,
                    "Remote",
                    &format!("http://{address}/subscription?token=secret"),
                    Some("proxies: []\nrules: ['MATCH,DIRECT']\n"),
                )
                .await
                .unwrap();
            let id = session.profiles.last().unwrap().id.clone();
            session
                .save_profile(
                    None,
                    "Inactive",
                    &format!("http://{address}/subscription?token=secret"),
                    Some("proxies: []\nrules: ['MATCH,REJECT']\n"),
                )
                .await
                .unwrap();
            let inactive = session.profiles.last().unwrap().id.clone();
            session.activate(&id).unwrap();
            session.settings.mixed_port = address.port();
            session.initialize().unwrap();
            session.vpn = true;
            session.node = "saved node".into();
            session
                .save_rule("", "DOMAIN,draft.example,REJECT", 1)
                .unwrap();
            let files = [
                session.store.profile_path(&id).unwrap(),
                session.store.profile_path(&inactive).unwrap(),
                session.store.root.join("profiles.json"),
                session.store.root.join("settings.json"),
                session.store.runtime().join("config.yaml"),
            ];
            let before_files: Vec<_> = files
                .iter()
                .map(|path| std::fs::read(path).unwrap())
                .collect();
            let snapshot = |session: &Session| {
                json!({
                    "settings": session.settings, "profiles": session.profiles,
                    "draft": session.draft, "document": session.rule_document,
                    "route": session.route, "node": session.node,
                    "proxies": session.proxies, "connections": session.connections,
                    "running": session.running, "vpn": session.vpn,
                })
            };
            let before = snapshot(&session);
            let requests = native.0.lock().unwrap().len();
            for update_id in [&id, &inactive] {
                let error = session.update_profile(update_id).await.unwrap_err();
                let message = format!("{error:#}");
                assert!(message.contains("已保留原配置与运行状态"));
                assert!(!message.contains("token=secret"));
                assert_eq!(snapshot(&session), before);
                assert_eq!(native.0.lock().unwrap().len(), requests);
                for (path, bytes) in files.iter().zip(&before_files) {
                    assert_eq!(&std::fs::read(path).unwrap(), bytes);
                }
                assert!(!core::profile_transaction::recover(&session.store.root).unwrap());
            }
            server.abort();
            let _ = server.await;
            let reopened = Session::open(root.path().into(), native).unwrap();
            assert_eq!(
                reopened.raw().unwrap(),
                "proxies: []\nrules: ['MATCH,DIRECT']\n"
            );
            assert_eq!(
                serde_json::to_value(reopened.profiles).unwrap(),
                before["profiles"]
            );
        }
    }

    #[tokio::test]
    async fn cancelling_a_stalled_subscription_download_keeps_the_cached_configuration() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (accepted, ready) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let _ = accepted.send(());
            std::future::pending::<()>().await;
            drop(socket);
        });
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        session
            .save_profile(
                None,
                "Remote",
                &format!("http://{address}/subscription"),
                Some("proxies: []\nrules: ['MATCH,DIRECT']\n"),
            )
            .await
            .unwrap();
        let id = session.profiles.last().unwrap().id.clone();
        session.activate(&id).unwrap();
        let before = serde_json::to_value(&session.profiles).unwrap();
        let runtime = std::fs::read(session.store.runtime().join("config.yaml")).unwrap();
        {
            let update = session.update_profile(&id);
            tokio::pin!(update);
            tokio::select! {
                result = &mut update => panic!("the server has not sent a response: {result:?}"),
                result = ready => result.unwrap(),
            }
        }
        assert_eq!(serde_json::to_value(&session.profiles).unwrap(), before);
        assert_eq!(
            session.raw().unwrap(),
            "proxies: []\nrules: ['MATCH,DIRECT']\n"
        );
        assert_eq!(
            std::fs::read(session.store.runtime().join("config.yaml")).unwrap(),
            runtime
        );
        assert!(!core::profile_transaction::recover(&session.store.root).unwrap());
        server.abort();
        let _ = server.await;
    }

    #[test]
    fn active_group_follows_the_route_and_mode_not_the_first_group_or_shared_leaf() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        session.settings.run_mode = "rule".into();
        session.route = "Main".into();
        session.proxies = serde_json::from_value(json!({"proxies": {
            "AAA unused": {"type":"Selector", "now":"Leaf", "all":["Leaf"]},
            "GLOBAL": {"type":"Selector", "now":"Main", "all":["Main", "Leaf"]},
            "Main": {"type":"Selector", "now":"Auto", "all":["Auto", "Leaf"]},
            "Auto": {"type":"URLTest", "now":"Leaf", "all":["Leaf"]},
            "Leaf": {"type":"Trojan"}
        }}))
        .unwrap();
        assert_eq!(session.active_group(), Some("Main"));
        session.settings.run_mode = "global".into();
        assert_eq!(session.active_group(), Some("GLOBAL"));
        session.settings.run_mode = "direct".into();
        assert_eq!(session.active_group(), None);
        session.settings.run_mode = "rule".into();
        session.route = "Leaf".into();
        assert_eq!(session.active_group(), None);
        session.route = "Missing".into();
        assert_eq!(session.active_group(), None);
        session.route = "Main".into();
        assert_eq!(session.active_group(), Some("Main"));
        session.clear_snapshot();
        assert_eq!(session.active_group(), None);
    }
    #[test]
    fn logo_and_guard_notifications_share_a_validated_native_request() {
        struct Recorder(std::sync::Mutex<Vec<Value>>);
        impl NativeHost for Recorder {
            fn request(&self, value: Value) -> Result<Value> {
                self.0.lock().unwrap().push(value);
                Ok(json!({"ok":true}))
            }
        }
        let host = Recorder(Default::default());
        host.notify("Clash of Rust", "喵!", true).unwrap();
        host.notify("Claude 保护", "异常连接已关闭", false).unwrap();
        assert!(host.notify("invalid\0title", "body", false).is_err());
        let requests = host.0.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().all(|request| request["op"] == "notify"));
        assert_eq!(requests[0]["request_permission"], true);
        assert_eq!(requests[1]["request_permission"], false);
    }
    #[test]
    fn mobile_protection_keeps_stopped_worker_failures_and_preserves_disabled_history() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert!(session.protection_snapshot().unwrap().is_none());
        let mut snapshot = core::claude_check::guard::Snapshot {
            connected: true,
            blocked: 3,
            ..Default::default()
        };
        session.platform = json!({"protection":{"enabled":true,"snapshot":snapshot}});
        assert_eq!(session.protection_snapshot().unwrap().unwrap().blocked, 3);
        snapshot.connected = false;
        snapshot.error = "实时拦截停止：控制接口不可用".into();
        session.platform = json!({"protection":{"enabled":false,"snapshot":snapshot}});
        let observed = session.protection_snapshot().unwrap().unwrap();
        assert!(!observed.connected);
        assert_eq!(observed.error, snapshot.error);
        assert_eq!(observed.blocked, 3);
        session.platform = json!({"protection":{"enabled":false,"snapshot":core::claude_check::guard::Snapshot::default()}});
        assert!(
            session.protection_snapshot().unwrap().is_none(),
            "a normal disable must not replace the host's previous ledger"
        );
        session.platform = json!({"protection":{"enabled":true,"snapshot":{}}});
        assert!(session.protection_snapshot().is_err());
    }

    #[test]
    fn protection_restore_updates_the_route_only_after_successful_reload() {
        use std::sync::atomic::{AtomicBool, Ordering};

        struct Host {
            reject_reload: AtomicBool,
            reject_guard: AtomicBool,
            operations: std::sync::Mutex<Vec<String>>,
        }
        impl NativeHost for Host {
            fn request(&self, request: Value) -> Result<Value> {
                let operation = request["op"].as_str().unwrap();
                self.operations.lock().unwrap().push(operation.into());
                ensure!(
                    operation != "reload" || !self.reject_reload.load(Ordering::Relaxed),
                    "fixture rejected reload"
                );
                ensure!(
                    operation != "protection-sync" || !self.reject_guard.load(Ordering::Relaxed),
                    "fixture rejected guard sync"
                );
                Ok(json!({"ok":true}))
            }
        }

        let root = tempfile::tempdir().unwrap();
        let host = Arc::new(Host {
            reject_reload: AtomicBool::new(true),
            reject_guard: AtomicBool::new(true),
            operations: Default::default(),
        });
        let mut session = Session::open(root.path().into(), host.clone()).unwrap();
        session.running = true;
        session.route = "Last successful route".into();
        let mode = session.settings.run_mode.clone();
        let error = session.restore_protection(None, mode.clone()).unwrap_err();
        assert!(format!("{error:#}").contains("fixture rejected reload"));
        assert_eq!(session.route, "Last successful route");
        host.reject_reload.store(false, Ordering::Relaxed);

        let error = session.restore_protection(None, mode.clone()).unwrap_err();
        assert!(format!("{error:#}").contains("fixture rejected guard sync"));
        assert_ne!(session.route, "Last successful route");
        host.reject_guard.store(false, Ordering::Relaxed);
        session.restore_protection(None, mode).unwrap();
        assert_eq!(
            session.route,
            core::active_route::root(&session.runtime(&session.settings).unwrap()).unwrap()
        );
        assert_eq!(
            *host.operations.lock().unwrap(),
            [
                "reload",
                "reload",
                "protection-sync",
                "reload",
                "protection-sync"
            ]
        );
    }

    #[test]
    fn mobile_startup_validates_saved_protection_route() {
        use crate::core::claude_check::protection::{Previous, Protection};

        let root = tempfile::tempdir().unwrap();
        let native = Arc::new(Fake);
        let session = Session::open(root.path().into(), native.clone()).unwrap();
        let protection = Protection::new(
            session.profile().id.clone(),
            "CI-TUN-origin".into(),
            Previous {
                mode: session.settings.run_mode.clone(),
                proxy_mode: core::model::ProxyMode::Off,
                selectors: Vec::new(),
            },
        );
        let path = root.path().join("settings.json");
        let mut saved = serde_json::to_value(&session.settings).unwrap();
        saved["claude_protection"] = serde_json::to_value(&protection).unwrap();
        let valid = serde_json::to_vec(&saved).unwrap();
        saved["claude_protection"]["route"] = json!("CI-saved-protection");
        let invalid = serde_json::to_vec(&saved).unwrap();
        std::fs::write(&path, &invalid).unwrap();
        let error = Session::open(root.path().into(), native.clone())
            .err()
            .expect("mobile startup accepted the invalid protection route");
        assert_eq!(error.to_string(), "Claude 保护线路无效");
        assert_eq!(std::fs::read(&path).unwrap(), invalid);

        std::fs::write(&path, valid).unwrap();
        let reopened = Session::open(root.path().into(), native).unwrap();
        assert_eq!(
            reopened.settings.claude_protection.as_deref(),
            Some(&protection)
        );
        assert!(!reopened.running && !reopened.vpn);
    }

    #[tokio::test]
    async fn mobile_protection_survives_reopen_and_restores_network_preferences() {
        use crate::core::claude_check::protection::{Previous, Protection};
        let root = tempfile::tempdir().unwrap();
        let native = Arc::new(Fake);
        let mut session = Session::open(root.path().into(), native.clone()).unwrap();
        session.save_profile(None, "测试订阅", "", Some(
            "proxies: [{name: Test, type: socks5, server: 127.0.0.1, port: 1080}]\nrules: ['MATCH,Test']\n"
        )).await.unwrap();
        let profile = session
            .profiles
            .iter()
            .find(|p| p.name == "测试订阅")
            .unwrap()
            .id
            .clone();
        session.activate(&profile).unwrap();
        let mut before = session.settings.clone();
        before.ipv6 = false;
        before.udp = false;
        before.dns_override = false;
        session.commit_settings(before.clone()).unwrap();
        let raw = session.runtime(&before).unwrap();
        let protection = Protection::new(
            profile,
            "Test".into(),
            Previous {
                mode: before.run_mode.clone(),
                proxy_mode: core::model::ProxyMode::Off,
                selectors: Default::default(),
            },
        );
        let mode = before.run_mode.clone();
        session
            .commit_protection(Some(Arc::new(protection)), mode)
            .unwrap();
        assert!(effective_ipv6(&session.settings));
        assert!(!session.settings.ipv6 && !session.settings.udp && !session.settings.dns_override);
        let active: yaml_serde::Value =
            yaml_serde::from_str(&session.runtime(&session.settings).unwrap()).unwrap();
        assert_eq!(active["ipv6"], true);
        assert_eq!(active["tun"]["enable"], false);
        let mut reopened = Session::open(root.path().into(), native).unwrap();
        assert!(reopened.settings.claude_protection.is_some());
        reopened
            .commit_protection(before.claude_protection, before.run_mode)
            .unwrap();
        assert!(!effective_ipv6(&reopened.settings));
        assert_eq!(reopened.runtime(&reopened.settings).unwrap(), raw);
        assert!(!core::profile_transaction::recover(&reopened.store.root).unwrap());
    }

    #[tokio::test]
    async fn protected_initialize_skips_the_direct_download_listener() {
        use crate::core::claude_check::protection::{Previous, Protection};

        #[derive(Default)]
        struct Host(std::sync::Mutex<(bool, Vec<String>)>);
        impl NativeHost for Host {
            fn request(&self, value: Value) -> Result<Value> {
                let mut state = self.0.lock().unwrap();
                let operation = value["op"].as_str().unwrap();
                state.1.push(operation.to_owned());
                if operation == "state" {
                    return Ok(json!({"running":state.0}));
                }
                if operation == "initialize" {
                    state.0 = true;
                }
                Ok(json!({"ok":true}))
            }
        }
        let root = tempfile::tempdir().unwrap();
        let host = Arc::new(Host::default());
        let mut session = Session::open(root.path().into(), host.clone()).unwrap();
        session
            .save_profile(
                None,
                "Protected",
                "",
                Some(
                    "proxies: [{name: Test, type: socks5, server: 127.0.0.1, port: 1080}]\nrules: ['MATCH,Test']\n",
                ),
            )
            .await
            .unwrap();
        let profile = session
            .profiles
            .iter()
            .find(|profile| profile.name == "Protected")
            .unwrap()
            .id
            .clone();
        session.activate(&profile).unwrap();
        let before = session.settings.clone();
        session
            .commit_protection(
                Some(Arc::new(Protection::new(
                    profile,
                    "Test".into(),
                    Previous {
                        mode: before.run_mode.clone(),
                        proxy_mode: core::model::ProxyMode::Off,
                        selectors: Default::default(),
                    },
                ))),
                before.run_mode.clone(),
            )
            .unwrap();
        let direct_port = session.settings.direct_download_port;
        let protection = session.settings.claude_protection.clone();
        host.0.lock().unwrap().1.clear();
        session.attach_or_initialize().unwrap();
        assert!(session.running);
        assert_eq!(session.settings.direct_download_port, direct_port);
        assert_eq!(session.settings.download_ports().direct, 0);
        assert_eq!(session.settings.claude_protection, protection);
        let settings = std::fs::read(root.path().join("settings.json")).unwrap();
        let runtime = std::fs::read(session.store.runtime().join("config.yaml")).unwrap();
        let mut reopened = Session::open(root.path().into(), host.clone()).unwrap();
        for _ in 0..2 {
            reopened.attach_or_initialize().unwrap();
            assert!(reopened.running);
            assert_eq!(reopened.settings.claude_protection, protection);
            assert_eq!(
                std::fs::read(root.path().join("settings.json")).unwrap(),
                settings
            );
            assert_eq!(
                std::fs::read(reopened.store.runtime().join("config.yaml")).unwrap(),
                runtime
            );
        }
        let state = host.0.lock().unwrap();
        assert_eq!(
            state
                .1
                .iter()
                .filter(|operation| *operation == "initialize")
                .count(),
            1
        );
        assert_eq!(
            state
                .1
                .iter()
                .filter(|operation| *operation == "protection-sync")
                .count(),
            3
        );
        assert!(
            !state
                .1
                .iter()
                .any(|operation| matches!(operation.as_str(), "reload" | "disconnect"))
        );
    }

    #[tokio::test]
    async fn scheduled_subscription_commit_preserves_drafts_and_discards_stale_results() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let original = "proxies: []\nrules: ['MATCH,DIRECT']\n";
        session
            .save_profile(
                None,
                "Scheduled",
                "https://example.test/sub",
                Some(original),
            )
            .await
            .unwrap();
        let id = session.profiles.last().unwrap().id.clone();
        session.activate(&id).unwrap();
        session
            .save_rule("", "DOMAIN,draft.test,DIRECT", 1)
            .unwrap();
        let draft = session.draft.clone();
        let pending = core::subscription::schedule::PendingUpdate::capture(
            session.profile().clone(),
            &session.store,
        )
        .unwrap();
        let profiles = session.profiles.clone();
        assert!(
            session
                .update_subscription(&pending, "<html>failure</html>".into(), None)
                .is_err()
        );
        assert_eq!(session.profiles, profiles);
        assert_eq!(session.raw().unwrap(), original);
        assert_eq!(session.draft, draft);
        let replacement = "proxies: []\nrules: ['DOMAIN,new.test,DIRECT', 'MATCH,DIRECT']\n";
        assert!(
            session
                .update_subscription(&pending, replacement.into(), Some("fixture usage".into()))
                .unwrap()
        );
        assert_eq!(session.raw().unwrap(), replacement);
        assert_eq!(session.draft, draft);
        assert!(
            !session
                .update_subscription(&pending, original.into(), None)
                .unwrap()
        );
        assert_eq!(session.raw().unwrap(), replacement);
    }

    #[tokio::test]
    async fn protection_rejects_every_profile_and_settings_mutation() {
        use crate::core::claude_check::protection::{Previous, Protection};
        const ORIGINAL: &str = "proxies: [{name: Test, type: socks5, server: 127.0.0.1, port: 1080}]\nrules: ['MATCH,Test']\n";
        const REPLACEMENT: &str = "proxies: [{name: Test, type: socks5, server: 127.0.0.2, port: 1080}]\nrules: ['MATCH,Test']\n";
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        session
            .save_profile(
                None,
                "Protected",
                "invalid-subscription-url",
                Some(ORIGINAL),
            )
            .await
            .unwrap();
        let id = session.profiles.last().unwrap().id.clone();
        session.activate(&id).unwrap();
        session
            .save_profile(None, "Backup", "", Some(REPLACEMENT))
            .await
            .unwrap();
        let backup = session.profiles.last().unwrap().id.clone();
        session.initialize().unwrap();
        let mode = session.settings.run_mode.clone();
        let protection = Protection::new(
            id.clone(),
            "Test".into(),
            Previous {
                mode: mode.clone(),
                proxy_mode: core::model::ProxyMode::Tun,
                selectors: Default::default(),
            },
        );
        session
            .commit_protection(Some(Arc::new(protection)), mode)
            .unwrap();
        let before_settings = session.settings.clone();
        let before_profiles = serde_json::to_value(&session.profiles).unwrap();
        let files = [
            session.store.profile_path(&id).unwrap(),
            session.store.root.join("profiles.json"),
            session.store.root.join("settings.json"),
            session.store.runtime().join("config.yaml"),
        ];
        let before_files: Vec<_> = files
            .iter()
            .map(|path| std::fs::read(path).unwrap())
            .collect();
        let error = session
            .save_profile(Some(&id), "Changed", "", Some(REPLACEMENT))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("请先关闭 Claude 保护"));
        let error = session.update_profile(&id).await.unwrap_err();
        assert!(error.to_string().contains("请先关闭 Claude 保护"));
        let error = session.edit_profile(&id, "Changed", "").unwrap_err();
        assert!(error.to_string().contains("请先关闭 Claude 保护"));
        assert!(session.set_fake_ip(false).is_err());
        let error = session.apply_rules().unwrap_err();
        assert!(error.to_string().contains("请先关闭 Claude 保护"));
        let mut changed_network = before_settings.clone();
        changed_network.ipv6 = !changed_network.ipv6;
        let error = session.commit_settings(changed_network).unwrap_err();
        assert!(error.to_string().contains("请先关闭 Claude 保护"));
        assert_eq!(
            serde_json::to_value(&session.settings).unwrap(),
            serde_json::to_value(&before_settings).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&session.profiles).unwrap(),
            before_profiles
        );
        for (path, before) in files.iter().zip(&before_files) {
            assert_eq!(&std::fs::read(path).unwrap(), before);
        }
        assert!(!core::profile_transaction::recover(&session.store.root).unwrap());

        session
            .save_profile(Some(&backup), "Backup", "", Some(REPLACEMENT))
            .await
            .unwrap_err();
        assert_eq!(
            std::fs::read(&files[3]).unwrap(),
            before_files[3],
            "All profile edits must leave the protected runtime unchanged"
        );
        let mut appearance = session.settings.clone();
        appearance.theme_mode = Some(core::config::ThemeMode::Light);
        appearance.accent_color = core::config::AccentColor::Blue;
        appearance.language = core::config::LanguagePreference::English;
        appearance.proxy_groups_paginated = true;
        appearance.profiles_paginated = true;
        session.commit_settings(appearance.clone()).unwrap();
        assert_eq!(std::fs::read(&files[3]).unwrap(), before_files[3]);
        assert_eq!(session.store.load_settings().unwrap(), appearance);
        assert_eq!(
            session.settings.claude_protection,
            before_settings.claude_protection
        );
        let mode = session
            .settings
            .claude_protection
            .as_ref()
            .unwrap()
            .previous
            .mode
            .clone();
        session.commit_protection(None, mode).unwrap();
        session
            .save_profile(Some(&id), "Changed", "", Some(REPLACEMENT))
            .await
            .unwrap();
        assert_eq!(session.raw().unwrap(), REPLACEMENT);
    }
    #[test]
    fn fake_ip_can_be_reenabled_after_dns_override_and_survives_reopen() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let mode = |session: &Session| {
            let value: yaml_serde::Value =
                yaml_serde::from_str(&session.runtime(&session.settings).unwrap()).unwrap();
            value["dns"]["enhanced-mode"].as_str().unwrap().to_owned()
        };
        session.initialize().unwrap();
        assert_eq!(mode(&session), "fake-ip");
        let mut next = session.settings.clone();
        next.dns_override = false;
        session.commit_settings(next).unwrap();
        assert!(!session.settings.fake_ip);
        assert!(session.set_fake_ip(true).is_err());
        assert_eq!(mode(&session), "redir-host");
        let mut next = session.settings.clone();
        next.dns_override = true;
        session.commit_settings(next).unwrap();
        assert!(!session.settings.fake_ip);
        session.set_fake_ip(true).unwrap();
        assert_eq!(mode(&session), "fake-ip");

        let mut reopened = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert!(reopened.settings.fake_ip_enabled());
        assert_eq!(mode(&reopened), "fake-ip");
        reopened.set_fake_ip(false).unwrap();
        assert_eq!(mode(&reopened), "redir-host");
        assert!(!reopened.store.load_settings().unwrap().fake_ip);
    }
    #[test]
    fn mobile_fake_ip_sources_and_restoration_survive_reopen() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        session.initialize().unwrap();
        session
            .edit_fake_ip_exclusions("+.user.example", "add")
            .unwrap();
        let default = core::config::DEFAULT_FAKE_IP_EXCLUSIONS[0];
        session.edit_fake_ip_exclusions(default, "remove").unwrap();
        let before = session.store.load_settings().unwrap();
        assert!(
            session
                .edit_fake_ip_exclusions("https://invalid.example/path", "add")
                .is_err()
        );
        assert_eq!(
            serde_json::to_value(session.store.load_settings().unwrap()).unwrap(),
            serde_json::to_value(before).unwrap()
        );
        drop(session);
        let mut reopened = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert_eq!(reopened.settings.fake_ip_exclusions, ["+.user.example"]);
        assert!(
            !reopened
                .settings
                .fake_ip_exclusion_entries()
                .iter()
                .any(|e| e.domain == default)
        );
        reopened.edit_fake_ip_exclusions("", "restore").unwrap();
        assert_eq!(reopened.settings.fake_ip_exclusions, ["+.user.example"]);
        assert!(reopened.settings.fake_ip_disabled_defaults.is_empty());
        assert!(
            reopened
                .settings
                .fake_ip_exclusion_entries()
                .iter()
                .any(|e| e.domain == default && e.dns_override)
        );
        assert!(
            reopened
                .store
                .load_settings()
                .unwrap()
                .fake_ip_disabled_defaults
                .is_empty()
        );
    }
    #[tokio::test]
    async fn builtin_rule_identity_uses_the_index_and_still_allows_custom_rules() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let default = session.profile().id.clone();
        session.profiles[0].name = "Renamed built-in".into();
        session.store.save_profiles(&session.profiles).unwrap();
        let mut settings = session.settings.clone();
        settings.rule_overrides.enabled = [true; 5];
        session.commit_settings(settings).unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert!(session.document().builtin);
        assert_eq!(session.draft.enabled, [false; 5]);
        let custom = "DOMAIN,custom.example.test,REJECT";
        session.save_rule("", custom, 1).unwrap();
        session.apply_rules().unwrap();
        let runtime = session.runtime(&session.settings).unwrap();
        assert!(runtime.contains(custom));
        assert!(!runtime.contains(core::config::SUBSCRIPTION_RULES[0]));
        assert_eq!(
            Session::cold_android_runtime(root.path(), false).unwrap().0,
            runtime
        );
        session
            .save_profile(
                None,
                "默认直连",
                "default.yaml",
                Some("proxies: []\nrules: ['MATCH,DIRECT']\n"),
            )
            .await
            .unwrap();
        let imported = session.profiles[1].id.clone();
        session.activate(&imported).unwrap();
        assert!(!session.document().builtin);
        assert_eq!(session.draft.enabled, [true; 5]);
        assert!(
            session
                .runtime(&session.settings)
                .unwrap()
                .contains(core::config::SUBSCRIPTION_RULES[0])
        );
        session.delete(&imported).unwrap();
        assert_eq!(session.rule_profile, default);
        assert!(session.document().builtin);
        assert_eq!(session.draft.custom[0].rule, custom);
    }

    #[tokio::test]
    async fn inactive_rules_validate_references_without_reloading_the_active_profile() {
        struct Offline;
        impl NativeHost for Offline {
            fn request(&self, _: Value) -> Result<Value> {
                panic!("applying inactive rules must not reload the active profile");
            }
        }
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Offline)).unwrap();
        let active = session.profile().id.clone();
        let mut settings = session.settings.clone();
        settings.run_mode = "direct".into();
        session.commit_settings(settings).unwrap();
        session.running = true;
        session.vpn = true;
        let raw = "proxies: []\nproxy-groups: [{name: Fallback, type: select, proxies: [DIRECT]}]\nrules: ['MATCH,DIRECT']\n";
        session
            .save_profile(None, "Inactive", "", Some(raw))
            .await
            .unwrap();
        let inactive = session.profiles[1].id.clone();
        session.select_rules(&inactive).unwrap();
        session
            .save_rule("", "DOMAIN,custom.example.test,Missing", 1)
            .unwrap();
        let selected = format!("c:{}", session.draft.custom[0].id);
        let settings = session.settings.clone();
        let settings_path = root.path().join("settings.json");
        let runtime_path = session.store.runtime().join("config.yaml");
        let old_settings = std::fs::read(&settings_path).unwrap();
        let old_runtime = std::fs::read(&runtime_path).unwrap();
        let profile_path = session.store.profile_path(&inactive).unwrap();
        for (rule, reason) in [
            ("DOMAIN,custom.example.test,Missing", "proxy [Missing]"),
            ("RULE-SET,Missing,Fallback", "rule set [Missing]"),
            (
                "SUB-RULE,(DOMAIN,custom.example.test),Missing",
                "sub-rule [Missing]",
            ),
        ] {
            session.save_rule(&selected, rule, 1).unwrap();
            let draft = session.draft.clone();
            let error = session.apply_rules().unwrap_err();
            assert!(error.to_string().contains(reason), "{error:#}");
            assert_eq!(session.draft, draft);
            assert_eq!(session.settings, settings);
            assert_eq!(std::fs::read(&settings_path).unwrap(), old_settings);
        }
        session
            .save_rule(&selected, "DOMAIN,custom.example.test,Fallback", 1)
            .unwrap();
        let draft = session.draft.clone();
        let index_path = root.path().join("profiles.json");
        let old_index = std::fs::read(&index_path).unwrap();
        let malformed = "proxies: []\nrules: [42]\n";
        assert!(
            session
                .save_profile(Some(&inactive), "Replacement", "", Some(malformed))
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&index_path).unwrap(), old_index);
        assert_eq!(std::fs::read_to_string(&profile_path).unwrap(), raw);
        std::fs::write(&profile_path, malformed).unwrap();
        assert!(session.apply_rules().is_err());
        assert_eq!(session.draft, draft);
        assert_eq!(std::fs::read(&settings_path).unwrap(), old_settings);
        std::fs::write(&profile_path, raw).unwrap();
        session.apply_rules().unwrap();
        assert_eq!(session.store.load_settings().unwrap(), session.settings);
        assert_eq!(*session.settings.rule_profiles[&inactive], draft);
        assert_eq!(session.profile().id, active);
        assert!(session.running && session.vpn);
        assert_eq!(std::fs::read_to_string(profile_path).unwrap(), raw);
        assert_eq!(std::fs::read(runtime_path).unwrap(), old_runtime);
    }

    #[tokio::test]
    async fn saving_an_unselected_profile_validates_its_rules_before_writing() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let raw = "proxies: []\nrules: ['MATCH,DIRECT']\n";
        session
            .save_profile(None, "Inactive", "", Some(raw))
            .await
            .unwrap();
        let inactive = session.profiles.last().unwrap().id.clone();
        let profile = session.store.profile_path(&inactive).unwrap();
        let index = root.path().join("profiles.json");
        let index_before = std::fs::read(&index).unwrap();

        assert!(
            session
                .save_profile(
                    Some(&inactive),
                    "Replacement",
                    "",
                    Some("proxies: []\nrules: [42]\n"),
                )
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&profile).unwrap(), raw.as_bytes());
        assert_eq!(std::fs::read(index).unwrap(), index_before);
    }

    #[tokio::test]
    async fn unselected_profile_update_validates_the_full_runtime_before_writing() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let raw = "proxies: []\nrules: ['MATCH,DIRECT']\n";
        session
            .save_profile(None, "Inactive", "", Some(raw))
            .await
            .unwrap();
        let inactive = session.profiles.last().unwrap().id.clone();
        let path = session.store.profile_path(&inactive).unwrap();
        let index = root.path().join("profiles.json");
        let index_before = std::fs::read(&index).unwrap();
        let error = session
            .save_profile(
                Some(&inactive),
                "Inactive",
                "",
                Some("proxies: []\nrules: ['MATCH,DIRECT']\nsniffer: invalid\n"),
            )
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("sniffer"), "{error:#}");
        assert_eq!(std::fs::read(path).unwrap(), raw.as_bytes());
        assert_eq!(std::fs::read(index).unwrap(), index_before);
    }

    #[test]
    fn failed_active_rule_reload_restores_the_persisted_runtime_and_keeps_the_draft() {
        struct Host {
            reloads: std::sync::Mutex<Vec<String>>,
            block_runtime_save: Option<PathBuf>,
        }
        impl NativeHost for Host {
            fn request(&self, request: Value) -> Result<Value> {
                assert_eq!(request["op"], "reload");
                let config = request["config"].as_str().unwrap();
                self.reloads.lock().unwrap().push(config.into());
                if config.contains("reject-reload.example.test") {
                    if let Some(path) = &self.block_runtime_save {
                        std::fs::remove_file(path).unwrap();
                        std::fs::create_dir(path).unwrap();
                    } else {
                        anyhow::bail!("simulated rejection");
                    }
                }
                Ok(json!({"ok":true}))
            }
        }
        for blocked in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let runtime = root.path().join("runtime/config.yaml");
            let native = Arc::new(Host {
                reloads: Default::default(),
                block_runtime_save: blocked.then(|| runtime.clone()),
            });
            let mut session = Session::open(root.path().into(), native.clone()).unwrap();
            let mut settings = session.settings.clone();
            settings.run_mode = "direct".into();
            session.commit_settings(settings.clone()).unwrap();
            let old_runtime = session.runtime(&settings).unwrap() + "\n# live before apply\n";
            std::fs::write(&runtime, &old_runtime).unwrap();
            session.running = true;
            session
                .save_rule("", "DOMAIN,reject-reload.example.test,REJECT", 1)
                .unwrap();
            let draft = session.draft.clone();
            let error = session.apply_rules().unwrap_err().to_string();
            if blocked {
                assert!(error.contains("磁盘恢复也失败"), "{error}");
                std::fs::remove_dir(&runtime).unwrap();
                assert!(core::profile_transaction::recover(&session.store.root).unwrap());
            } else {
                assert!(error.contains("simulated rejection"), "{error}");
                assert!(!core::profile_transaction::recover(&session.store.root).unwrap());
            }
            assert_eq!(session.settings, settings);
            assert_eq!(session.store.load_settings().unwrap(), settings);
            assert_eq!(std::fs::read_to_string(runtime).unwrap(), old_runtime);
            assert_eq!(session.draft, draft);
            let requests = native.reloads.lock().unwrap();
            assert_eq!(requests.len(), 2);
            assert_eq!(requests[1], old_runtime);
        }
    }

    #[test]
    fn mobile_rule_moves_and_disabled_edits_preserve_identity_and_draft() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        session.initialize().unwrap();
        session
            .save_rule_state("", "GEOIP,CN,DIRECT,no-resolve", 1, false)
            .unwrap();
        let id = format!("c:{}", session.draft.custom[0].id);
        session
            .save_rule(&id, "IP-CIDR,192.0.2.0/24,DIRECT,no-resolve", 1)
            .unwrap();
        assert!(
            !session.draft.custom[0].enabled,
            "editing must preserve the disabled state"
        );
        let (rows, _) = session.document().rows(&session.draft);
        let last = rows.last().unwrap().id.clone();
        session.move_rule(&id, &last).unwrap();
        assert_eq!(
            session.document().rows(&session.draft).0.last().unwrap().id,
            id
        );
        session.move_rule_to(&id, 1).unwrap();
        assert_eq!(session.document().rows(&session.draft).0[0].id, id);
        let before = session.draft.clone();
        assert!(session.move_rule(&id, "missing").is_err());
        assert!(session.move_rule_to("missing", 1).is_err());
        assert!(session.toggle_rule(&last).is_err());
        assert_eq!(session.draft, before);
        session.toggle_rule(&id).unwrap();
        session.apply_rules().unwrap();
        drop(session);
        let reopened = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        assert!(reopened.draft.custom[0].enabled);
        assert_eq!(format!("c:{}", reopened.draft.custom[0].id), id);
        assert!(reopened.draft.custom[0].rule.ends_with(",no-resolve"));
        assert_eq!(reopened.document().rows(&reopened.draft).0[0].id, id);
    }
    #[test]
    fn rejected_mobile_rule_edits_leave_the_draft_unchanged() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let initial = session.draft.clone();
        let original = session.document().rows(&initial).0[0].raw.to_string();
        for (raw, position) in [
            ("DOMAIN,unique.example,DIRECT", 0),
            ("DOMAIN,unique.example,DIRECT", usize::MAX),
            (original.as_str(), 1),
        ] {
            assert!(session.save_rule_state("", raw, position, true).is_err());
            assert_eq!(session.draft, initial);
        }
        session
            .save_rule_state("", " DOMAIN,unique.example,DIRECT ", 1, true)
            .unwrap();
        let id = format!("c:{}", session.draft.custom[0].id);
        let saved = session.draft.clone();
        assert!(
            session
                .save_rule_state("", "DOMAIN,unique.example,DIRECT", 1, true)
                .is_err()
        );
        assert!(
            session
                .save_rule_state("c:missing", "DOMAIN,another.example,DIRECT", 1, true)
                .is_err()
        );
        for position in [0, usize::MAX] {
            assert!(session.move_rule_to(&id, position).is_err());
        }
        assert_eq!(session.draft, saved);
        session
            .save_rule_state(&id, "DOMAIN,unique.example,DIRECT", 1, true)
            .unwrap();
        assert_eq!(session.draft, saved);
        session
            .save_rule_state("", "DOMAIN,unique.example,DIRECT", 2, false)
            .unwrap();
        assert!(!session.draft.custom[1].enabled);
        let disabled = format!("c:{}", session.draft.custom[1].id);
        let before = session.draft.clone();
        assert!(session.toggle_rule(&disabled).is_err());
        assert_eq!(session.draft, before);
    }
    #[test]
    fn actual_mobile_rule_errors_follow_language_without_changing_the_draft() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let draft = session.draft.clone();
        let rows = session.document().rows(&draft).0.len();
        let errors = [
            (
                session
                    .save_rule_state("", "DOMAIN,unique.example,DIRECT", 0, true)
                    .unwrap_err(),
                format!("Insertion position must be between 1 and {}", rows + 1),
            ),
            (
                session.move_rule_to("missing", 0).unwrap_err(),
                format!("Move position must be between 1 and {rows}"),
            ),
            (
                session.move_rule("missing", "missing").unwrap_err(),
                "The target rule changed; drag again".into(),
            ),
        ];
        for (error, expected) in errors {
            let raw = format!("{error:#}");
            assert_eq!(
                core::error_message::localize(&raw, core::config::Language::English),
                expected
            );
            assert_eq!(
                core::error_message::localize(&raw, core::config::Language::SimplifiedChinese),
                raw
            );
        }
        assert_eq!(session.draft, draft);
    }
    #[test]
    fn mobile_rule_limit_failure_does_not_poison_the_draft() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        session.draft.custom = (0..1000)
            .map(|index| CustomRule {
                id: uuid::Uuid::new_v4().to_string(),
                rule: format!("DOMAIN,rule-{index}.example,DIRECT"),
                enabled: true,
            })
            .collect();
        let before = session.draft.clone();
        assert!(
            session
                .save_rule_state("", "DOMAIN,overflow.example,DIRECT", 1, true)
                .is_err()
        );
        assert_eq!(session.draft, before);
        session.draft.validate().unwrap();
    }
    #[test]
    fn only_local_overrides_can_exclude_vpn_routes() {
        let id = uuid::Uuid::new_v4().to_string();
        let mut settings = Settings {
            active_profile: Some(id.clone()),
            ..Default::default()
        };
        let source = "proxies: [{name: Test, type: socks5, server: 127.0.0.1, port: 1080}]\ntun: {route-exclude-address: ['0.0.0.0/0']}\nrules: ['MATCH,Test']";
        let overlay = core::config::overrides::GlobalOverride::parse(
            "tun: {route-exclude-address: ['192.0.2.0/24', '2001:db8::/32']}",
        )
        .unwrap();
        let routes = |settings: &Settings, builtin, enabled: bool| {
            let raw = mobile_runtime_with_override(
                source,
                settings,
                &id,
                builtin,
                enabled.then_some(&overlay),
            )
            .unwrap();
            let config: yaml_serde::Value = yaml_serde::from_str(&raw).unwrap();
            config["tun"]["route-exclude-address"].clone()
        };
        assert!(routes(&settings, false, false).is_null());
        assert!(routes(&settings, true, true).is_null());
        assert_eq!(
            routes(&settings, false, true),
            yaml_serde::to_value(overlay.route_exclusions()).unwrap()
        );
        use crate::core::claude_check::protection::{Previous, Protection};
        settings.claude_protection = Some(Arc::new(Protection::new(
            id.clone(),
            "Test".into(),
            Previous {
                mode: settings.run_mode.clone(),
                proxy_mode: core::model::ProxyMode::Off,
                selectors: Default::default(),
            },
        )));
        assert!(routes(&settings, false, true).is_null());
    }

    #[test]
    fn mobile_never_inherits_subscription_owned_routes_or_controller() {
        let settings = Settings {
            ipv6: false,
            ..Settings::default()
        };
        let raw = "proxies: []\nrules: ['MATCH,DIRECT']\ntun:\n  enable: true\n  auto-route: true\n  file-descriptor: 42\nexternal-controller: 0.0.0.0:1\n";
        let raw = core::config::runtime_config(raw, &settings).unwrap();
        let value: yaml_serde::Value =
            yaml_serde::from_str(&android_safe_config(&raw).unwrap()).unwrap();
        assert_eq!(value["tun"].as_mapping().unwrap().len(), 1);
        assert_eq!(value["tun"]["enable"], false);
        assert_eq!(value["ipv6"], false);
        assert_eq!(
            value["external-controller"],
            format!("127.0.0.1:{}", settings.controller_port)
        );
        assert_eq!(value["secret"], settings.secret);
    }

    #[test]
    fn mobile_data_is_explicit_and_invalid_sources_do_not_replace_it() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let before = session.raw().unwrap();
        assert!(session.activate("missing").is_err());
        assert_eq!(session.raw().unwrap(), before);
        assert!(session.delete(&session.profile().id.clone()).is_err());
        assert!(session.save_rule("", "", 1).is_err());
    }
    #[tokio::test]
    async fn switching_profiles_follows_active_rules_without_losing_a_draft() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let original = session.profile().id.clone();
        session
            .save_profile(
                None,
                "另一订阅",
                "",
                Some("proxies: []\nrules: ['DOMAIN,example.test,DIRECT', 'MATCH,DIRECT']\n"),
            )
            .await
            .unwrap();
        let next = session
            .profiles
            .iter()
            .find(|p| p.name == "另一订阅")
            .unwrap()
            .id
            .clone();
        session.activate(&next).unwrap();
        assert_eq!(session.rule_profile, next);
        assert!(
            session
                .document()
                .original
                .iter()
                .any(|r| r.raw.contains("example.test"))
        );
        session
            .save_rule("", "DOMAIN-SUFFIX,draft.test,DIRECT", 1)
            .unwrap();
        let draft = session.draft.clone();
        session.activate(&original).unwrap();
        assert_eq!(session.profile().id, original);
        assert_eq!(session.rule_profile, next);
        assert_eq!(session.draft, draft);
        assert!(session.select_rules(&original).is_err());
    }
    #[test]
    fn background_stats_keep_a_bounded_first_screen_and_correct_rate_interval() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(Fake)).unwrap();
        let at = Instant::now();
        let connections = |upload| Connections {
            upload_total: upload,
            connections: (0..80)
                .map(|id| core::api::Connection {
                    id: id.to_string().into(),
                    upload,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        session.apply_snapshot(Snapshot {
            proxies: None,
            connections: Some(connections(10)),
            stats: core::api::ConnectionStats {
                count: 80,
                upload_total: 10,
                download_total: 0,
            },
            at,
        });
        session.apply_snapshot(Snapshot {
            proxies: None,
            connections: None,
            stats: core::api::ConnectionStats {
                count: 90,
                upload_total: 110,
                download_total: 0,
            },
            at: at + std::time::Duration::from_secs(1),
        });
        assert_eq!(session.count, 90);
        assert_eq!(session.connections.connections.len(), 50);
        assert_eq!(session.rates.0, 100);
        session.apply_snapshot(Snapshot {
            proxies: None,
            connections: Some(connections(210)),
            stats: core::api::ConnectionStats {
                count: 80,
                upload_total: 210,
                download_total: 0,
            },
            at: at + std::time::Duration::from_secs(2),
        });
        assert_eq!(
            session.connections.connections[0].rates.unwrap().upload,
            100
        );
        session.clear_snapshot();
        assert_eq!(session.count, 0);
        assert!(session.connections.connections.is_empty());
        assert_eq!(session.rates, (0, 0));
    }
    #[test]
    fn vpn_dns_stays_available_with_override_off_and_subscription_dns_disabled() {
        let settings = Settings {
            dns_override: false,
            ..Settings::default()
        };
        for upstreams in ["", "  nameserver: []\n", "  nameserver: [9.9.9.9]\n"] {
            let raw = format!(
                "proxies: []\nrules: ['MATCH,DIRECT']\ndns:\n  enable: false\n  nameserver-policy: {{example.test: 1.1.1.1}}\n{upstreams}"
            );
            let raw = core::config::runtime_config(&raw, &settings).unwrap();
            let value: yaml_serde::Value =
                yaml_serde::from_str(&android_safe_config(&raw).unwrap()).unwrap();
            assert_eq!(value["dns"]["enable"], true);
            assert_eq!(value["dns"]["nameserver-policy"]["example.test"], "1.1.1.1");
            let expected = if upstreams.contains("9.9.9.9") {
                yaml_serde::to_value(["9.9.9.9"]).unwrap()
            } else {
                yaml_serde::to_value(core::config::DEFAULT_DNS_NAMESERVERS).unwrap()
            };
            assert_eq!(value["dns"]["nameserver"], expected);
            assert!(!settings.dns_override);
        }
    }
    #[test]
    fn failed_native_reload_restores_saved_settings_and_runtime() {
        struct RejectIpv4;
        impl NativeHost for RejectIpv4 {
            fn request(&self, value: Value) -> Result<Value> {
                ensure!(
                    value["op"] != "reload" || value["ipv6"] != false,
                    "simulated native reload failure"
                );
                Ok(json!({"ok":true}))
            }
        }
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), Arc::new(RejectIpv4)).unwrap();
        session.initialize().unwrap();
        let before = std::fs::read(session.store.runtime().join("config.yaml")).unwrap();
        let mut next = session.settings.clone();
        next.ipv6 = false;
        assert!(session.commit_settings(next).is_err());
        assert!(session.settings.ipv6);
        assert!(session.store.load_settings().unwrap().ipv6);
        assert_eq!(
            std::fs::read(session.store.runtime().join("config.yaml")).unwrap(),
            before
        );
        assert!(!core::profile_transaction::recover(&session.store.root).unwrap());
    }
}
