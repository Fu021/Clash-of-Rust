//! Choose, download and switch the proxy core without holding the owner lock
//! during network transfers.
use super::*;
use crate::config::CoreEngine;
use clash_client_core::cores::{
    self, BundledCore, CheckOutcome, CoreRelease, CoreStatus, Family, InstalledCore, Selection,
    StageOutcome, UpdateOutcome,
};
use tokio::sync::watch;

/// One concrete core binary: the bundled Mihomo or a downloaded version.
#[derive(Clone)]
pub struct CoreChoice {
    family: &'static Family,
    root: PathBuf,
    resources: PathBuf,
    bundled: Option<BundledCore>,
    download: Option<InstalledCore>,
}

impl CoreChoice {
    pub fn read(engine: CoreEngine, root: &std::path::Path, resources: &std::path::Path) -> Self {
        Self::resolve(engine, root, resources, &engine.family().selection(root))
    }

    pub fn resolve(
        engine: CoreEngine,
        root: &std::path::Path,
        resources: &std::path::Path,
        selection: &Selection,
    ) -> Self {
        let family = engine.family();
        let bundled = bundled(engine, resources);
        Self {
            family,
            download: family.resolve_selection(root, selection, bundled.as_ref()),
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
            Some(item) => Ok(self.family.binary_path(&self.root, &item.tag)),
            None if self.family.label == cores::MIHOMO.label => assets::core_path(&self.resources),
            None => bail!("尚未下载 {} 内核", self.family.label),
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
            let protected = protected.or_else(|| cores::read_bundled_info(&self.resources));
            protected.as_ref().map(|item| item.exe_sha256.as_str()) != self.sha256()
        }
        #[cfg(not(target_os = "linux"))]
        match protected {
            Some(protected) => Some(protected.exe_sha256.as_str()) != self.sha256(),
            // Installing the helper brings the bundled mihomo along.
            None => self.download.is_some(),
        }
    }

    /// Replace the administrator-owned copy. Blocks on the system's prompt.
    pub fn authorize(&self, terminal: bool) -> Result<()> {
        match &self.download {
            Some(item) => platform::sync_privileged_mihomo(
                &self.resources,
                &self.family.binary_path(&self.root, &item.tag),
                &item.sha256,
                &item.tag,
                terminal,
            ),
            None => platform::reset_privileged_mihomo(&self.resources, terminal),
        }
    }
}

/// A change to the downloaded versions of either core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreOperation {
    Check,
    Releases,
    Update,
    Install(String),
    Select(Selection),
    Remove(String),
}

impl CoreOperation {
    fn command(self, engine: CoreEngine) -> ControlCommand {
        use ControlCommand as Command;
        match (engine, self) {
            (CoreEngine::Mihomo, Self::Check) => Command::MihomoCheck,
            (CoreEngine::Mihomo, Self::Releases) => Command::MihomoReleases,
            (CoreEngine::Mihomo, Self::Update) => Command::MihomoUpdate,
            (CoreEngine::Mihomo, Self::Install(version)) => Command::MihomoInstall { version },
            (CoreEngine::Mihomo, Self::Select(version)) => Command::MihomoSelect { version },
            (CoreEngine::Mihomo, Self::Remove(version)) => Command::MihomoRemove { version },
            (CoreEngine::Oxidepath, Self::Check) => Command::OxidepathCheck,
            (CoreEngine::Oxidepath, Self::Releases) => Command::OxidepathReleases,
            (CoreEngine::Oxidepath, Self::Update) => Command::OxidepathUpdate,
            (CoreEngine::Oxidepath, Self::Install(version)) => {
                Command::OxidepathInstall { version }
            }
            (CoreEngine::Oxidepath, Self::Select(version)) => Command::OxidepathSelect { version },
            (CoreEngine::Oxidepath, Self::Remove(version)) => Command::OxidepathRemove { version },
        }
    }

