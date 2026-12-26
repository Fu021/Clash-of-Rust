//! Choose, download and switch the mihomo core without holding the owner lock
//! during network transfers.
use super::*;
use clash_client_core::mihomo_core::{
    self, BundledMihomo, CheckOutcome, InstalledMihomo, MihomoRelease, MihomoStatus, Selection,
    StageOutcome, UpdateOutcome,
};
use tokio::sync::watch;

const BUSY: &str = "Mihomo 内核正在更新，请稍候";

/// One concrete mihomo binary: the bundled core or a downloaded version.
#[derive(Clone)]
pub struct CoreChoice {
    root: PathBuf,
    resources: PathBuf,
    bundled: Option<BundledMihomo>,
    download: Option<InstalledMihomo>,
}

impl CoreChoice {
    pub fn read(root: &std::path::Path, resources: &std::path::Path) -> Self {
        Self::resolve(root, resources, &mihomo_core::selection(root))
    }

    pub fn resolve(
        root: &std::path::Path,
        resources: &std::path::Path,
        selection: &Selection,
    ) -> Self {
        let bundled = mihomo_core::read_bundled_info(resources);
        Self {
            download: mihomo_core::resolve_selection(root, selection, bundled.as_ref()),
            bundled,
            root: root.to_owned(),
            resources: resources.to_owned(),
        }
    }

    fn sha256(&self) -> Option<&str> {
        self.download
            .as_ref()
            .map(|item| item.sha256.as_str())
            .or(self.bundled.as_ref().map(|item| item.exe_sha256.as_str()))
    }

    pub fn version(&self) -> &str {
        self.download
            .as_ref()
            .map(|item| item.tag.as_str())
            .or(self.bundled.as_ref().map(|item| item.version.as_str()))
            .unwrap_or("-")
    }

    pub(super) fn path(&self) -> Result<PathBuf> {
        match &self.download {
            Some(item) => Ok(mihomo_core::binary_path(&self.root, &item.tag)),
            None => assets::core_path(&self.resources),
        }
    }

    /// TUN never runs a user-writable binary. True when the administrator-owned
    /// copy it would run differs from this choice, so replacing it needs consent.
    pub fn needs_authorization(&self) -> bool {
        let protected = platform::privileged_mihomo_info();
        #[cfg(target_os = "linux")]
        {
            // Root runs the chosen core directly; other installations cannot
            // authorize TUN in the first place.
            let Ok(core) = assets::core_path(&self.resources) else {
                return false;
            };
            if platform::core_launcher(&core).is_none() {
                return false;
            }
            let protected = protected.or_else(|| self.bundled.clone());
            protected.as_ref().map(|item| item.exe_sha256.as_str()) != self.sha256()
        }
        #[cfg(not(target_os = "linux"))]
        match protected {
            Some(protected) => Some(protected.exe_sha256.as_str()) != self.sha256(),
            // Installing the helper brings the bundled core along.
            None => self.download.is_some(),
        }
    }

    /// Replace the administrator-owned copy. Blocks on the system's prompt.
    pub fn authorize(&self, terminal: bool) -> Result<()> {
        match &self.download {
            Some(item) => platform::sync_privileged_mihomo(
                &self.resources,
                &mihomo_core::binary_path(&self.root, &item.tag),
                &item.sha256,
                &item.tag,
                terminal,
            ),
            None => platform::reset_privileged_mihomo(&self.resources, terminal),
        }
    }
}

impl Engine {
    pub fn mihomo_status(&self) -> MihomoStatus {
        MihomoStatus::read(
            &self.store.root,
            mihomo_core::read_bundled_info(&self.resources).as_ref(),
        )
    }

    /// The version reported by a running mihomo, which can lag behind the
    /// selection until TUN is authorized again.
    pub fn running_version(&self) -> Option<&str> {
        (self.effective_core_engine() == crate::config::CoreEngine::Mihomo
            && !self.version.is_empty())
        .then_some(self.version.as_str())
    }

    pub(super) fn core_choice(&self) -> CoreChoice {
        CoreChoice::read(&self.store.root, &self.resources)
    }

    /// Replace the administrator-owned core before entering TUN. Returns
    /// whether it changed, which also ends any core running from the old copy.
    pub(super) async fn authorize_core(choice: CoreChoice) -> Result<bool> {
        tokio::task::spawn_blocking(move || {
            let needed = choice.needs_authorization();
            if needed {
                choice.authorize(false)?;
            }
            Ok(needed)
        })
        .await?
    }