    /// The operation a control command stands for, if it is one of these.
    pub(crate) fn from_command(command: &ControlCommand) -> Option<(CoreEngine, Self)> {
        use ControlCommand as Command;
        let mihomo = |operation| Some((CoreEngine::Mihomo, operation));
        let oxidepath = |operation| Some((CoreEngine::Oxidepath, operation));
        match command {
            Command::MihomoCheck => mihomo(Self::Check),
            Command::MihomoReleases => mihomo(Self::Releases),
            Command::MihomoUpdate => mihomo(Self::Update),
            Command::MihomoInstall { version } => mihomo(Self::Install(version.clone())),
            Command::MihomoReset => mihomo(Self::Select(Selection::Bundled)),
            Command::MihomoSelect { version } => mihomo(Self::Select(version.clone())),
            Command::MihomoRemove { version } => mihomo(Self::Remove(version.clone())),
            Command::OxidepathCheck => oxidepath(Self::Check),
            Command::OxidepathReleases => oxidepath(Self::Releases),
            Command::OxidepathUpdate => oxidepath(Self::Update),
            Command::OxidepathInstall { version } => oxidepath(Self::Install(version.clone())),
            Command::OxidepathSelect { version } => oxidepath(Self::Select(version.clone())),
            Command::OxidepathRemove { version } => oxidepath(Self::Remove(version.clone())),
            _ => None,
        }
    }
}

/// Only mihomo comes with the application.
fn bundled(engine: CoreEngine, resources: &std::path::Path) -> Option<BundledCore> {
    (engine == CoreEngine::Mihomo)
        .then(|| cores::read_bundled_info(resources))
        .flatten()
}

impl Engine {
    pub fn core_status(&self, engine: CoreEngine) -> CoreStatus {
        engine
            .family()
            .status(&self.store.root, bundled(engine, &self.resources).as_ref())
    }

    /// The version reported by a running mihomo, which can lag behind the
    /// selection until TUN is authorized again.
    pub fn running_version(&self) -> Option<&str> {
        (self.effective_core_engine() == CoreEngine::Mihomo && !self.version.is_empty())
            .then_some(self.version.as_str())
    }

    pub(super) fn core_choice(&self) -> CoreChoice {
        self.core_choice_for(self.effective_core_engine())
    }

    pub(super) fn core_choice_for(&self, engine: CoreEngine) -> CoreChoice {
        CoreChoice::read(engine, &self.store.root, &self.resources)
    }

    fn core_updates(&self, engine: CoreEngine) -> &downloads::UpdateGate {
        match engine {
            CoreEngine::Mihomo => &self.mihomo_updates,
            CoreEngine::Oxidepath => &self.oxidepath_updates,
        }
    }

    fn begin_core_change(&self, engine: CoreEngine) -> Result<downloads::UpdateJob> {
        self.require_core_changes(engine)?;
        self.core_updates(engine).begin(match engine {
            CoreEngine::Mihomo => "Mihomo 内核正在更新，请稍候",
            CoreEngine::Oxidepath => "Oxidepath 内核正在更新，请稍候",
        })
    }

    fn require_core_changes(&self, engine: CoreEngine) -> Result<()> {
        self.settings.require_mutable()?;
        ensure!(
            engine == CoreEngine::Mihomo || self.oxidepath_preview_enabled(),
            OXIDEPATH_PREVIEW_REQUIRED
        );
        Ok(())
    }

    /// Oxidepath is never bundled, so the first use downloads the newest version.
    pub(super) async fn ensure_core_available(&self, engine: CoreEngine) -> Result<()> {
        let choice = self.core_choice_for(engine);
        if engine == CoreEngine::Mihomo || choice.download.is_some() {
            return Ok(());
        }
        let family = engine.family();
        append(
            &self.logs,
            format!("[客户端] 本地没有 {} 内核，正在下载最新版本", family.label),
        );
        let routes = self.download_routes();
        if let StageOutcome::Staged(staged) =
            family.stage_latest(&self.store.root, None, &routes).await?
        {
            let installed = staged.commit(&self.store.root)?;
            append(
                &self.logs,
                format!("[客户端] 已下载 {} 内核 {}", family.label, installed.tag),
            );
        }
        Ok(())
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
    async fn check_core(&self, choice: &CoreChoice, profile: bool) -> Result<()> {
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
                && String::from_utf8_lossy(&output.stdout)
                    .contains(choice.version().trim_start_matches('v')),
            "内核程序无法运行或版本不符"
        );
        if profile && self.running() {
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
    pub(super) async fn restart_core(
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
    async fn switch_core(&mut self, engine: CoreEngine, selection: Selection) -> Result<()> {
        self.settings.require_mutable()?;
        let family = engine.family();
        let label = family.label;
        let root = self.store.root.clone();
        let before = self.core_choice_for(engine);
        let next = CoreChoice::resolve(engine, &root, &self.resources, &selection);
        if next.sha256() == before.sha256() {
            family.save_selection(&root, &selection)?;
            self.invalidate_views();
            return Ok(());
        }
        let (old, new) = (before.version().to_owned(), next.version().to_owned());
        let active = self.effective_core_engine() == engine;
        self.check_core(&next, active)
            .await
            .with_context(|| format!("{label} {new} 无法使用，已保留 {old}"))?;
        let previous = if active {
            self.restart_state().await?
        } else {
            None
        };
        let tun = active && self.settings.proxy_mode == ProxyMode::Tun
            || previous.as_ref().is_some_and(|state| state.tun);
        // Consent comes first: a cancelled prompt leaves everything as it was.
        let replaced = tun && self.authorize_running(next, previous.as_ref()).await?;
        let saved = family.selection(&root);
        family.save_selection(&root, &selection)?;
        if let Some(previous) = previous
            && let Err(error) = self.restart_core(&previous, tun, replaced).await
        {
            let rollback = async {
                family.save_selection(&root, &saved)?;
                let replaced = tun && Self::authorize_core(before).await?;
                self.restart_core(&previous, tun, replaced).await
            }
            .await;
            self.invalidate_views();
            return Err(match rollback {
                Ok(()) => error.context(format!("{label} {new} 启动失败，已恢复 {old}")),
                Err(rollback) => error.context(format!(
                    "{label} {new} 启动失败，恢复 {old} 也失败：{rollback:#}"
                )),
            });
        }
        append(
            &self.logs,
            format!("[客户端] {label} 内核已从 {old} 切换至 {new}"),
        );
        self.invalidate_views();
        Ok(())
    }

    /// Run the profile with the other core. The caller has already saved the
    /// setting that made `engine` the effective one.
    pub(super) async fn engine_changed(&mut self) -> Result<()> {
        let engine = self.effective_core_engine();
        self.ensure_core_available(engine).await?;
        let previous = self.restart_state().await?;
        let tun = self.settings.proxy_mode == ProxyMode::Tun
            || previous.as_ref().is_some_and(|state| state.tun);
        let replaced = tun
            && self
                .authorize_running(self.core_choice_for(engine), previous.as_ref())
                .await?;
        if let Some(previous) = previous {
            self.restart_core(&previous, tun, replaced).await?;
        }
        Ok(())
    }

    /// Prepare to run `engine` instead of the current one: it must be present,
    /// work here and accept the active profile before anything stops.
    pub(super) async fn prepare_engine(&self, engine: CoreEngine) -> Result<()> {
        self.ensure_core_available(engine).await?;
        self.check_core(&self.core_choice_for(engine), true).await
    }

    async fn core_request<T: serde::de::DeserializeOwned>(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        engine: CoreEngine,
        operation: CoreOperation,
    ) -> Result<Option<T>> {
        let Some(remote) = shared.lock().await.remote.clone() else {
            return Ok(None);
        };
        let value: Value = remote.request(operation.command(engine)).await?;
        let mut owner = shared.lock().await;
        owner.apply_meta(remote.request(ControlCommand::Meta).await?)?;
        serde_json::from_value(value)
            .map(Some)
            .context("内核操作结果无效")
    }

    fn download_routes(&self) -> Vec<crate::network::Route> {
        let port = self.running().then_some(self.settings.download_ports());
        crate::network::available_routes(port, "https")
    }

    pub async fn check_core_update_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
    ) -> Result<CheckOutcome> {
        Self::check_core_update_cancellable(shared, kind, None).await
    }

    pub(crate) async fn check_core_update_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<CheckOutcome> {
        if let Some(outcome) = Self::core_request(shared, kind, CoreOperation::Check).await? {
            return Ok(outcome);
        }
        let (root, bundled, routes) = {
            let engine = shared.lock().await;
            engine.require_core_changes(kind)?;
            (
                engine.store.root.clone(),
                bundled(kind, &engine.resources),
                engine.download_routes(),
            )
        };
        downloads::until_disconnected(
            kind.family().check_update(&root, bundled.as_ref(), &routes),
            &mut disconnected,
        )
        .await
    }

    /// Recent versions that can be added on this platform.
    pub async fn core_releases_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
    ) -> Result<Vec<CoreRelease>> {
        Self::core_releases_cancellable(shared, kind, None).await
    }

    pub(crate) async fn core_releases_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<Vec<CoreRelease>> {
        if let Some(releases) = Self::core_request(shared, kind, CoreOperation::Releases).await? {
            return Ok(releases);
        }
        let routes = {
            let engine = shared.lock().await;
            engine.require_core_changes(kind)?;
            engine.download_routes()
        };
        downloads::until_disconnected(kind.family().list_releases(&routes), &mut disconnected).await
    }

    /// Download the newest version and switch to it.
    pub async fn update_core_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
    ) -> Result<UpdateOutcome> {
        Self::download_core(shared, kind, None, None).await
    }