    /// Like `authorize_core`, but a failure after consent may already have ended
    /// the TUN core. Bring it back instead of leaving the network without one.
    pub(super) async fn authorize_running(
        &mut self,
        choice: CoreChoice,
        previous: Option<&RestartState>,
    ) -> Result<bool> {
        let error = match Self::authorize_core(choice).await {
            Ok(replaced) => return Ok(replaced),
            Err(error) => error,
        };
        let Some(previous) = previous else {
            return Err(error);
        };
        if self.healthy().await.is_ok() {
            return Err(error);
        }
        append(
            &self.logs,
            format!("[客户端] 更换 TUN 内核失败，正在恢复原内核：{error:#}"),
        );
        Err(match self.restart_core(previous, true, true).await {
            Ok(()) => error.context("更换 TUN 内核失败，已恢复原内核"),
            Err(restore) => {
                error.context(format!("更换 TUN 内核失败，恢复原内核也失败：{restore:#}"))
            }
        })
    }

    /// Reject a core that cannot run here or cannot read the active profile
    /// before anything about the running one changes.
    async fn check_core(&self, choice: &CoreChoice) -> Result<()> {
        let path = choice.path()?;
        let mut command = Command::new(&path);
        command.arg("-v").kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let output = tokio::time::timeout(Duration::from_secs(20), command.output())
            .await
            .context("内核程序没有响应")?
            .context("内核程序无法运行")?;
        ensure!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains(choice.version()),
            "内核程序无法运行或版本不符"
        );
        if self.running() && self.effective_core_engine() == crate::config::CoreEngine::Mihomo {
            let id = self
                .settings
                .active_profile
                .as_deref()
                .context("请先选择订阅")?;
            let raw = read_profile(&self.store.profile_path(id)?)?;
            let payload = self.profile_payload(&raw, &self.settings, id)?;
            self.validate_with(&path, &payload, &self.store.runtime(), false)
                .await?;
        }
        Ok(())
    }

    /// Restart the running core from the saved selection. `replaced` means the
    /// administrator-owned copy, and any session running it, was just changed.
    async fn restart_core(
        &mut self,
        previous: &RestartState,
        tun: bool,
        replaced: bool,
    ) -> Result<()> {
        #[cfg(target_os = "macos")]
        if replaced {
            self.mac_tun = None;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = replaced;
        self.stop().await?;
        #[cfg(windows)]
        if !tun {
            // The service only runs its own copy of the core.
            self.windows_tun = false;
        }
        #[cfg(target_os = "macos")]
        if !tun {
            self.mac_tun = None;
        } else if !self
            .mac_tun
            .as_ref()
            .is_some_and(|session| session.is_available())
        {
            self.mac_tun = Some(Self::open_mac_tun(true, None).await?);
        }
        #[cfg(target_os = "linux")]
        let _ = tun;
        self.resume(previous).await
    }

    /// Switch to `selection`, keeping the previous core when the new one fails.
    async fn switch_core(&mut self, selection: Selection) -> Result<()> {
        self.settings.require_mutable()?;
        let root = self.store.root.clone();
        let before = self.core_choice();
        let next = CoreChoice::resolve(&root, &self.resources, &selection);
        if next.sha256() == before.sha256() {
            mihomo_core::save_selection(&root, &selection)?;
            self.invalidate_views();
            return Ok(());
        }
        let (old, new) = (before.version().to_owned(), next.version().to_owned());
        self.check_core(&next)
            .await
            .with_context(|| format!("Mihomo {new} 无法使用，已保留 {old}"))?;
        let mihomo = self.effective_core_engine() == crate::config::CoreEngine::Mihomo;
        let previous = if mihomo {
            self.restart_state().await?
        } else {
            None
        };
        let tun = mihomo && self.settings.proxy_mode == ProxyMode::Tun
            || previous.as_ref().is_some_and(|state| state.tun);
        // Consent comes first: a cancelled prompt leaves everything as it was.
        let replaced = tun && self.authorize_running(next, previous.as_ref()).await?;
        let saved = mihomo_core::selection(&root);
        mihomo_core::save_selection(&root, &selection)?;
        if let Some(previous) = previous
            && let Err(error) = self.restart_core(&previous, tun, replaced).await
        {
            let rollback = async {
                mihomo_core::save_selection(&root, &saved)?;
                let replaced = tun && Self::authorize_core(before).await?;
                self.restart_core(&previous, tun, replaced).await
            }
            .await;
            self.invalidate_views();
            return Err(match rollback {
                Ok(()) => error.context(format!("Mihomo {new} 启动失败，已恢复 {old}")),
                Err(rollback) => error.context(format!(
                    "Mihomo {new} 启动失败，恢复 {old} 也失败：{rollback:#}"
                )),
            });
        }
        append(
            &self.logs,
            format!("[客户端] Mihomo 内核已从 {old} 切换至 {new}"),
        );
        self.invalidate_views();
        Ok(())
    }

    async fn mihomo_request<T: serde::de::DeserializeOwned>(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        operation: ControlCommand,
    ) -> Result<Option<T>> {
        let Some(remote) = shared.lock().await.remote.clone() else {
            return Ok(None);
        };
        let value: Value = remote.request(operation).await?;
        let mut engine = shared.lock().await;
        engine.apply_meta(remote.request(ControlCommand::Meta).await?)?;
        serde_json::from_value(value)
            .map(Some)
            .context("Mihomo 内核操作结果无效")
    }

    fn download_routes(&self) -> Vec<crate::network::Route> {
        let port = self.running().then_some(self.settings.download_ports());
        crate::network::available_routes(port, "https")
    }

    pub async fn check_mihomo_update_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
    ) -> Result<CheckOutcome> {
        Self::check_mihomo_update_cancellable(shared, None).await
    }

    pub(crate) async fn check_mihomo_update_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<CheckOutcome> {
        if let Some(outcome) = Self::mihomo_request(shared, ControlCommand::MihomoCheck).await? {
            return Ok(outcome);
        }
        let (root, bundled, routes) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            (
                engine.store.root.clone(),
                mihomo_core::read_bundled_info(&engine.resources),
                engine.download_routes(),
            )
        };
        downloads::until_disconnected(
            mihomo_core::check_update(&root, bundled.as_ref(), &routes),
            &mut disconnected,
        )
        .await
    }

    /// Recent versions that can be added on this platform.
    pub async fn mihomo_releases_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
    ) -> Result<Vec<MihomoRelease>> {
        Self::mihomo_releases_cancellable(shared, None).await
    }

    pub(crate) async fn mihomo_releases_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<Vec<MihomoRelease>> {
        if let Some(releases) = Self::mihomo_request(shared, ControlCommand::MihomoReleases).await?
        {
            return Ok(releases);
        }
        let routes = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            engine.download_routes()
        };
        downloads::until_disconnected(mihomo_core::list_releases(&routes), &mut disconnected).await
    }

    /// Download the newest version and switch to it.
    pub async fn update_mihomo_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
    ) -> Result<UpdateOutcome> {
        Self::download_mihomo(shared, None, None).await
    }

    /// Download one version. It only becomes active when the automatic choice
    /// picks it as the newest.
    pub async fn install_mihomo_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        version: String,
    ) -> Result<UpdateOutcome> {
        Self::download_mihomo(shared, Some(version), None).await
    }

    pub(crate) async fn download_mihomo(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        version: Option<String>,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<UpdateOutcome> {
        let operation = match &version {
            Some(version) => ControlCommand::MihomoInstall {
                version: version.clone(),
            },
            None => ControlCommand::MihomoUpdate,
        };
        if let Some(outcome) = Self::mihomo_request(shared, operation).await? {
            return Ok(outcome);
        }
        let (mut job, root, bundled, routes) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            let job = engine.mihomo_updates.begin(BUSY)?;
            append(
                &engine.logs,
                match &version {
                    Some(version) => format!("[客户端] 开始下载 Mihomo 内核 {version}"),
                    None => "[客户端] 开始下载并更新最新 Mihomo 内核".into(),
                },
            );
            (
                job,
                engine.store.root.clone(),
                mihomo_core::read_bundled_info(&engine.resources),
                engine.download_routes(),
            )
        };
        let staged = job
            .download(
                async {
                    match &version {
                        Some(version) => {
                            mihomo_core::stage_version(&root, bundled.as_ref(), &routes, version)
                                .await
                        }
                        None => mihomo_core::stage_latest(&root, bundled.as_ref(), &routes).await,
                    }
                },
                &mut disconnected,
            )
            .await?;
        let staged = match staged {
            StageOutcome::UpToDate(item) => {
                return Ok(UpdateOutcome::UpToDate { version: item.tag });
            }
            StageOutcome::BundledUpToDate { version } => {
                return Ok(UpdateOutcome::UpToDate { version });
            }
            StageOutcome::Staged(staged) => staged,
        };
        let mut engine = shared.lock().await;
        job.ensure_current(&disconnected)?;
        engine.settings.require_mutable()?;
        engine.adopt_core(*staged, version.is_none()).await
    }

    /// Add a downloaded version and switch to it when it was requested as an
    /// update or the automatic choice picks it.
    async fn adopt_core(
        &mut self,
        staged: mihomo_core::StagedMihomo,
        update: bool,
    ) -> Result<UpdateOutcome> {
        let root = self.store.root.clone();
        let current = self.core_choice();
        let previous = current.version().to_owned();
        // The automatic choice would follow the new file by itself. Hold the
        // current core until the switch below has succeeded.
        let selection = mihomo_core::selection(&root);
        let switching = update || selection == Selection::Auto;
        if switching {
            let pinned = match &current.download {
                Some(item) => Selection::Version(item.tag.clone()),
                None => Selection::Bundled,
            };
            mihomo_core::save_selection(&root, &pinned)?;
        }
        let installed = match staged.commit(&root) {
            Ok(installed) => installed,
            Err(error) => {
                mihomo_core::save_selection(&root, &selection)?;
                return Err(error);
            }
        };
        append(
            &self.logs,
            format!("[客户端] 已下载 Mihomo 内核 {}", installed.tag),
        );
        self.invalidate_views();
        if switching {
            // A failure keeps the pinned core: returning to the automatic
            // choice would select the version that has just failed.
            self.switch_core(Selection::Auto).await.with_context(|| {
                format!(
                    "已下载 Mihomo {}，但未切换；当前固定使用 {previous}",
                    installed.tag
                )
            })?;
        }
        Ok(UpdateOutcome::Installed {
            installed,
            previous_version: Some(previous),
        })
    }

    pub async fn select_mihomo_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        selection: Selection,
    ) -> Result<()> {
        if Self::mihomo_request::<Value>(
            shared,
            ControlCommand::MihomoSelect {
                version: selection.clone(),
            },
        )
        .await?
        .is_some()
        {
            return Ok(());
        }
        let mut engine = shared.lock().await;
        engine.settings.require_mutable()?;
        let _job = engine.mihomo_updates.begin(BUSY)?;
        if let Selection::Version(tag) = &selection {
            let versions = mihomo_core::installed_versions(&engine.store.root);
            ensure!(
                versions.iter().any(|item| item.tag == *tag),
                "未下载 Mihomo {tag}"
            );
            ensure!(
                mihomo_core::supported(tag),
                "Mihomo {tag} 与当前软件不兼容，请选择 {} 或更新的版本",
                mihomo_core::MINIMUM_VERSION
            );
        }
        engine.switch_core(selection).await
    }

    pub async fn remove_mihomo_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        version: String,
    ) -> Result<()> {
        if Self::mihomo_request::<Value>(
            shared,
            ControlCommand::MihomoRemove {
                version: version.clone(),
            },
        )
        .await?
        .is_some()
        {
            return Ok(());
        }
        let mut engine = shared.lock().await;
        engine.settings.require_mutable()?;
        let _job = engine.mihomo_updates.begin(BUSY)?;
        let tag = mihomo_core::canonical_tag(&version).context("内核版本号无效")?;
        ensure!(
            engine
                .core_choice()
                .download
                .is_none_or(|item| item.tag != tag),
            "Mihomo {tag} 正在使用，请先切换到其他版本"
        );
        mihomo_core::remove_version(&engine.store.root, &tag)?;
        append(&engine.logs, format!("[客户端] 已删除 Mihomo 内核 {tag}"));
        engine.invalidate_views();
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::engine::test_support::fixture;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in core that only answers `-v`.
    fn script(reports: &str) -> String {
        format!("#!/bin/sh\necho 'Mihomo Meta {reports} test'\n")
    }

    fn write_executable(path: &std::path::Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn sha256(text: &str) -> String {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), text).unwrap();
        clash_client_core::file_hash::hash_file(file.path())
            .unwrap()
            .0
    }

    fn staged(tag: &str, reports: &str) -> mihomo_core::StagedMihomo {
        use std::io::Write;
        let text = script(reports);
        let mut extracted = tempfile::NamedTempFile::new().unwrap();
        extracted.write_all(text.as_bytes()).unwrap();
        extracted
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o755))
            .unwrap();
        mihomo_core::StagedMihomo {
            extracted,
            record: InstalledMihomo {
                tag: tag.into(),
                version: tag.trim_start_matches('v').into(),
                asset: "fixture".into(),
                sha256: sha256(&text),
                published_at: None,
                installed_at: 1,
                size: text.len() as u64,
            },
        }
    }

    /// An engine with a bundled v1.19.35 and no running core.
    fn engine(root: &std::path::Path) -> Arc<tokio::sync::Mutex<Engine>> {
        let resources = root.join("resources");
        let text = script("v1.19.35");
        write_executable(&resources.join("mihomo"), &text);
        std::fs::write(
            resources.join("core.json"),
            serde_json::to_vec(&json!({"version": "v1.19.35", "exe_sha256": sha256(&text)}))
                .unwrap(),
        )
        .unwrap();
        let mut engine = fixture(Store::at(root.join("data")).unwrap());
        engine.resources = resources;
        Arc::new(tokio::sync::Mutex::new(engine))
    }

    async fn current(shared: &Arc<tokio::sync::Mutex<Engine>>) -> (Selection, String) {
        let status = shared.lock().await.mihomo_status();
        (
            status.selection.clone(),
            status.current_version().unwrap().into(),
        )
    }

    #[tokio::test]
    async fn downloaded_versions_can_be_chosen_removed_and_returned_to_bundled() {
        let root = tempfile::tempdir().unwrap();
        let shared = engine(root.path());
        assert_eq!(
            current(&shared).await,
            (Selection::Auto, "v1.19.35".to_owned())
        );
        // An older version joins the list without replacing the newest one.
        let outcome = shared
            .lock()
            .await
            .adopt_core(staged("v1.19.33", "v1.19.33"), false)
            .await
            .unwrap();
        assert!(matches!(outcome, UpdateOutcome::Installed { .. }));
        assert_eq!(
            current(&shared).await,
            (Selection::Auto, "v1.19.35".to_owned())
        );
        // The automatic choice moves to a newer one.
        shared
            .lock()
            .await
            .adopt_core(staged("v1.19.36", "v1.19.36"), false)
            .await
            .unwrap();
        assert_eq!(
            current(&shared).await,
            (Selection::Auto, "v1.19.36".to_owned())
        );
        let error = Engine::remove_mihomo_shared(&shared, "v1.19.36".into())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("正在使用"), "{error:#}");

        let pinned = Selection::Version("v1.19.33".into());
        Engine::select_mihomo_shared(&shared, pinned.clone())
            .await
            .unwrap();
        assert_eq!(current(&shared).await, (pinned, "v1.19.33".to_owned()));
        // Adding a version while another one is pinned changes nothing else.
        shared
            .lock()
            .await
            .adopt_core(staged("v1.19.37", "v1.19.37"), false)
            .await
            .unwrap();
        assert_eq!(current(&shared).await.1, "v1.19.33");
        Engine::remove_mihomo_shared(&shared, "1.19.36".into())
            .await
            .unwrap();
        Engine::select_mihomo_shared(&shared, Selection::Bundled)
            .await
            .unwrap();
        assert_eq!(
            current(&shared).await,
            (Selection::Bundled, "v1.19.35".to_owned())
        );
        for missing in ["v1.19.36", "v1.19.40"] {
            let error =
                Engine::select_mihomo_shared(&shared, Selection::Version(missing.to_owned()))
                    .await
                    .unwrap_err();
            assert!(error.to_string().contains("未下载"), "{error:#}");
        }
    }

    #[tokio::test]
    async fn an_unusable_download_keeps_the_previous_core_selected() {
        let root = tempfile::tempdir().unwrap();
        let shared = engine(root.path());
        let error = shared
            .lock()
            .await
            .adopt_core(staged("v1.19.36", "v1.0.0"), true)
            .await
            .unwrap_err();
        let error = format!("{error:#}");
        assert!(error.contains("但未切换；当前固定使用 v1.19.35"), "{error}");
        // The automatic choice would run the broken version on the next start.
        assert_eq!(
            current(&shared).await,
            (Selection::Bundled, "v1.19.35".to_owned())
        );
        assert!(
            Engine::select_mihomo_shared(&shared, Selection::Auto)
                .await
                .is_err()
        );
        assert_eq!(current(&shared).await.0, Selection::Bundled);
        let english =
            clash_client_core::error_message::localize(&error, crate::config::Language::English);
        assert_eq!(
            english,
            "Downloaded Mihomo v1.19.36 but did not switch; staying on v1.19.35: Mihomo v1.19.36 is unusable; kept v1.19.35: The core program could not run or reports another version"
        );
    }

    #[tokio::test]
    async fn core_changes_wait_for_each_other_and_for_protection() {
        let root = tempfile::tempdir().unwrap();
        let shared = engine(root.path());
        let job = shared.lock().await.mihomo_updates.begin(BUSY).unwrap();
        for error in [
            Engine::select_mihomo_shared(&shared, Selection::Bundled)
                .await
                .unwrap_err(),
            Engine::remove_mihomo_shared(&shared, "v1.19.36".into())
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error.to_string(), BUSY);
        }
        drop(job);
        Engine::select_mihomo_shared(&shared, Selection::Bundled)
            .await
            .unwrap();
    }
}