    /// Download one version. It only becomes active when the automatic choice
    /// picks it as the newest.
    pub async fn install_core_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
        version: String,
    ) -> Result<UpdateOutcome> {
        Self::download_core(shared, kind, Some(version), None).await
    }

    pub(crate) async fn download_core(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
        version: Option<String>,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<UpdateOutcome> {
        let operation = match &version {
            Some(version) => CoreOperation::Install(version.clone()),
            None => CoreOperation::Update,
        };
        if let Some(outcome) = Self::core_request(shared, kind, operation).await? {
            return Ok(outcome);
        }
        let family = kind.family();
        let label = family.label;
        let (mut job, root, bundled, routes) = {
            let engine = shared.lock().await;
            let job = engine.begin_core_change(kind)?;
            append(
                &engine.logs,
                match &version {
                    Some(version) => format!("[客户端] 开始下载 {label} 内核 {version}"),
                    None => format!("[客户端] 开始下载并更新最新 {label} 内核"),
                },
            );
            (
                job,
                engine.store.root.clone(),
                bundled(kind, &engine.resources),
                engine.download_routes(),
            )
        };
        let staged = job
            .download(
                async {
                    match &version {
                        Some(version) => {
                            family
                                .stage_version(&root, bundled.as_ref(), &routes, version)
                                .await
                        }
                        None => family.stage_latest(&root, bundled.as_ref(), &routes).await,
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
        engine.adopt_core(kind, *staged, version.is_none()).await
    }

    /// Add a downloaded version and switch to it when it was requested as an
    /// update or the automatic choice picks it.
    async fn adopt_core(
        &mut self,
        engine: CoreEngine,
        staged: cores::StagedCore,
        update: bool,
    ) -> Result<UpdateOutcome> {
        let root = self.store.root.clone();
        let family = engine.family();
        let label = family.label;
        let current = self.core_choice_for(engine);
        let first = current.sha256().is_none();
        let previous = current.version().to_owned();
        // The automatic choice would follow the new file by itself. Hold the
        // current core until the switch below has succeeded.
        let selection = family.selection(&root);
        let switching = !first && (update || selection == Selection::Auto);
        if switching {
            let pinned = match &current.download {
                Some(item) => Selection::Version(item.tag.clone()),
                None => Selection::Bundled,
            };
            family.save_selection(&root, &pinned)?;
        }
        let installed = match staged.commit(&root) {
            Ok(installed) => installed,
            Err(error) => {
                family.save_selection(&root, &selection)?;
                return Err(error);
            }
        };
        append(
            &self.logs,
            format!("[客户端] 已下载 {label} 内核 {}", installed.tag),
        );
        self.invalidate_views();
        if first {
            // There is no earlier core to stay on, so only keep a usable one.
            let active = self.effective_core_engine() == engine;
            if let Err(error) = self.check_core(&self.core_choice_for(engine), active).await {
                family.remove_version(&root, &installed.tag)?;
                return Err(error);
            }
        }
        if switching {
            // A failure keeps the pinned core: returning to the automatic
            // choice would select the version that has just failed.
            self.switch_core(engine, Selection::Auto)
                .await
                .with_context(|| {
                    format!(
                        "已下载 {label} {}，但未切换；当前固定使用 {previous}",
                        installed.tag
                    )
                })?;
        }
        Ok(UpdateOutcome::Installed {
            installed,
            previous_version: (!first).then_some(previous),
        })
    }

    pub async fn select_core_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
        selection: Selection,
    ) -> Result<()> {
        if Self::core_request::<Value>(shared, kind, CoreOperation::Select(selection.clone()))
            .await?
            .is_some()
        {
            return Ok(());
        }
        let mut engine = shared.lock().await;
        let _job = engine.begin_core_change(kind)?;
        if let Selection::Version(tag) = &selection {
            let family = kind.family();
            ensure!(
                family
                    .installed_versions(&engine.store.root)
                    .iter()
                    .any(|item| item.tag == *tag),
                "未下载 {} {tag}",
                family.label
            );
            family.require_supported(tag)?;
        }
        engine.switch_core(kind, selection).await
    }

    pub async fn remove_core_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        kind: CoreEngine,
        version: String,
    ) -> Result<()> {
        if Self::core_request::<Value>(shared, kind, CoreOperation::Remove(version.clone()))
            .await?
            .is_some()
        {
            return Ok(());
        }
        let mut engine = shared.lock().await;
        let _job = engine.begin_core_change(kind)?;
        let family = kind.family();
        let label = family.label;
        let tag = family.canonical_tag(&version).context("内核版本号无效")?;
        // Any version may go while the other core runs the proxy.
        ensure!(
            engine.effective_core_engine() != kind
                || engine
                    .core_choice_for(kind)
                    .download
                    .is_none_or(|item| item.tag != tag),
            "{label} {tag} 正在使用，请先切换到其他版本"
        );
        let root = &engine.store.root;
        family.remove_version(root, &tag)?;
        if family.selection(root) == Selection::Version(tag.clone()) {
            family.save_selection(root, &Selection::Auto)?;
        }
        append(&engine.logs, format!("[客户端] 已删除 {label} 内核 {tag}"));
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

    fn staged(tag: &str, reports: &str) -> cores::StagedCore {
        staged_for(CoreEngine::Mihomo, tag, reports)
    }

    fn staged_for(kind: CoreEngine, tag: &str, reports: &str) -> cores::StagedCore {
        use std::io::Write;
        let text = script(reports);
        let mut extracted = tempfile::NamedTempFile::new().unwrap();
        extracted.write_all(text.as_bytes()).unwrap();
        extracted
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o755))
            .unwrap();
        cores::StagedCore {
            family: kind.family(),
            extracted,
            record: InstalledCore {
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
        let status = shared.lock().await.core_status(CoreEngine::Mihomo);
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
            .adopt_core(CoreEngine::Mihomo, staged("v1.19.33", "v1.19.33"), false)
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
            .adopt_core(CoreEngine::Mihomo, staged("v1.19.36", "v1.19.36"), false)
            .await
            .unwrap();
        assert_eq!(
            current(&shared).await,
            (Selection::Auto, "v1.19.36".to_owned())
        );
        let error = Engine::remove_core_shared(&shared, CoreEngine::Mihomo, "v1.19.36".into())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("正在使用"), "{error:#}");

        let pinned = Selection::Version("v1.19.33".into());
        Engine::select_core_shared(&shared, CoreEngine::Mihomo, pinned.clone())
            .await
            .unwrap();
        assert_eq!(current(&shared).await, (pinned, "v1.19.33".to_owned()));
        // Adding a version while another one is pinned changes nothing else.
        shared
            .lock()
            .await
            .adopt_core(CoreEngine::Mihomo, staged("v1.19.37", "v1.19.37"), false)
            .await
            .unwrap();
        assert_eq!(current(&shared).await.1, "v1.19.33");
        Engine::remove_core_shared(&shared, CoreEngine::Mihomo, "1.19.36".into())
            .await
            .unwrap();
        Engine::select_core_shared(&shared, CoreEngine::Mihomo, Selection::Bundled)
            .await
            .unwrap();
        assert_eq!(
            current(&shared).await,
            (Selection::Bundled, "v1.19.35".to_owned())
        );
        for missing in ["v1.19.36", "v1.19.40"] {
            let error = Engine::select_core_shared(
                &shared,
                CoreEngine::Mihomo,
                Selection::Version(missing.to_owned()),
            )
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
            .adopt_core(CoreEngine::Mihomo, staged("v1.19.36", "v1.0.0"), true)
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
            Engine::select_core_shared(&shared, CoreEngine::Mihomo, Selection::Auto)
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
        let job = shared
            .lock()
            .await
            .begin_core_change(CoreEngine::Mihomo)
            .unwrap();
        for error in [
            Engine::select_core_shared(&shared, CoreEngine::Mihomo, Selection::Bundled)
                .await
                .unwrap_err(),
            Engine::remove_core_shared(&shared, CoreEngine::Mihomo, "v1.19.36".into())
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error.to_string(), "Mihomo 内核正在更新，请稍候");
        }
        drop(job);
        Engine::select_core_shared(&shared, CoreEngine::Mihomo, Selection::Bundled)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn oxidepath_runs_only_during_its_preview_and_its_versions_stay_separate() {
        const KIND: CoreEngine = CoreEngine::Oxidepath;
        let root = tempfile::tempdir().unwrap();
        let shared = engine(root.path());
        let refused = Engine::select_core_shared(&shared, KIND, Selection::Bundled)
            .await
            .unwrap_err();
        assert_eq!(refused.to_string(), OXIDEPATH_PREVIEW_REQUIRED);
        let with = |engine: &Engine, core_engine| crate::config::Settings {
            core_engine,
            ..engine.settings.clone()
        };
        {
            let mut engine = shared.lock().await;
            let settings = with(&engine, KIND);
            assert!(engine.save_settings(settings).await.is_err());

            std::fs::write(
                engine.store.root.join("merge.yaml"),
                "# COR: PREVIEW oxidepath\n",
            )
            .unwrap();
            engine.settings.global_override_enabled = true;
            for tag in ["v0.1.0-alpha.14", "v0.1.0-alpha.15"] {
                engine
                    .adopt_core(KIND, staged_for(KIND, tag, tag), false)
                    .await
                    .unwrap();
            }
            let settings = with(&engine, KIND);
            engine.save_settings(settings).await.unwrap();
            assert_eq!(engine.core_choice().version(), "v0.1.0-alpha.15");
        }
        assert_eq!(current(&shared).await.1, "v1.19.35");
        let error = Engine::remove_core_shared(&shared, KIND, "v0.1.0-alpha.15".into())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("正在使用"), "{error:#}");

        // The idle core gives up any version, including the chosen one.
        let pinned = Selection::Version("v0.1.0-alpha.15".into());
        Engine::select_core_shared(&shared, KIND, pinned)
            .await
            .unwrap();
        {
            let mut engine = shared.lock().await;
            let settings = with(&engine, CoreEngine::Mihomo);
            engine.save_settings(settings).await.unwrap();
        }
        Engine::remove_core_shared(&shared, KIND, "v0.1.0-alpha.15".into())
            .await
            .unwrap();
        let mut engine = shared.lock().await;
        let status = engine.core_status(KIND);
        assert_eq!(status.selection, Selection::Auto);
        assert_eq!(status.current_version(), Some("v0.1.0-alpha.14"));

        // Ending the preview returns to Mihomo and leaves other settings editable.
        let settings = with(&engine, KIND);
        engine.save_settings(settings).await.unwrap();
        std::fs::write(engine.store.root.join("merge.yaml"), "").unwrap();
        assert_eq!(engine.effective_core_engine(), CoreEngine::Mihomo);
        let settings = crate::config::Settings {
            tray_speed: !engine.settings.tray_speed,
            ..engine.settings.clone()
        };
        engine.save_settings(settings).await.unwrap();
    }
}
