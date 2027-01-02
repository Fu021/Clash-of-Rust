mod control;
pub mod cores;
pub(crate) mod downloads;
mod recovery;
mod startup;
#[cfg(test)]
pub(crate) mod test_support;
use crate::control::Command as ControlCommand;
use crate::{
    api::{Api, ConfigStatus, ConnectionStats, Proxies},
    assets::{self, GeoManifest},
    config::{
        Profile, RuleOverrides, Settings, Store, atomic_write,
        documents::{ApplyStage, Recovery},
        overrides, parse_profile, read_profile, read_runtime_config, runtime_config, source_view,
    },
    platform,
};
use anyhow::{Context, Result, bail, ensure};
use clash_client_core::runtime::diagnostics::{self, stream};
use futures_util::StreamExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs::File,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    task::JoinHandle,
};

pub use crate::proxy::ProxyMode;
use clash_client_core::runtime::logging::{
    LOG_FRAME_LIMIT, LogFrames, append, read_core_logs_observing,
};
pub use clash_client_core::runtime::logging::{LOG_LIMIT, LogBuffer};

static SOURCE_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

const OXIDEPATH_PREVIEW_REQUIRED: &str =
    "请先在全局覆写首行添加 # COR: PREVIEW oxidepath 并启用全局覆写";
const PROTECTION_NEEDS_MIHOMO: &str = "Claude 保护需要 Mihomo 内核，请先停用 Oxidepath";

fn protection_pauses_network(settings: &Settings) -> bool {
    settings.claude_protection.is_some()
}

fn needs_direct_listener(settings: &Settings) -> bool {
    !protection_pauses_network(settings)
}

fn startup_config_ready(config: &Value, mixed_port: u16) -> bool {
    config["mixed-port"].as_u64() == Some(u64::from(mixed_port))
        && config["tun"]["enable"].as_bool() == Some(false)
        && config["tun"]["auto-route"].as_bool() == Some(true)
        && config["tun"]["auto-detect-interface"].as_bool() == Some(true)
}

fn startup_hint(line: &str) -> Option<&'static str> {
    let line = line.to_ascii_lowercase();
    if line.contains("address already in use")
        || line.contains("only one usage of each socket address")
    {
        Some("监听地址已被占用，请检查端口设置")
    } else if line.contains("permission denied") || line.contains("access is denied") {
        Some("内核访问被拒绝，请检查权限")
    } else {
        None
    }
}

fn is_known_launcher_error(line: &str) -> bool {
    [
        "无法安全打开安装目录 ",
        "无法安全打开安装文件 ",
        "无法安全打开安装路径 ",
        "无法安全打开安装文件:",
        "安装路径 ",
        "安装文件必须由 root 所有",
        "安装文件类型或硬链接数量无效",
        "内核启动器不能以 root 运行",
        "请使用 DEB 安装的内核启动器",
        "旧内核权限尚未迁移，请重新授权 TUN",
        "无法读取启动器网络权限",
        "无法设置可继承的网络权限",
        "无法清理 ambient 权限",
        "无法继承 TUN 网络权限",
        "无法启动已安装的 mihomo 内核",
    ]
    .iter()
    .any(|prefix| line.starts_with(prefix))
}

#[cfg(target_os = "macos")]
fn mac_port_probe(port: u16) -> std::io::Result<tokio::net::TcpListener> {
    // Match Go's listener behavior. A graceful core shutdown can leave API
    // connections in TIME_WAIT; these do not prevent mihomo from rebinding.
    // Listen as well as bind so an active listener still fails the probe.
    let listener = platform::macos::tun::probe_port(port)?;
    listener.set_nonblocking(true)?;
    tokio::net::TcpListener::from_std(listener)
}

#[cfg(target_os = "macos")]
async fn wait_for_mac_port(
    port: u16,
    logs: &LogBuffer,
    shutdown_grace: Duration,
) -> std::io::Result<()> {
    wait_for_mac_port_state(
        port,
        logs,
        shutdown_grace,
        Duration::from_secs(60),
        || mac_port_probe(port).map(drop),
        || async move {
            tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .map(drop)
        },
    )
    .await
}

#[cfg(target_os = "macos")]
async fn wait_for_mac_port_state<B, C, F>(
    port: u16,
    logs: &LogBuffer,
    shutdown_grace: Duration,
    release_timeout: Duration,
    mut bind: B,
    mut connect: C,
) -> std::io::Result<()>
where
    B: FnMut() -> std::io::Result<()>,
    C: FnMut() -> F,
    F: std::future::Future<Output = std::io::Result<()>>,
{
    // A prior TUN core can leave root-owned TIME_WAIT sockets after it exits.
    // Darwin denies reuse by the new ordinary-user core until those expire.
    // Ordinary starts reject listeners immediately. Update handoffs allow only
    // the short explicit shutdown grace; never stop the listener's owner.
    let started = tokio::time::Instant::now();
    let deadline = started + release_timeout;
    let shutdown_deadline = started + shutdown_grace;
    let mut reported = false;
    let mut observed_listener = false;
    loop {
        let error = match bind() {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        if error.kind() != std::io::ErrorKind::AddrInUse {
            return Err(error);
        }
        let busy = |detail: &str| {
            std::io::Error::new(
                error.kind(),
                format!(
                    "{error}（TCP 探测：{detail}；已等待 {:.1} 秒）",
                    started.elapsed().as_secs_f32()
                ),
            )
        };
        let connection = tokio::time::timeout(Duration::from_millis(200), connect()).await;
        match &connection {
            Ok(Ok(())) => {
                observed_listener = true;
                if tokio::time::Instant::now() >= shutdown_deadline {
                    return Err(busy("仍可建立连接"));
                }
            }
            Ok(Err(refused)) if refused.kind() == std::io::ErrorKind::ConnectionRefused => {
                observed_listener = false;
            }
            // An unsuccessful connect does not establish a live listener.
            // Keep the bind check authoritative and the shutdown grace bounded
            // even if a previously observed listener's backlog becomes full.
            _ if observed_listener && tokio::time::Instant::now() >= shutdown_deadline => {
                return Err(busy("监听曾可连接，退出交接期限已到"));
            }
            _ => {}
        }
        if tokio::time::Instant::now() >= deadline {
            let detail = match connection {
                Ok(Err(error)) => error.to_string(),
                Err(_) => "连接超时".into(),
                Ok(Ok(())) => "仍可建立连接".into(),
            };
            return Err(busy(&detail));
        }
        if !reported {
            append(
                logs,
                format!("[客户端] 等待端口 {port} 的退出交接或连接状态释放"),
            );
            reported = true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn capture_output(mut reader: impl AsyncRead + Unpin) -> std::io::Result<Vec<u8>> {
    let mut captured = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let count = reader.read(&mut chunk).await?;
        if count == 0 {
            return Ok(captured);
        }
        let keep = count.min(LOG_FRAME_LIMIT - captured.len());
        captured.extend_from_slice(&chunk[..keep]);
    }
}

pub use clash_client_core::runtime::snapshot::{Scope, Snapshot};

// Share the root's invalidation on configuration changes, recovery and core restart.
// A short lifetime also bounds staleness after edits outside the application.
struct HeaderRoot {
    name: String,
    manual_path: Option<(Instant, Vec<String>)>,
}

pub struct Engine {
    pub store: Store,
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub api: Api,
    pub geo_manifest: GeoManifest,
    geo_updates: downloads::UpdateGate,
    mihomo_updates: downloads::UpdateGate,
    oxidepath_updates: downloads::UpdateGate,
    app_updates: downloads::UpdateGate,
    subscription_updates: downloads::UpdateGate,
    unreachable_recovery: downloads::UpdateGate,
    subscription_failure: Option<clash_client_core::subscription::UpdateFailure>,
    subscription_failure_revision: u64,
    resources: PathBuf,
    child: Option<Child>,
    launched_at: Option<String>,
    #[cfg(windows)]
    windows_tun: bool,
    #[cfg(target_os = "macos")]
    mac_tun: Option<platform::macos::tun::Session>,
    #[cfg(target_os = "macos")]
    retained_startup_proxy: bool,
    #[cfg(target_os = "macos")]
    mac_dns_error: Option<String>,
    logs: LogBuffer,
    readers: Vec<JoinHandle<()>>,
    log_pump: Option<JoinHandle<()>>,
    last_totals: Option<(Instant, u64, u64)>,
    version: String,
    node_root: Mutex<Option<HeaderRoot>>,
    rule_shortcut_cache: Option<([u8; 32], crate::rule_manager::ShortcutStatus)>,
    protection_guard: Option<crate::claude_check::guard::Guard>,
    // Held for the entire application lifetime; prevents two clients racing on recovery.
    _instance_lock: Option<File>,
    remote: Option<crate::control::Remote>,
    remote_running: bool,
    pub(crate) control_server: Option<crate::control::Server>,
    external_logs_until: Option<Instant>,
    pub(crate) view_revision: u64,
    network_monitor: crate::control::network::Monitor,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct RestartState {
    mode: String,
    tun: bool,
    system_proxy: bool,
    selectors: Vec<(String, String)>,
}

impl Engine {
    #[cfg(target_os = "linux")]
    /// The packaged core that the TUN authorization covers.
    pub fn bundled_core(&self) -> Result<PathBuf> {
        assets::core_path(&self.resources)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn resource_directory(&self) -> &std::path::Path {
        &self.resources
    }

    pub fn new(store: Store) -> Result<Self> {
        Self::with_resources(store, assets::discover()?)
    }

    pub fn with_resources(store: Store, resources: PathBuf) -> Result<Self> {
        if let Some(engine) = Self::attach(&store, &resources)? {
            return Ok(engine);
        }
        let instance = match store.instance_lock() {
            Ok(instance) => instance,
            Err(error) => {
                // The other owner may still be seeding resources before its
                // endpoint is published. Attach without recovering its journals.
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    if let Some(engine) = Self::attach(&store, &resources)? {
                        return Ok(engine);
                    }
                    if let Ok(instance) = store.instance_lock() {
                        break instance;
                    }
                    if Instant::now() >= deadline {
                        return Err(error);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        };
        crate::profile_transaction::recover(&store.root)?;
        let settings = store.load_settings();
        let allow_geo_upgrade = settings
            .as_ref()
            .is_ok_and(|settings| settings.claude_protection.is_none());
        let geo_manifest = assets::seed(&resources, &store.runtime(), allow_geo_upgrade)?;
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        #[cfg(target_os = "macos")]
        let keep_proxy = settings.as_ref().is_ok_and(|settings| {
            settings.proxy_mode == ProxyMode::System
                && platform::is_owned_at_port(
                    &store.root.join("system-proxy.json"),
                    settings.mixed_port,
                )
                .unwrap_or(false)
        });
        #[cfg(not(target_os = "macos"))]
        let keep_proxy = false;
        match if keep_proxy {
            append(
                &logs,
                "[客户端] 继续使用上次运行的系统代理，保留原设置恢复记录",
            );
            Ok(false)
        } else {
            platform::restore(&store.root.join("system-proxy.json"))
        } {
            Ok(true) => append(&logs, "[客户端] 已恢复上次运行遗留的系统代理"),
            Ok(false) => {}
            Err(e) => append(&logs, format!("[客户端] 代理恢复失败：{e}")),
        }
        let mut settings = settings?;
        #[cfg(target_os = "macos")]
        platform::macos::service::recover_startup_protection_dns()
            .context("恢复上次运行的系统 DNS 失败")?;
        let mut profiles = store.profiles()?;
        if let Some(active) = settings.active_profile.as_deref() {
            ensure!(
                profiles.iter().any(|profile| profile.id == active),
                "当前订阅已丢失"
            );
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(protection) = &mut settings.claude_protection {
                let protection = Arc::make_mut(protection);
                protection.system_dns = platform::macos::dns::system_servers()?;
                let tailscale = platform::macos::dns::split_servers()?;
                protection.split_dns = tailscale.split_dns;
                protection.tailscale_dns_interface = tailscale.interface;
                protection.mac_dns_port = Some(platform::macos::dns::available_port()?);
                store.save_settings(&settings)?;
            }
        }
        if profiles.is_empty() {
            let raw = read_profile(&resources.join("default.yaml"))
                .context("默认配置缺失，请重新安装")?;
            parse_profile(&raw)?;
            let id = uuid::Uuid::new_v4().to_string();
            atomic_write(&store.profile_path(&id)?, raw.as_bytes())?;
            profiles.push(Profile {
                builtin: true,
                id: id.clone(),
                name: "默认直连".into(),
                source: resources.join("default.yaml").display().to_string(),
                updated: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
                usage: None,
            });
            store.save_profiles(&profiles)?;
            settings.active_profile = Some(id);
            store.save_settings(&settings)?;
        } else {
            profiles = store.migrate_profiles()?;
            if let Some(active) = settings.active_profile.as_deref() {
                ensure!(
                    profiles.iter().any(|profile| profile.id == active),
                    "当前订阅已丢失"
                );
            }
        }
        for family in [
            &clash_client_core::cores::MIHOMO,
            &clash_client_core::cores::OXIDEPATH,
        ] {
            if let Err(error) = family.migrate_single_core(&store.root) {
                append(
                    &logs,
                    format!("[客户端] 无法整理原有的 {} 内核：{error:#}", family.label),
                );
            }
        }
        let api = Api::new(&settings)?;
        Ok(Self {
            store,
            settings,
            profiles,
            api,
            resources,
            geo_manifest,
            geo_updates: Default::default(),
            mihomo_updates: Default::default(),
            oxidepath_updates: Default::default(),
            app_updates: Default::default(),
            subscription_updates: Default::default(),
            unreachable_recovery: Default::default(),
            subscription_failure: None,
            subscription_failure_revision: 0,
            child: None,
            launched_at: None,
            #[cfg(windows)]
            windows_tun: false,
            #[cfg(target_os = "macos")]
            mac_tun: None,
            #[cfg(target_os = "macos")]
            retained_startup_proxy: keep_proxy,
            #[cfg(target_os = "macos")]
            mac_dns_error: None,
            logs,
            readers: vec![],
            log_pump: None,
            last_totals: None,
            version: String::new(),
            node_root: Mutex::new(None),
            rule_shortcut_cache: None,
            protection_guard: None,
            _instance_lock: Some(instance),
            remote: None,
            remote_running: false,
            control_server: None,
            external_logs_until: None,
            view_revision: 0,
            network_monitor: Default::default(),
        })
    }

    pub fn running(&self) -> bool {
        if self.is_remote() {
            self.remote_running
        } else {
            self.child.is_some()
        }
    }
    fn journal(&self) -> PathBuf {
        self.store.root.join("system-proxy.json")
    }
    pub fn oxidepath_preview_enabled(&self) -> bool {
        crate::config::oxidepath_preview_enabled(&self.settings, Some(&self.store.root))
    }

    pub fn effective_core_engine(&self) -> crate::config::CoreEngine {
        crate::config::effective_core_engine(&self.settings, Some(&self.store.root))
    }

    fn core(&self) -> Result<PathBuf> {
        self.core_choice().path()
    }

    fn command(&self) -> Result<Command> {
        #[cfg(windows)]
        if self.windows_tun {
            return platform::windows_service::command();
        }
        #[cfg(target_os = "macos")]
        if let Some(session) = &self.mac_tun {
            let mut command =
                session.command(self.settings.controller_port, self.settings.mixed_port)?;
            command.kill_on_drop(true);
            return Ok(command);
        }
        #[cfg(target_os = "linux")]
        let core = match self.authorized_launcher()? {
            Some(launcher) => launcher.to_owned(),
            None => self.core()?,
        };
        #[cfg(not(target_os = "linux"))]
        let core = self.core()?;
        let executable = &core;
        #[cfg(target_os = "macos")]
        let mut command = {
            // Locate the driver alongside these resources, not alongside an
            // integration test executable (which may have a same-named harness).
            let parent = self.resources.parent().context("无法定位内核启动器")?;
            let launcher = if parent.file_name() == Some(std::ffi::OsStr::new("Resources"))
                && parent.parent().and_then(|path| path.file_name())
                    == Some(std::ffi::OsStr::new("Contents"))
            {
                parent.parent().unwrap().join("MacOS/clash-tun-launcher")
            } else {
                parent.join("clash-tun-launcher")
            };
            if launcher.is_file() {
                let mut command = Command::new(launcher);
                command.arg("--macos-user-core").arg(&core);
                command
            } else {
                Command::new(executable)
            }
        };
        #[cfg(not(target_os = "macos"))]
        let mut command = Command::new(executable);
        command.kill_on_drop(!cfg!(target_os = "macos"));
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        Ok(command)
    }
    /// The fixed launcher runs the administrator-owned core with network
    /// permissions, so it is only used while that copy is the selected core.
    #[cfg(target_os = "linux")]
    fn authorized_launcher(&self) -> Result<Option<&'static std::path::Path>> {
        let Some(launcher) = platform::core_launcher(&assets::core_path(&self.resources)?) else {
            return Ok(None);
        };
        let choice = self.core_choice();
        if !choice.needs_authorization() {
            return Ok(Some(launcher));
        }
        // An application upgrade can select a newer bundled core. Keep a saved
        // TUN working on the authorized copy until the user turns it on again.
        let keep_tun = (self.settings.proxy_mode == ProxyMode::Tun
            || self.settings.claude_protection.is_some())
            && platform::tun_service_installed();
        if keep_tun {
            append(
                &self.logs,
                format!(
                    "[客户端] TUN 继续使用已授权的内核，重新开启 TUN 并授权后换用 {}",
                    choice.version()
                ),
            );
        }
        Ok(keep_tun.then_some(launcher))
    }
    async fn validate(&self, payload: &str) -> Result<()> {
        self.validate_in(payload, &self.store.runtime()).await
    }

    async fn validate_in(&self, payload: &str, directory: &std::path::Path) -> Result<()> {
        self.validate_candidate(payload, directory, self.settings.global_override_enabled)
            .await
    }

    async fn validate_candidate(
        &self,
        payload: &str,
        directory: &std::path::Path,
        private: bool,
    ) -> Result<()> {
        self.validate_with(&self.core()?, payload, directory, private)
            .await
    }

    async fn validate_with(
        &self,
        core: &std::path::Path,
        payload: &str,
        directory: &std::path::Path,
        private: bool,
    ) -> Result<()> {
        use std::io::Write;

        let mut candidate = tempfile::Builder::new()
            .prefix(".candidate-")
            .suffix(".yaml")
            .tempfile()?;
        candidate.write_all(payload.as_bytes())?;
        // Configuration checks do not create TUN interfaces. Keep them away
        // from privilege launchers on every platform, including root CLI use.
        let mut command = Command::new(core);
        command.kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let mut child = command
            .arg("-t")
            .arg("-d")
            .arg(directory)
            .arg("-f")
            .arg(candidate.path())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .with_context(|| format!("无法启动内核校验程序：{}", self.resources.display()))?;
        let stdout = child.stdout.take().context("无法读取校验输出")?;
        let stderr = child.stderr.take().context("无法读取校验错误输出")?;
        let (status, stdout, stderr) = tokio::time::timeout(Duration::from_secs(30), async {
            tokio::try_join!(child.wait(), capture_output(stdout), capture_output(stderr))
        })
        .await
        .context("内核配置校验超时")??;
        if !status.success() {
            ensure!(!private, "内核拒绝全局覆写，请检查规则和规则集配置");
            let error = format!(
                "{}\n{}",
                String::from_utf8_lossy(&stdout),
                String::from_utf8_lossy(&stderr)
            )
            .replace(&self.settings.secret, "[密钥]");
            // Keep separate records so a fatal line after startup information
            // is not lost to the per-record log limit. Return a bounded tail
            // directly to callers, including a CLI with no log page.
            for line in error.lines().filter(|line| !line.trim().is_empty()) {
                append(&self.logs, format!("[配置校验] {line}"));
            }
            let detail = validation_error_detail(&error);
            bail!("mihomo 配置校验失败（{status}）：\n{detail}");
        }
        Ok(())
    }
    async fn healthy(&self) -> Result<String> {
        let version: Value = self.api.get("version").await?;
        Ok(version["version"].as_str().unwrap_or("未知").to_owned())
    }
    pub async fn start(&mut self) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Start).await?;
            return Ok(());
        }
        let mut trace = startup::Trace::new(&self.settings, false);
        let result = self.start_local(&mut trace).await;
        self.finish_startup(trace, &result).await;
        result
    }

    async fn finish_startup(&mut self, trace: startup::Trace, result: &Result<()>) {
        if trace.finish(self.store.root.clone(), result).await.is_err() {
            append(&self.logs, "[客户端] 无法保存内核启动诊断记录");
        }
    }

    async fn start_local(&mut self, trace: &mut startup::Trace) -> Result<()> {
        if self.effective_core_engine() == crate::config::CoreEngine::Oxidepath {
            ensure!(
                self.settings.claude_protection.is_none(),
                PROTECTION_NEEDS_MIHOMO
            );
            trace.stage("prepare_oxidepath_core");
            self.ensure_core_available(crate::config::CoreEngine::Oxidepath)
                .await?;
        }
        #[cfg(windows)]
        if !self.running()
            && (self.settings.proxy_mode == ProxyMode::Tun
                || self.settings.claude_protection.is_some())
        {
            trace.stage("prepare_network_helper");
            let interactive = !std::env::args_os().any(|arg| arg == "--background");
            self.ensure_windows_service(interactive).await?;
            self.windows_tun = true;
        }

        let result = self.start_core(trace).await;
        #[cfg(target_os = "macos")]
        if std::mem::take(&mut self.retained_startup_proxy) {
            return result.map_err(|error| {
                let restored = platform::restore(&self.journal()).map(drop);
                trace.cleanup(&restored);
                match restored {
                    Ok(()) => error,
                    Err(restore) => {
                        error.context(format!("启动失败后恢复系统代理也失败：{restore:#}"))
                    }
                }
            });
        }
        result
    }

    async fn start_core(&mut self, trace: &mut startup::Trace) -> Result<()> {
        if self.running() {
            bail!("内核已启动");
        }
        trace.stage("inspect_host_network");
        let routes = tokio::task::spawn_blocking(platform::network::recovery_snapshot)
            .await?
            .ok();
        self.network_monitor.seed(routes);
        #[cfg(target_os = "macos")]
        if self
            .mac_tun
            .as_ref()
            .is_some_and(|session| !session.is_available())
        {
            self.mac_tun = None;
        }
        trace.stage("reserve_controller_port");
        let controller = crate::config::reserve_controller(
            self.settings.controller_port,
            self.settings.mixed_port,
        )?;
        let port = controller.local_addr()?.port();
        if port != self.settings.controller_port {
            let mut settings = self.settings.clone();
            settings.controller_port = port;
            let api = self.api.reconfigured(&settings)?;
            self.store.save_settings(&settings)?;
            self.settings = settings;
            self.api = api;
            self.view_revision = self.view_revision.wrapping_add(1);
            append(&self.logs, "[客户端] 已自动分配可用的内核控制端口");
        }
        trace.stage("reserve_direct_port");
        let direct = if !needs_direct_listener(&self.settings) {
            None
        } else {
            Some(
                crate::config::reserve_controller(
                    self.settings.direct_download_port,
                    self.settings.mixed_port,
                )
                .context("无法分配直连下载端口")?,
            )
        };
        if let Some(direct) = &direct {
            let direct_port = direct.local_addr()?.port();
            if direct_port != self.settings.direct_download_port {
                let mut settings = self.settings.clone();
                settings.direct_download_port = direct_port;
                self.store.save_settings(&settings)?;
                self.settings = settings;
            }
        }
        trace.stage("probe_mixed_port");
        {
            let port = self.settings.mixed_port;
            #[cfg(target_os = "macos")]
            if self.mac_tun.is_none() {
                // Old updater versions can relaunch before their parent-watch
                // helper finishes its bounded 2s core shutdown. Give that
                // handoff 3s; ordinary starts still reject listeners at once.
                let grace = if std::env::args_os().any(|arg| arg == "--update-result") {
                    Duration::from_secs(3)
                } else {
                    Duration::ZERO
                };
                wait_for_mac_port(port, &self.logs, grace)
                    .await
                    .with_context(|| format!("无法绑定端口 {port}，请检查占用或系统端口限制"))?;
            }
            #[cfg(not(target_os = "macos"))]
            let _listener = std::net::TcpListener::bind(("127.0.0.1", port))
                .with_context(|| format!("无法绑定端口 {port}，请检查占用或系统端口限制"))?;
        }
        trace.stage("generate_config");
        let id = self
            .settings
            .active_profile
            .as_ref()
            .context("请先导入并选择一个订阅配置")?;
        let raw = read_profile(&self.store.profile_path(id)?)?;
        let payload = self.profile_payload(&raw, &self.settings, id)?;
        drop(raw);
        trace.stage("validate_config");
        self.validate(&payload).await?;
        trace.stage("write_config");
        let path = self.store.runtime().join("config.yaml");
        atomic_write(&path, payload.as_bytes())?;
        self.node_root.lock().expect("header route lock").take();
        drop(payload);
        drop(controller);
        drop(direct);
        trace.stage("launch_core");
        diagnostics::core_event("start_requested", "engine.start", json!({}));
        let mut child = self
            .command()?
            .arg("-d")
            .arg(self.store.runtime())
            .arg("-f")
            .arg(path)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .with_context(|| format!("无法启动内核程序：{}", self.resources.display()))?;
        if let Some(pid) = child.id() {
            diagnostics::core_started(pid, "engine.start");
        }
        let startup_exit_detail: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        if let Some(stdout) = child.stdout.take() {
            let logs = self.logs.clone();
            let slot = Arc::downgrade(&startup_exit_detail);
            self.readers.push(tokio::spawn(read_core_logs_observing(
                stdout,
                logs,
                move |line| {
                    let Some(slot) = slot.upgrade() else {
                        return false;
                    };
                    if let Some(hint) = startup_hint(line) {
                        if let Ok(mut guard) = slot.lock() {
                            guard.get_or_insert_with(|| hint.to_owned());
                        }
                        return false;
                    }
                    true
                },
            )));
        }
        if let Some(stderr) = child.stderr.take() {
            let logs = self.logs.clone();
            let mut capture = Some((startup_exit_detail.clone(), 8usize));
            self.readers.push(tokio::spawn(read_core_logs_observing(
                stderr,
                logs,
                move |line| {
                    let Some((slot, remaining)) = capture.as_mut() else {
                        return false;
                    };
                    let trimmed = line.trim();
                    if is_known_launcher_error(trimmed) {
                        if let Ok(mut guard) = slot.lock() {
                            *guard = Some(trimmed.to_owned());
                        }
                        capture = None;
                        return false;
                    }
                    if let Some(hint) = startup_hint(trimmed)
                        && let Ok(mut guard) = slot.lock()
                    {
                        guard.get_or_insert_with(|| hint.to_owned());
                    }
                    *remaining = remaining.saturating_sub(1);
                    if *remaining == 0 {
                        capture = None;
                        return false;
                    }
                    true
                },
            )));
        }
        self.launched_at = Some(clash_client_core::support::timestamp());
        self.child = Some(child);
        trace.stage("check_controller");
        let mut failed_probe = "version";
        for _ in 0..30 {
            if let Some(status) = self.child.as_mut().unwrap().try_wait()? {
                trace.process_exit(status);
                self.child = None;
                for mut reader in self.readers.drain(..) {
                    if tokio::time::timeout(Duration::from_millis(200), &mut reader)
                        .await
                        .is_err()
                    {
                        reader.abort();
                    }
                }
                if let Some(detail) = startup_exit_detail
                    .lock()
                    .ok()
                    .and_then(|mut guard| guard.take())
                {
                    bail!("内核启动后退出（{status}）：{detail}");
                }
                bail!("内核启动后退出：{status}，请查看日志");
            }
            // mihomo starts its controller before applying rules and listeners.
            // A responsive /version alone does not mean the profile is ready.
            let mut probe = "version";
            let ready = async {
                let version = self.healthy().await?;
                probe = "configs";
                let config: Value = self.api.get("configs").await?;
                probe = "runtime_configuration";
                if !startup_config_ready(&config, self.settings.mixed_port) {
                    bail!("内核代理端口或 TUN 配置仍在初始化");
                }
                if needs_direct_listener(&self.settings) {
                    probe = "direct_listener";
                    tokio::net::TcpStream::connect((
                        "127.0.0.1",
                        self.settings.direct_download_port,
                    ))
                    .await
                    .context("内核直连下载端口仍在初始化")?;
                }
                Ok::<_, anyhow::Error>(version)
            };
            let result = tokio::time::timeout(Duration::from_millis(400), ready)
                .await
                .map_err(anyhow::Error::from)
                .and_then(|result| result);
            failed_probe = probe;
            trace.probe(probe, result.as_ref().err());
            if let Ok(version) = result {
                self.version = version;
                append(&self.logs, "[客户端] mihomo 已启动，控制接口可用");
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let cleanup = self.stop().await;
        trace.cleanup(&cleanup);
        let reason = match failed_probe {
            "configs" => "内核启动超时，无法读取运行配置",
            "runtime_configuration" => "内核启动超时，代理端口或 TUN 配置未就绪",
            "direct_listener" => "内核启动超时，直连下载端口未就绪",
            _ => "内核启动超时，控制接口未就绪",
        };
        cleanup.context(reason)?;
        bail!(reason);
    }

    /// Restore the saved network mode as part of starting the shared owner.
    pub async fn start_with_proxy_mode(&mut self) -> Result<()> {
        if self.is_remote() {
            return self.start().await;
        }
        let mut trace = startup::Trace::new(&self.settings, true);
        let result = self.start_saved_network(&mut trace).await;
        self.finish_startup(trace, &result).await;
        result
    }

    async fn start_saved_network(&mut self, trace: &mut startup::Trace) -> Result<()> {
        #[cfg(target_os = "macos")]
        let mut opened_mac_session = false;
        let started = async {
            #[cfg(target_os = "macos")]
            if !self.running()
                && (self.settings.proxy_mode == ProxyMode::Tun
                    || self.settings.claude_protection.is_some())
                && !self
                    .mac_tun
                    .as_ref()
                    .is_some_and(|session| session.is_available())
            {
                // The previous TUN core ran as root. On Darwin its closed
                // connections can keep an ordinary-user bind from succeeding.
                // Start with the same authorized identity that will own TUN.
                self.mac_tun = None;
                let interactive = !std::env::args_os().any(|arg| arg == "--background");
                self.mac_tun = Some(Self::open_mac_tun(interactive, Some(&mut *trace)).await?);
                opened_mac_session = true;
            }
            self.start_local(trace).await
        }
        .await;
        #[cfg(target_os = "macos")]
        let started = started.map_err(|error| {
            if opened_mac_session && !self.running() {
                self.mac_tun = None;
            }
            if std::mem::take(&mut self.retained_startup_proxy) {
                let restored = platform::restore(&self.journal()).map(drop);
                trace.cleanup(&restored);
                if let Err(restore) = restored {
                    return error.context(format!("启动失败后恢复系统代理也失败：{restore:#}"));
                }
            }
            error
        });
        started?;
        trace.stage("restore_network_mode");
        if let Err(error) = self.restore_proxy_mode().await {
            let stopped = self.stop().await;
            trace.cleanup(&stopped);
            #[cfg(target_os = "macos")]
            if stopped.is_ok() && opened_mac_session {
                self.mac_tun = None;
            }
            return Err(error.context(format!(
                "启动后恢复网络模式失败；停止内核：{}",
                stopped.err().map_or("成功".into(), |e| e.to_string())
            )));
        }
        Ok(())
    }

    pub async fn stop(&mut self) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Stop).await?;
            return Ok(());
        }
        self.geo_updates.cancel();
        self.mihomo_updates.cancel();
        self.oxidepath_updates.cancel();
        self.app_updates.cancel();
        self.subscription_updates.cancel();
        self.unreachable_recovery.cancel();
        platform::restore(&self.journal()).context("恢复系统代理失败，暂不停止内核以避免断网")?;
        self.stop_process().await
    }

    async fn stop_process(&mut self) -> Result<()> {
        self.protection_guard = None;
        #[cfg(target_os = "macos")]
        self.mac_protection_dns(false).await?;
        if self.running()
            && let Ok(config) = self.api.get::<Value>("configs").await
            && config["tun"]["enable"].as_bool() == Some(true)
        {
            self.tun(false).await.context("停止内核前关闭 TUN 失败")?;
        }
        self.external_logs_until = None;
        self.set_logs(false);
        if let Some(mut child) = self.child.take() {
            let pid = child.id();
            diagnostics::core_event("stop_requested", "engine.stop", json!({"pid":pid}));
            if child.try_wait()?.is_none() {
                #[cfg(target_os = "macos")]
                if let Some(pid) = child.id() {
                    unsafe {
                        libc::kill(pid as i32, libc::SIGTERM);
                    }
                }
                #[cfg(target_os = "macos")]
                if tokio::time::timeout(Duration::from_secs(3), child.wait())
                    .await
                    .is_err()
                {
                    child.kill().await?;
                }
                #[cfg(not(target_os = "macos"))]
                child.kill().await?;
            }
            let status = child.wait().await?;
            diagnostics::core_event(
                "stopped",
                "engine.stop",
                json!({"pid":pid,"code":status.code()}),
            );
            diagnostics::record_exit(
                json!({"kind":"requested","started_at":self.launched_at.take(),"code":status.code()}),
            );
            #[cfg(target_os = "macos")]
            if let Some(session) = &self.mac_tun {
                session.wait_idle()?;
            }
        }
        #[cfg(windows)]
        if self.windows_tun {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
            loop {
                if std::net::TcpListener::bind(("127.0.0.1", self.settings.controller_port)).is_ok()
                    && std::net::TcpListener::bind(("127.0.0.1", self.settings.mixed_port)).is_ok()
                {
                    break;
                }
                ensure!(
                    tokio::time::Instant::now() < deadline,
                    "服务内核退出后端口仍被占用，请稍后重试"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        for reader in self.readers.drain(..) {
            reader.abort();
        }
        self.last_totals = None;
        self.version.clear();
        append(&self.logs, "[客户端] 内核已停止");
        Ok(())
    }

    pub async fn save_ports(&mut self, mixed_port: u16) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Ports { mixed: mixed_port })
                .await?;
            return Ok(());
        }
        let controller = if mixed_port == self.settings.controller_port {
            Some(crate::config::reserve_controller(0, mixed_port)?)
        } else {
            None
        };
        let controller_port = match &controller {
            Some(listener) => listener.local_addr()?.port(),
            None => self.settings.controller_port,
        };
        drop(controller);
        self.save_settings(Settings {
            controller_port,
            mixed_port,
            ..self.settings.clone()
        })
        .await
    }

    fn profile_payload(&self, raw: &str, settings: &Settings, id: &str) -> Result<String> {
        let builtin = self.profiles.iter().any(|p| p.id == id && p.is_default());
        Self::stored_profile_payload(&self.store, raw, settings, id, builtin)
    }

    fn stored_profile_payload(
        store: &Store,
        raw: &str,
        settings: &Settings,
        id: &str,
        builtin: bool,
    ) -> Result<String> {
        let overrides =
            overrides::GlobalOverride::applied(store, settings.global_override_enabled, builtin)?;
        Self::profile_payload_with_override(store, raw, settings, id, builtin, overrides.as_ref())
    }

    fn profile_payload_with_override(
        store: &Store,
        raw: &str,
        settings: &Settings,
        id: &str,
        builtin: bool,
        overrides: Option<&overrides::GlobalOverride>,
    ) -> Result<String> {
        let payload = crate::config::runtime_config_with_override(
            raw,
            settings,
            settings.rule_profiles.get(id).map(AsRef::as_ref),
            builtin,
            overrides,
        )?;
        #[cfg(any(windows, target_os = "macos"))]
        {
            let mut config: yaml_serde::Mapping = yaml_serde::from_str(&payload)?;
            crate::config::ingress::provider_paths(&mut config, &store.runtime())?;
            Ok(yaml_serde::to_string(&config)?)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = store;
            Ok(payload)
        }
    }

    pub async fn subscription_source(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        request: source_view::Request,
        mut cancellation: Option<tokio::sync::watch::Receiver<bool>>,
    ) -> Result<source_view::Page> {
        use source_view::View;
        let (store, settings, builtin, applied, input, overrides) = {
            let engine = shared.lock().await;
            if let Some(remote) = engine.remote.clone() {
                drop(engine);
                let response = remote.request(ControlCommand::SubscriptionSource { request });
                return if let Some(cancellation) = &mut cancellation {
                    tokio::select! {
                        result = response => result,
                        _ = cancellation.wait_for(|cancelled| *cancelled) => {
                            bail!("源码请求已取消");
                        }
                    }
                } else {
                    response.await
                };
            }
            let profile = engine
                .profiles
                .iter()
                .find(|profile| profile.id == request.profile)
                .context("订阅不存在")?;
            let runtime = matches!(request.view, View::Runtime);
            let applied = runtime
                && engine.running()
                && engine.settings.active_profile.as_deref() == Some(&profile.id);
            let path = if applied {
                engine.store.runtime().join("config.yaml")
            } else {
                engine.store.profile_path(&request.profile)?
            };
            let input = source_view::Input::open(&path, applied)?;
            let store = engine.store.clone();
            let settings = engine.settings.clone();
            let builtin = profile.is_default();
            let overrides = overrides::GlobalOverride::applied(
                &store,
                !applied && runtime && settings.global_override_enabled,
                builtin,
            )?;
            (store, settings, builtin, applied, input, overrides)
        };
        let acquire = SOURCE_SLOT.acquire();
        let slot = if let Some(cancellation) = &mut cancellation {
            tokio::select! {
                biased;
                _ = cancellation.wait_for(|cancelled| *cancelled) => bail!("源码请求已取消"),
                slot = acquire => slot?,
            }
        } else {
            acquire.await?
        };
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let cancelled = || cancellation.as_ref().is_some_and(|flag| *flag.borrow());
            let large = input.is_large();
            let result = (|| {
                let source = input.read(cancelled)?;
                let source = source.as_str().context("已保存的 YAML 编码无效")?;
                let generated = if !applied && matches!(request.view, View::Runtime) {
                    ensure!(!cancelled(), "源码请求已取消");
                    Some(
                        Self::profile_payload_with_override(
                            &store,
                            source,
                            &settings,
                            &request.profile,
                            builtin,
                            overrides.as_ref(),
                        )
                        .map_err(|_| anyhow::anyhow!("无法按已保存设置生成运行 YAML"))?,
                    )
                } else {
                    None
                };
                source_view::build_page(
                    generated.as_deref().unwrap_or(source),
                    &settings.secret,
                    &request,
                    applied,
                    cancelled,
                )
            })();
            if large {
                crate::platform::memory::release_unused_heap();
            }
            result
        })
        .await?
    }

    pub async fn global_override_document(&self) -> Result<overrides::Document> {
        if let Some(remote) = &self.remote {
            return remote.request(ControlCommand::GlobalOverrideDocument).await;
        }
        overrides::Document::read(&self.store, self.settings.global_override_enabled)
    }

    fn require_current_override_settings(&self) -> Result<()> {
        self.settings.require_mutable()?;
        let saved = self.store.read_settings()?;
        saved.require_mutable()?;
        ensure!(saved == self.settings, "设置已变更，请重新打开全局覆写");
        Ok(())
    }

    pub async fn check_global_override(&self, change: overrides::Change) -> Result<()> {
        if let Some(remote) = &self.remote {
            let _: Value = remote
                .request(ControlCommand::CheckGlobalOverride { change })
                .await?;
            return Ok(());
        }
        self.require_current_override_settings()?;
        let overrides = change.checked(&self.store, self.settings.global_override_enabled)?;
        let active = self
            .settings
            .active_profile
            .as_deref()
            .context("尚未选择订阅")?;
        let (builtin, raw) = self.rule_source(active)?;
        if !builtin {
            let payload = Self::profile_payload_with_override(
                &self.store,
                &raw,
                &self.settings,
                active,
                builtin,
                Some(&overrides),
            )?;
            self.validate_candidate(&payload, &self.store.runtime(), true)
                .await?;
        }
        Ok(())
    }

    pub async fn save_global_override(&mut self, change: overrides::Change) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::SaveGlobalOverride { change })
                .await?;
            return Ok(());
        }
        let _transition = self.store.protection_transition_lock()?;
        self.require_current_override_settings()?;
        let previous_engine = self.effective_core_engine();
        let overrides = change.checked(&self.store, self.settings.global_override_enabled)?;
        let settings = Settings {
            global_override_enabled: change.enabled,
            ..self.settings.clone()
        };
        let active = settings.active_profile.as_deref().context("尚未选择订阅")?;
        let (builtin, raw) = self.rule_source(active)?;
        let payload = Self::profile_payload_with_override(
            &self.store,
            &raw,
            &settings,
            active,
            builtin,
            change.enabled.then_some(&overrides),
        )?;
        drop(raw);
        let mut transaction = crate::profile_transaction::Transaction::new(&self.store.root)?;
        transaction.stage(&self.store.root.join("merge.yaml"), change.text.as_bytes())?;
        transaction.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )?;
        if builtin || (!settings.global_override_enabled && !self.settings.global_override_enabled)
        {
            transaction.prepare()?;
            if let Err(error) = transaction.commit() {
                return Err(
                    Recovery::after_attempt(transaction.rollback().is_ok(), true)
                        .with_failure(ApplyStage::Commit, &error),
                );
            }
        } else {
            self.commit_profile_checked(transaction, &payload, true, Some(&change))
                .await?;
        }
        self.settings = settings;
        self.invalidate_views();
        if self.effective_core_engine() != previous_engine {
            self.engine_changed()
                .await
                .context("全局覆写已保存，但内核未能切换")?;
        }
        Ok(())
    }

    pub fn rule_document(&self, id: &str) -> Result<crate::rule_manager::Document> {
        if let Some(remote) = &self.remote {
            return remote.call(ControlCommand::RuleDocument {
                id: id.into(),
                summary_only: false,
            });
        }
        let (builtin, raw) = self.rule_source(id)?;
        crate::rule_manager::Document::from_raw(id, builtin, &raw)
    }

    pub(crate) fn rule_shortcuts(
        &mut self,
        id: &str,
    ) -> Result<(crate::rule_manager::ShortcutStatus, usize)> {
        let (builtin, raw) = self.rule_source(id)?;
        let digest = Sha256::digest(raw.as_bytes()).into();
        if let Some((cached_digest, status)) = &self.rule_shortcut_cache
            && *cached_digest == digest
            && status.profile_id == id
            && status.builtin == builtin
        {
            return Ok((status.clone(), raw.len()));
        }
        let status = crate::rule_manager::ShortcutStatus::from_raw(id, builtin, &raw)?;
        self.rule_shortcut_cache = Some((digest, status.clone()));
        Ok((status, raw.len()))
    }

    fn rule_source(&self, id: &str) -> Result<(bool, String)> {
        let profile = self
            .profiles
            .iter()
            .find(|p| p.id == id)
            .context("订阅不存在")?;
        let raw = read_profile(&self.store.profile_path(id)?)?;
        Ok((profile.is_default(), raw))
    }

    pub async fn save_profile_rules(
        &mut self,
        id: &str,
        rules: crate::rule_manager::ProfileRules,
    ) -> Result<()> {
        self.save_profile_rules_checked(id, rules, None).await
    }

    pub async fn save_profile_rules_checked(
        &mut self,
        id: &str,
        rules: crate::rule_manager::ProfileRules,
        expected: Option<String>,
    ) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::SaveRules {
                id: id.into(),
                rules: rules.clone(),
                expected,
            })
            .await?;
            return Ok(());
        }
        self.require_unprotected_profile(id)?;
        if let Some(expected) = expected {
            let builtin = self.profiles.iter().any(|p| p.id == id && p.is_default());
            let current =
                crate::rule_manager::ProfileRules::for_profile(&self.settings, id, builtin);
            ensure!(
                crate::rule_manager::revision(&current)? == expected,
                "规则已被另一客户端修改，草稿已保留；请刷新并检查修改后重新应用"
            );
        }
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .context("订阅不存在")?;
        rules.validate()?;
        let mut settings = self.settings.clone();
        settings
            .rule_profiles
            .insert(id.to_owned(), Arc::new(rules));
        settings.validate()?;
        let raw = read_profile(&self.store.profile_path(id)?)?;
        let payload = self.profile_payload(&raw, &settings, id)?;
        drop(raw);
        let mut transaction = crate::profile_transaction::Transaction::new(&self.store.root)?;
        transaction.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )?;
        let active = self.settings.active_profile.as_deref() == Some(id);
        self.commit_profile(transaction, &payload, active).await?;
        self.settings = settings;
        append(&self.logs, "[客户端] 规则已校验并保存；原始订阅文件保留");
        Ok(())
    }

    pub async fn save_rule_overrides(&mut self, rule_overrides: RuleOverrides) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::RuleOverrides {
                overrides: rule_overrides,
            })
            .await?;
            return Ok(());
        }
        if self.settings.claude_protection.is_some() {
            bail!("请先关闭 Claude 保护，再修改快捷规则");
        }
        let settings = Settings {
            rule_overrides,
            ..self.settings.clone()
        };
        settings.validate()?;
        let id = settings
            .active_profile
            .as_deref()
            .context("请先选择订阅配置")?;
        let raw = read_profile(&self.store.profile_path(id)?)?;
        let payload = self.profile_payload(&raw, &settings, id)?;
        drop(raw);
        let mut transaction = crate::profile_transaction::Transaction::new(&self.store.root)?;
        transaction.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )?;
        self.commit_profile(transaction, &payload, true).await?;
        self.settings = settings;
        append(&self.logs, "[客户端] 订阅附加规则已保存并应用");
        Ok(())
    }

    pub async fn save_settings(&mut self, mut settings: Settings) -> Result<()> {
        settings.normalize();
        settings.direct_download_port = self.settings.direct_download_port;
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Settings {
                settings: settings.clone().into(),
                expected: Some(serde_json::to_value(&self.settings)?),
            })
            .await?;
            return Ok(());
        }
        settings.validate()?;
        self.settings.require_settings_change(&settings)?;
        ensure!(
            settings.claude_protection == self.settings.claude_protection,
            "请使用 Claude 保护开关"
        );
        ensure!(
            settings.global_override_enabled == self.settings.global_override_enabled,
            "请使用全局覆写编辑器"
        );
        // The saved choice outlives the preview, so only a new one is refused.
        if settings.core_engine == crate::config::CoreEngine::Oxidepath
            && self.settings.core_engine != settings.core_engine
        {
            ensure!(
                crate::config::oxidepath_preview_enabled(&settings, Some(&self.store.root)),
                OXIDEPATH_PREVIEW_REQUIRED
            );
        }
        self.settings.check_lan_port(&settings)?;
        let previous_engine = self.effective_core_engine();
        let next_engine = crate::config::effective_core_engine(&settings, Some(&self.store.root));
        if settings.controller_port == self.settings.controller_port
            && settings.mixed_port == self.settings.mixed_port
            && settings.secret == self.settings.secret
            && next_engine == previous_engine
        {
            let routing_changed = settings.routes_direct() != self.settings.routes_direct();
            let reload_listeners = settings.lan_sharing != self.settings.lan_sharing
                || settings.lan_port != self.settings.lan_port
                || settings.lan_password_required != self.settings.lan_password_required
                || settings.lan_username != self.settings.lan_username
                || settings.lan_password != self.settings.lan_password;
            // A stopped core picks the routing up at its next start. Turning the
            // proxy off must still work when the profile itself is broken.
            if routing_changed
                && self.running()
                && let Some(id) = settings.active_profile.as_deref()
            {
                let raw = read_profile(&self.store.profile_path(id)?)?;
                let payload = self.profile_payload(&raw, &settings, id)?;
                drop(raw);
                self.validate_candidate(
                    &payload,
                    &self.store.runtime(),
                    self.settings.global_override_enabled,
                )
                .await?;
                let current: ConfigStatus = self.api.get("configs").await?;
                let previous = read_runtime_config(&self.store.runtime().join("config.yaml"))?;
                let mut transaction = self.stage_mode_settings(&settings, Some(&payload))?;
                let result = async {
                    if settings.routes_direct() {
                        self.mode(settings.core_mode()).await?;
                        if reload_listeners {
                            self.api.reload(&payload).await?;
                        } else {
                            self.api.reload_in_place(&payload).await?;
                        }
                    } else {
                        if reload_listeners {
                            self.api.reload(&payload).await?;
                        } else {
                            self.api.reload_in_place(&payload).await?;
                        }
                        self.mode(settings.core_mode()).await?;
                    }
                    self.healthy().await?;
                    transaction.commit()?;
                    Ok::<_, anyhow::Error>(())
                }
                .await;
                if let Err(error) = result {
                    let runtime = async {
                        if reload_listeners {
                            self.api.reload(&previous).await?;
                        } else {
                            self.api.reload_in_place(&previous).await?;
                        }
                        self.mode(&current.mode).await?;
                        self.healthy().await
                    }
                    .await;
                    let disk = transaction.rollback();
                    return Err(error.context(format!(
                        "设置保存失败；运行状态恢复：{}；文件恢复：{}",
                        runtime.err().map_or("成功".into(), |e| e.to_string()),
                        disk.err().map_or("成功".into(), |e| e.to_string())
                    )));
                }
                self.node_root.lock().expect("header route lock").take();
                self.settings = settings;
                if self.settings.routes_direct()
                    && let Err(error) = self.api.close_proxied_connections().await
                {
                    append(
                        &self.logs,
                        format!("[客户端] 代理已关闭，但部分已有的节点连接未能断开：{error:#}"),
                    );
                }
                return Ok(());
            }
            if (settings.dns_override != self.settings.dns_override
                || settings.fake_ip != self.settings.fake_ip
                || settings.fake_ip_exclusions != self.settings.fake_ip_exclusions
                || settings.fake_ip_disabled_defaults != self.settings.fake_ip_disabled_defaults
                || settings.ipv6 != self.settings.ipv6
                || settings.udp != self.settings.udp
                || reload_listeners)
                && let Some(id) = settings.active_profile.as_deref()
            {
                let raw = read_profile(&self.store.profile_path(id)?)?;
                let payload = self.profile_payload(&raw, &settings, id)?;
                drop(raw);
                let mut transaction =
                    crate::profile_transaction::Transaction::new(&self.store.root)?;
                transaction.stage(
                    &self.store.root.join("settings.json"),
                    &serde_json::to_vec_pretty(&settings)?,
                )?;
                self.commit_profile(transaction, &payload, true).await?;
            } else {
                self.store.save_settings(&settings)?;
            }
            self.settings = settings;
            return Ok(());
        }
        // Detect occupied new ports before interrupting the current core.
        let mut reservations = Vec::new();
        for port in [settings.controller_port, settings.mixed_port] {
            if !self.running()
                || ![self.settings.controller_port, self.settings.mixed_port].contains(&port)
            {
                reservations.push(
                    std::net::TcpListener::bind(("127.0.0.1", port))
                        .with_context(|| format!("端口 {port} 已被占用，设置未改变"))?,
                );
            }
        }
        let old = self.settings.clone();
        let switching = next_engine != previous_engine;
        if switching {
            self.prepare_engine(next_engine).await?;
        }
        let state = self.restart_state().await?;
        // The administrator approves the other core before anything stops.
        let tun = switching
            && (self.settings.proxy_mode == ProxyMode::Tun
                || state.as_ref().is_some_and(|state| state.tun));
        let replaced = tun
            && self
                .authorize_running(self.core_choice_for(next_engine), state.as_ref())
                .await?;
        drop(reservations);
        if state.is_some() {
            self.stop().await?;
        }
        let changed = async {
            self.store.save_settings(&settings)?;
            self.api = self.api.reconfigured(&settings)?;
            self.settings = settings;
            if let Some(state) = &state {
                if switching {
                    self.restart_core(state, tun, replaced).await?;
                } else {
                    self.resume(state).await?;
                }
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(error) = changed {
            self.stop().await.context("设置应用失败，停止新内核失败")?;
            self.store.save_settings(&old)?;
            self.api = self.api.reconfigured(&old)?;
            self.settings = old;
            if let Some(state) = &state {
                async {
                    if switching {
                        let replaced = tun && Self::authorize_core(self.core_choice()).await?;
                        self.restart_core(state, tun, replaced).await
                    } else {
                        self.resume(state).await
                    }
                }
                .await
                .context("设置已恢复，但旧内核重新启动失败")?;
            }
            return Err(error.context("设置应用失败，已恢复旧端口与运行状态"));
        }
        Ok(())
    }

    async fn restart_state(&self) -> Result<Option<RestartState>> {
        if !self.running() {
            return Ok(None);
        }
        let config: Value = self.api.get("configs").await?;
        let proxies: Proxies = self.api.get("proxies").await?;
        Ok(Some(RestartState {
            mode: config["mode"].as_str().unwrap_or("rule").into(),
            tun: config["tun"]["enable"].as_bool().unwrap_or(false),
            system_proxy: platform::is_owned(&self.journal())?,
            selectors: proxies
                .proxies
                .into_iter()
                .filter(|(_, p)| p.kind == "Selector" && !p.now.is_empty())
                .map(|(name, p)| (name.to_string(), p.now.to_string()))
                .collect(),
        }))
    }

    /// Editing source metadata does not replace the cached YAML. The explicit
    /// Update action downloads and validates the new source transactionally.
    pub fn edit_profile(&mut self, id: &str, name: &str, source: &str) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate_sync(ControlCommand::EditProfile {
                id: id.into(),
                name: name.into(),
                source: source.into(),
            })?;
            return Ok(());
        }
        self.settings.require_mutable()?;
        let name = name.trim();
        let source = source.trim();
        let mut profiles = self.profiles.clone();
        let profile = profiles
            .iter_mut()
            .find(|p| p.id == id)
            .context("订阅已不存在")?;
        if profile.is_default() {
            bail!("默认直连配置不能编辑");
        }
        if name.is_empty() || (source.is_empty() && !profile.source.is_empty()) {
            bail!("配置名称与来源不能为空");
        }
        if source.starts_with("http://") || source.starts_with("https://") {
            reqwest::Url::parse(source).context("订阅 URL 无效")?;
        } else if source.contains("://") {
            bail!("订阅链接仅支持 HTTP 或 HTTPS");
        }
        profile.name = name.to_owned();
        profile.source = source.to_owned();
        self.store.save_profiles(&profiles)?;
        self.profiles = profiles;
        Ok(())
    }

    fn default_route(&self) -> Result<String> {
        if let Some(root) = self.node_root.lock().expect("header route lock").as_ref() {
            return Ok(root.name.clone());
        }
        let raw = read_runtime_config(&self.store.runtime().join("config.yaml"))?;
        let root = crate::active_route::root(&raw)?;
        *self.node_root.lock().expect("header route lock") = Some(HeaderRoot {
            name: root.clone(),
            manual_path: None,
        });
        Ok(root)
    }

    /// Retain only one selectable decision group for the native menu. Fetching
    /// the full proxies response every second would waste memory while hidden.
    pub async fn tray_nodes(&self) -> Result<Option<crate::tray_model::Nodes>> {
        if let Some(remote) = &self.remote {
            return remote.request(ControlCommand::TrayNodes).await;
        }
        if !self.running() {
            return Ok(None);
        }
        let config: ConfigStatus = self.api.get("configs").await?;
        let root = self.default_route()?;
        let proxies: Proxies = self.api.get("proxies").await?;
        let mut name = crate::active_route::start(self.chosen_mode(&config.mode), &root).to_owned();
        let mut visited = std::collections::BTreeSet::new();
        for _ in 0..crate::active_route::MAX_DEPTH {
            if crate::active_route::terminal(&name) || !visited.insert(name.clone()) {
                return Ok(None);
            }
            let Some(proxy) = proxies.proxies.get(name.as_str()) else {
                return Ok(None);
            };
            if proxy.kind == "Selector" && !proxy.all.is_empty() {
                let protected = self.settings.claude_protection.as_ref();
                return Ok(crate::tray_model::Nodes::new(
                    &name,
                    proxies,
                    protected.map(|protection| protection.route.as_str()),
                ));
            }
            if proxy.now.is_empty() {
                return Ok(None);
            }
            name = proxy.now.to_string();
        }
        Ok(None)
    }

    pub async fn import(
        &mut self,
        name: String,
        source: String,
        existing: Option<String>,
    ) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Import {
                name: name.clone(),
                source: source.clone(),
                id: existing.clone(),
                expect_current: false,
            })
            .await?;
            return Ok(());
        }
        self.settings.require_mutable()?;
        if source.trim().is_empty() {
            bail!("请输入订阅 URL 或本地 YAML 路径");
        }
        let (raw, usage) = if source.starts_with("https://") || source.starts_with("http://") {
            let url = reqwest::Url::parse(&source).context("订阅 URL 无效")?;
            crate::subscription::download(
                &url,
                self.running().then_some(self.settings.download_ports()),
            )
            .await
            .context(if existing.is_some() {
                "订阅更新失败，已保留原配置与运行状态"
            } else {
                "订阅下载失败"
            })?
        } else {
            (read_profile(std::path::Path::new(&source))?, None)
        };
        self.import_content(name, source, existing, raw, usage)
            .await
    }

    pub(crate) async fn update_subscription(
        &mut self,
        pending: &clash_client_core::subscription::schedule::PendingUpdate,
        raw: String,
        usage: Option<String>,
    ) -> Result<bool> {
        if !pending.is_current(&self.settings, &self.profiles, &self.store)? {
            return Ok(false);
        }
        self.import_content(
            pending.profile.name.clone(),
            pending.profile.source.clone(),
            Some(pending.profile.id.clone()),
            raw,
            usage,
        )
        .await?;
        Ok(true)
    }

    async fn import_content(
        &mut self,
        name: String,
        source: String,
        existing: Option<String>,
        raw: String,
        usage: Option<String>,
    ) -> Result<()> {
        self.settings.require_mutable()?;
        let id = existing.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let path = self.store.profile_path(&id)?;
        let payload = self.profile_payload(&raw, &self.settings, &id)?;
        let active = self.settings.active_profile.as_ref() == Some(&id);
        let profile = Profile {
            builtin: false,
            id: id.clone(),
            name: if name.trim().is_empty() {
                "未命名订阅".into()
            } else {
                name
            },
            source,
            usage,
            updated: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        };
        let mut profiles = self.profiles.clone();
        if let Some(old) = profiles.iter_mut().find(|p| p.id == id) {
            *old = profile;
        } else {
            profiles.push(profile);
        }
        let mut settings = self.settings.clone();
        if settings.active_profile.is_none() {
            settings.active_profile = Some(id);
        }
        let mut transaction = crate::profile_transaction::Transaction::new(&self.store.root)?;
        transaction.stage(&path, raw.as_bytes())?;
        transaction.stage(
            &self.store.root.join("profiles.json"),
            &serde_json::to_vec_pretty(&profiles)?,
        )?;
        transaction.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )?;
        drop(raw);
        self.commit_profile(transaction, &payload, active).await?;
        self.profiles = profiles;
        self.settings = settings;
        self.subscription_failure = None;
        self.invalidate_views();
        append(&self.logs, "[客户端] 配置已导入/更新");
        Ok(())
    }

    async fn commit_profile(
        &self,
        transaction: crate::profile_transaction::Transaction,
        payload: &str,
        active: bool,
    ) -> Result<()> {
        self.commit_profile_checked(transaction, payload, active, None)
            .await
    }

    async fn commit_profile_checked(
        &self,
        mut transaction: crate::profile_transaction::Transaction,
        payload: &str,
        active: bool,
        override_change: Option<&overrides::Change>,
    ) -> Result<()> {
        let private = override_change.is_some() || self.settings.global_override_enabled;
        let running = active && self.running();
        let (previous, next) = if running {
            let path = self.store.runtime().join("config.yaml");
            let current: ConfigStatus = self.api.get("configs").await?;
            let preserved = |raw: &str| -> Result<String> {
                let mut value: yaml_serde::Value = yaml_serde::from_str(raw)?;
                value["mode"] = yaml_serde::Value::from(current.mode.clone());
                value["tun"]["enable"] = yaml_serde::Value::from(current.tun.enable);
                Ok(yaml_serde::to_string(&value)?)
            };
            let previous = preserved(&read_runtime_config(&path)?)?;
            let next = preserved(payload)?;
            self.validate_candidate(&next, &self.store.runtime(), private)
                .await?;
            transaction.stage(&path, next.as_bytes())?;
            (Some(previous), Some(next))
        } else {
            self.validate_candidate(payload, &self.store.runtime(), private)
                .await?;
            (None, None)
        };
        if let Some(change) = override_change {
            self.require_current_override_settings()?;
            self.global_override_document()
                .await?
                .verify(&change.revision, change.expected_enabled)?;
        }
        transaction.prepare()?;
        let changed = async {
            if let Some(next) = &next {
                diagnostics::core_event(
                    "reload_requested",
                    "profile_update",
                    json!({"active":active}),
                );
                self.api
                    .reload(next)
                    .await
                    .map_err(|error| (ApplyStage::Reload, error))?;
                self.healthy()
                    .await
                    .map_err(|error| (ApplyStage::HealthCheck, error))?;
            }
            transaction
                .commit()
                .map_err(|error| (ApplyStage::Commit, error))
        }
        .await;
        if let Err((stage, error)) = changed {
            diagnostics::core_event(
                "reload_failed",
                "profile_update",
                json!({"active":active,"stage":format!("{stage:?}")}),
            );
            // Always attempt both recoveries, even if the controller is unreachable.
            let runtime = if let Some(previous) = previous {
                async {
                    self.api.reload(&previous).await?;
                    self.healthy().await?;
                    Ok::<_, anyhow::Error>(())
                }
                .await
            } else {
                Ok(())
            };
            let disk = transaction.rollback();
            let recovery = Recovery::after_attempt(disk.is_ok(), runtime.is_ok());
            if override_change.is_some() {
                return Err(recovery.with_failure(stage, &error));
            }
            return Err(error.context(stage).context(recovery));
        }
        if next.is_some() {
            diagnostics::core_event(
                "reload_succeeded",
                "profile_update",
                json!({"active":active}),
            );
        }
        if active {
            self.node_root.lock().expect("header route lock").take();
        }
        Ok(())
    }

    pub async fn activate(&mut self, id: String) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Activate { id: id.clone() })
                .await?;
            return Ok(());
        }
        if self.settings.claude_protection.is_some() {
            bail!("请先关闭 A÷检测中的 Claude 保护，再切换订阅");
        }
        if !self.profiles.iter().any(|p| p.id == id) {
            bail!("配置不存在");
        }
        let raw = read_profile(&self.store.profile_path(&id)?)?;
        let payload = self.profile_payload(&raw, &self.settings, &id)?;
        let settings = Settings {
            active_profile: Some(id),
            ..self.settings.clone()
        };
        let mut transaction = crate::profile_transaction::Transaction::new(&self.store.root)?;
        transaction.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )?;
        self.commit_profile(transaction, &payload, true).await?;
        self.settings = settings;
        Ok(())
    }

    async fn resume(&mut self, state: &RestartState) -> Result<()> {
        self.start().await?;
        self.mode(&state.mode).await?;
        for (group, node) in &state.selectors {
            self.api.select(group, node).await?;
        }
        if state.tun {
            self.tun(true).await?;
            #[cfg(target_os = "linux")]
            if self.settings.claude_protection.is_some() {
                self.check_protection_tun_routes().await?;
            }
            #[cfg(target_os = "macos")]
            self.mac_protection_dns(self.settings.claude_protection.is_some())
                .await?;
        }
        if state.system_proxy && !platform::is_owned(&self.journal())? {
            self.system_proxy(true).await?;
        }
        if state.tun {
            self.start_protection_guard();
        }
        Ok(())
    }

    fn require_unprotected_profile(&self, id: &str) -> Result<()> {
        let _ = id;
        self.settings.require_mutable()
    }
    fn start_protection_guard(&mut self) {
        if let Some(protection) = &self.settings.claude_protection
            && self.running()
            && self.protection_guard.is_none()
        {
            let root = self.store.root.clone();
            self.protection_guard = Some(crate::claude_check::guard::Guard::start_localized(
                self.api.clone(),
                protection.node.clone(),
                move || {
                    clash_client_core::config::LanguagePreference::read(&root)
                        .unwrap_or_default()
                        .resolve_desktop()
                },
                |title, message| async move { platform::notification::show(&title, &message).await },
            ));
        }
    }

    async fn prepare_protection_tun(&mut self, interactive: bool, refresh: bool) -> Result<()> {
        #[cfg(windows)]
        self.prepare_windows_tun(interactive, refresh).await?;
        #[cfg(target_os = "linux")]
        self.prepare_linux_tun(interactive, refresh).await?;
        #[cfg(target_os = "macos")]
        self.prepare_mac_tun(interactive, refresh).await?;
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let _ = (interactive, refresh);
        Ok(())
    }

    /// The GUI, restart and disposable native tests all use this operation.
    /// A successful Windows UAC handoff returns true so the old GUI can exit.
    pub async fn claude_protection(&mut self, enabled: bool) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Protect { enabled })
                .await?;
            return Ok(());
        }
        use crate::claude_check::protection::{Previous, Protection};
        if enabled == self.settings.claude_protection.is_some() {
            return Ok(());
        }
        let _transition = self.store.protection_transition_lock()?;
        if !enabled {
            self.apply_claude_protection(None, None).await?;
            return Ok(());
        }
        ensure!(
            self.effective_core_engine() == crate::config::CoreEngine::Mihomo,
            PROTECTION_NEEDS_MIHOMO
        );
        let previous = self
            .restart_state()
            .await?
            .context("请先启动内核并选择代理节点")?;
        let mode = match self.chosen_mode(&previous.mode) {
            "direct" => "rule",
            mode => mode,
        };
        let root = self.default_route()?;
        let mut node = crate::active_route::start(mode, &root).to_owned();
        let mut visited = std::collections::BTreeSet::new();
        let mut provider = None;
        let mut route_groups = std::collections::BTreeMap::new();
        loop {
            ensure!(
                mode != "global" || node != "DIRECT",
                "当前全局出口为 DIRECT，请先选择代理节点再开启 Claude 保护"
            );
            if crate::active_route::terminal(&node)
                || visited.len() >= crate::active_route::MAX_DEPTH
                || !visited.insert(node.clone())
            {
                bail!("请先选择具体代理节点；Claude 保护不能使用直连或未确定节点的代理组");
            }
            match self.api.proxy_nodes(&node).await {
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
                    let (source, kind) = self
                        .api
                        .provider_leaf(&node)
                        .await?
                        .context("无法确定当前代理节点，请先选择节点")?;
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
            self.settings
                .active_profile
                .clone()
                .context("请先选择订阅")?,
            node,
            Previous {
                mode: self.chosen_mode(&previous.mode).into(),
                proxy_mode: if previous.tun {
                    ProxyMode::Tun
                } else if previous.system_proxy {
                    ProxyMode::System
                } else {
                    ProxyMode::Off
                },
                selectors: previous.selectors.clone(),
            },
        );
        protection.provider = provider;
        protection.capture_automatic_groups(&self.api.get("proxies").await?);
        protection.locked_groups.extend(route_groups);
        #[cfg(target_os = "macos")]
        {
            protection.system_dns = platform::macos::dns::system_servers()?;
            let tailscale = platform::macos::dns::split_servers()?;
            protection.split_dns = tailscale.split_dns;
            protection.tailscale_dns_interface = tailscale.interface;
            protection.mac_dns_port = Some(platform::macos::dns::available_port()?);
        }
        protection.validate()?;
        self.apply_claude_protection(Some(Arc::new(protection)), None)
            .await?;
        Ok(())
    }

    async fn apply_claude_protection(
        &mut self,
        protection: Option<Arc<crate::claude_check::protection::Protection>>,
        recovery: Option<RestartState>,
    ) -> Result<()> {
        self.geo_updates.cancel();
        self.mihomo_updates.cancel();
        self.oxidepath_updates.cancel();
        self.app_updates.cancel();
        self.subscription_updates.cancel();
        let old = self.settings.clone();
        let previous = recovery.or(self.restart_state().await?);
        let candidate = Settings {
            claude_protection: protection.clone(),
            ..old.clone()
        };
        candidate.validate()?;
        let id = candidate
            .active_profile
            .as_deref()
            .context("请先选择订阅")?;
        let raw = read_profile(&self.store.profile_path(id)?)?;
        let mut next: yaml_serde::Value =
            yaml_serde::from_str(&self.profile_payload(&raw, &candidate, id)?)?;
        drop(raw);
        let desired = if let Some(protection) = &protection {
            let mut selectors = previous
                .as_ref()
                .map_or_else(Vec::new, |s| s.selectors.clone());
            if protection.run_mode() == "global" {
                selectors.retain(|(group, _)| group != "GLOBAL");
                selectors.push(("GLOBAL".into(), protection.node.clone()));
            }
            RestartState {
                mode: protection.run_mode().into(),
                tun: true,
                system_proxy: false,
                selectors,
            }
        } else {
            let saved = &old
                .claude_protection
                .as_ref()
                .context("Claude 保护恢复记录缺失")?
                .previous;
            RestartState {
                mode: if candidate.routes_direct() {
                    candidate.core_mode().into()
                } else {
                    saved.mode.clone()
                },
                tun: saved.proxy_mode == ProxyMode::Tun,
                system_proxy: saved.proxy_mode == ProxyMode::System,
                selectors: saved.selectors.clone(),
            }
        };
        next["mode"] = desired.mode.clone().into();
        next["tun"]["enable"] = yaml_serde::Value::from(self.running() && desired.tun);
        let next = yaml_serde::to_string(&next)?;
        self.validate(&next).await?;
        // Authorization is requested before the durable transaction is opened.
        // Cancellation therefore cannot leave an enabled preference behind.
        if protection.is_some() {
            self.prepare_protection_tun(true, true).await?;
        }
        #[cfg(windows)]
        if protection.is_none() && self.running() && desired.tun {
            self.prepare_windows_tun(true, true).await?;
        }
        #[cfg(target_os = "macos")]
        if protection.is_none() && self.running() {
            // This is an explicit user action, even in a login-started GUI.
            // A saved protection can outlive the old network helper after an
            // upgrade; repair it before restoring the user's original mode.
            if desired.tun {
                self.prepare_mac_tun(true, true).await?;
            } else if desired.system_proxy {
                self.prepare_mac_system(true).await?;
            }
        }
        let path = self.store.runtime().join("config.yaml");
        let mut original: yaml_serde::Value = yaml_serde::from_str(&read_runtime_config(&path)?)?;
        if let Some(previous) = &previous {
            original["mode"] = previous.mode.clone().into();
            original["tun"]["enable"] = previous.tun.into();
        }
        let original = yaml_serde::to_string(&original)?;
        let mut transaction = crate::profile_transaction::Transaction::new(&self.store.root)?;
        transaction.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&candidate)?,
        )?;
        transaction.stage(&path, next.as_bytes())?;
        // An interrupted enable recovers the old preferences; an interrupted
        // disable recovers the protection and its *original* restoration record.
        transaction.prepare()?;
        self.protection_guard = None;
        let changed = async {
            if self.running() {
                self.apply_protection_runtime(&next, &desired, protection.is_some())
                    .await?;
                if protection.is_some() {
                    // /version and tun.enable do not prove network availability.
                    // Use the core's actual upstream DNS path (not fake-IP or the
                    // host resolver) before committing a full-route takeover.
                    self.api.finish_protection_enable().await?;
                } else if let Some(saved) = &old.claude_protection {
                    self.api
                        .restore_automatic_groups(&saved.locked_groups, &saved.fixed_groups)
                        .await?;
                }
            } else {
                #[cfg(target_os = "macos")]
                self.mac_protection_dns(false).await?;
                platform::restore(&self.journal())?;
            }
            transaction.commit()?;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(error) = changed {
            let runtime = async {
                if let Some(previous) = &previous {
                    self.apply_protection_runtime(
                        &original,
                        previous,
                        old.claude_protection.is_some(),
                    )
                    .await?;
                    if old.claude_protection.is_none()
                        && let Some(saved) = &protection
                    {
                        self.api
                            .restore_automatic_groups(&saved.locked_groups, &saved.fixed_groups)
                            .await?;
                    }
                }
                Ok::<_, anyhow::Error>(())
            }
            .await;
            let disk = transaction.rollback();
            self.start_protection_guard();
            return Err(error.context(format!(
                "Claude 保护切换失败；运行状态恢复：{}；配置恢复：{}",
                runtime.err().map_or("成功".into(), |e| e.to_string()),
                disk.err().map_or("成功".into(), |e| e.to_string())
            )));
        }
        self.settings = candidate;
        self.start_protection_guard();
        self.node_root.lock().expect("header route lock").take();
        append(
            &self.logs,
            if protection.is_some() {
                "[客户端] Claude 保护已启用：TUN、模式与节点锁定、代理 DoH；原设置恢复记录已保存"
            } else {
                "[客户端] Claude 保护已关闭，原代理模式、DNS 与规则已恢复"
            },
        );
        Ok(())
    }

    async fn apply_protection_runtime(
        &self,
        payload: &str,
        state: &RestartState,
        protected: bool,
    ) -> Result<()> {
        #[cfg(target_os = "macos")]
        self.mac_protection_dns(false).await?;
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let _ = protected;
        self.proxy_mode(ProxyMode::Off).await?;
        diagnostics::core_event(
            "reload_requested",
            "protection",
            json!({"protected":protected}),
        );
        self.api.reload(payload).await?;
        self.healthy().await?;
        diagnostics::core_event(
            "reload_succeeded",
            "protection",
            json!({"protected":protected}),
        );
        for (group, node) in &state.selectors {
            self.api.select(group, node).await?;
        }
        self.mode(&state.mode).await?;
        self.proxy_mode(if state.tun {
            ProxyMode::Tun
        } else if state.system_proxy {
            ProxyMode::System
        } else {
            ProxyMode::Off
        })
        .await?;
        #[cfg(target_os = "linux")]
        if protected && state.tun {
            self.check_protection_tun_routes().await?;
        }
        #[cfg(target_os = "macos")]
        {
            let port = if protected && state.tun {
                let config: yaml_serde::Value = yaml_serde::from_str(payload)?;
                let address: std::net::SocketAddr = config["dns"]["listen"]
                    .as_str()
                    .context("保护 DNS 本机监听地址缺失")?
                    .parse()?;
                ensure!(
                    address.ip() == std::net::Ipv4Addr::LOCALHOST && address.port() >= 1024,
                    "保护 DNS 本机监听地址无效"
                );
                Some(address.port())
            } else {
                None
            };
            tokio::task::spawn_blocking(move || platform::macos::service::protection_dns_at(port))
                .await??;
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    async fn check_protection_tun_routes(&self) -> Result<()> {
        let config: Value = self.api.get("configs").await?;
        self.check_tun_routes(&config, true).await
    }

    #[cfg(target_os = "linux")]
    async fn check_tun_routes(&self, config: &Value, require_ipv6: bool) -> Result<()> {
        for attempt in 0..6 {
            let routes = crate::platform::host_network::observe().await;
            let Some(issue) =
                crate::platform::host_network::coverage_issue(&routes, config, require_ipv6)
            else {
                return Ok(());
            };
            if attempt == 5 {
                bail!("{issue}");
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Ok(())
    }

    pub async fn delete_profile(&mut self, id: &str) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::DeleteProfile { id: id.into() })
                .await?;
            return Ok(());
        }
        self.require_unprotected_profile(id)?;
        let profile = self
            .profiles
            .iter()
            .find(|p| p.id == id)
            .context("订阅不存在")?;
        if profile.is_default() {
            bail!("默认直连配置不能删除");
        }
        let active = self.settings.active_profile.as_deref() == Some(id);
        let profiles: Vec<_> = self
            .profiles
            .iter()
            .filter(|p| p.id != id)
            .cloned()
            .collect();
        let mut settings = self.settings.clone();
        settings.rule_profiles.remove(id);
        settings.application_rules.remove(id);
        let payload = if active {
            let default = self
                .profiles
                .iter()
                .find(|p| p.is_default())
                .context("默认配置缺失")?;
            let raw = read_profile(&self.store.profile_path(&default.id)?)?;
            settings.active_profile = Some(default.id.clone());
            Some(self.profile_payload(&raw, &settings, &default.id)?)
        } else {
            None
        };
        let mut transaction = crate::profile_transaction::Transaction::new(&self.store.root)?;
        transaction.stage_remove(&self.store.profile_path(id)?)?;
        transaction.stage(
            &self.store.root.join("profiles.json"),
            &serde_json::to_vec_pretty(&profiles)?,
        )?;
        transaction.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )?;
        if let Some(payload) = payload {
            self.commit_profile(transaction, &payload, true).await?;
        } else {
            transaction.prepare()?;
            if let Err(error) = transaction.commit() {
                transaction
                    .rollback()
                    .context("订阅删除失败，恢复旧文件失败")?;
                return Err(error.context("订阅删除失败，已恢复旧文件"));
            }
        }
        self.settings = settings;
        self.profiles = profiles;
        Ok(())
    }

    pub async fn install_geo(&mut self, staged: &std::path::Path) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::GeoInstall {
                path: staged.to_owned(),
            })
            .await?;
            return Ok(());
        }
        let _job = self.geo_updates.begin("Geo 数据正在更新，请稍候")?;
        self.install_geo_staged(staged).await
    }

    async fn install_geo_staged(&mut self, staged: &std::path::Path) -> Result<()> {
        self.settings.require_mutable()?;
        let runtime = self.store.runtime();
        assets::verify_geo(staged).context("新下载的 Geo 数据无效")?;
        let geo_settings = Settings {
            rule_overrides: RuleOverrides::default(),
            claude_protection: None,
            ..self.settings.clone()
        };
        // Ask the actual core to read DAT, MMDB and ASN data before replacing anything.
        for mode in [true, false] {
            let raw = format!(
                "proxies: []\ngeodata-mode: {mode}\nrules:\n  - GEOSITE,cn,DIRECT\n  - GEOIP,CN,DIRECT\n  - IP-ASN,13335,DIRECT\n  - MATCH,DIRECT\n"
            );
            let payload = runtime_config(&raw, &geo_settings)?;
            self.validate_in(&payload, staged).await?;
        }
        let state = if self.running() {
            let config: Value = self.api.get("configs").await?;
            let proxies: Proxies = self.api.get("proxies").await?;
            Some(RestartState {
                mode: config["mode"].as_str().unwrap_or("rule").into(),
                tun: config["tun"]["enable"].as_bool().unwrap_or(false),
                system_proxy: platform::is_owned(&self.journal())?,
                selectors: proxies
                    .proxies
                    .into_iter()
                    .filter(|(_, p)| p.kind == "Selector" && !p.now.is_empty())
                    .map(|(name, p)| (name.to_string(), p.now.to_string()))
                    .collect(),
            })
        } else {
            None
        };
        // MMDB uses mmap and Windows may deny replacing open database files.
        // Stop only after all downloads and validation, then restart with live state.
        if state.is_some() {
            self.stop_process().await?;
        }
        let result = async {
            assets::begin_install(staged, &runtime)?;
            if let Some(state) = &state {
                self.resume(state).await?;
            }
            let manifest = assets::record_install(&runtime)?;
            assets::commit(&runtime)?;
            Ok::<_, anyhow::Error>(manifest)
        }
        .await;
        let manifest = match result {
            Ok(manifest) => manifest,
            Err(error) => {
                use clash_client_core::geodata::Restore;
                if self.running() {
                    self.stop_process().await.context(Restore::StopFailed)?;
                }
                assets::recover(&runtime).context(Restore::FilesFailed)?;
                if let Some(state) = &state
                    && let Err(restart) = self.resume(state).await
                {
                    platform::restore(&self.journal()).context(Restore::RestartFailed)?;
                    return Err(restart.context(Restore::RestartFailed));
                }
                return Err(error.context(Restore::Restored));
            }
        };
        self.geo_manifest = manifest;
        self.invalidate_views();
        append(&self.logs, "[客户端] 全部 Geo 数据更新完成并通过校验");
        Ok(())
    }

    // Only explicit selections persist preferences. Cleanup and temporary restarts
    // use the lower-level mode/proxy_mode operations without clearing them.
    fn stage_mode_settings(
        &self,
        settings: &Settings,
        config: Option<&str>,
    ) -> Result<crate::profile_transaction::Transaction> {
        settings.validate()?;
        let mut transaction = crate::profile_transaction::Transaction::new(&self.store.root)?;
        transaction.stage(
            &self.store.root.join("settings.json"),
            &serde_json::to_vec_pretty(settings)?,
        )?;
        if let Some(config) = config {
            transaction.stage(&self.store.runtime().join("config.yaml"), config.as_bytes())?;
        }
        transaction.prepare()?;
        Ok(transaction)
    }

    pub async fn select_node(&self, group: &str, node: &str) -> Result<()> {
        if let Some(remote) = &self.remote {
            return remote
                .request(ControlCommand::Select {
                    group: group.into(),
                    node: node.into(),
                })
                .await;
        }
        ensure!(
            self.settings.claude_protection.is_none(),
            "Claude 保护已锁定当前节点，请先关闭保护再切换节点"
        );
        self.clear_header_path();
        self.api.select(group, node).await?;
        if let Err(error) = self.api.close_replaced_connections(group, node).await {
            // New connections already use the node, so the switch stands.
            append(
                &self.logs,
                format!("[客户端] 节点已切换，但部分已有连接未能断开：{error:#}"),
            );
        }
        Ok(())
    }

    /// The routing mode to show and pick nodes for. Turning the proxy off runs
    /// the core in direct mode without giving up the user's choice.
    fn chosen_mode<'a>(&'a self, core: &'a str) -> &'a str {
        if self.settings.routes_direct() {
            &self.settings.run_mode
        } else {
            core
        }
    }

    pub async fn select_mode(&mut self, mode: &str) -> Result<()> {
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Mode { mode: mode.into() })
                .await?;
            return Ok(());
        }
        if self.settings.claude_protection.is_some() {
            bail!("Claude 保护已锁定当前运行模式，请先关闭保护再切换模式");
        }
        let current: ConfigStatus = self.api.get("configs").await?;
        let settings = Settings {
            run_mode: mode.into(),
            ..self.settings.clone()
        };
        let mut transaction = self.stage_mode_settings(&settings, None)?;
        let result = async {
            self.mode(settings.core_mode()).await?;
            transaction.commit()?;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(error) = result {
            let runtime = self.mode(&current.mode).await;
            let disk = transaction.rollback();
            return Err(error.context(format!(
                "运行模式保存失败；运行状态恢复：{}；文件恢复：{}",
                runtime.err().map_or("成功".into(), |e| e.to_string()),
                disk.err().map_or("成功".into(), |e| e.to_string())
            )));
        }
        self.settings = settings;
        if current.mode != self.settings.core_mode()
            && let Err(error) = self.api.close_connections().await
        {
            // New connections already follow the mode, so the switch stands.
            append(
                &self.logs,
                format!("[客户端] 运行模式已切换，但部分已有连接未能断开：{error:#}"),
            );
        }
        Ok(())
    }

    /// Turn the proxy off for every app, including those that keep using the
    /// local port: the port stays open but connects directly.
    pub async fn disconnect_proxy(&mut self) -> Result<()> {
        self.change_proxy_mode(ProxyMode::Off, true).await
    }

    /// `Off` only stops taking over the system; the local port keeps routing
    /// by the selected mode for apps that were pointed at it on purpose.
    pub async fn select_proxy_mode(&mut self, mode: ProxyMode) -> Result<()> {
        self.change_proxy_mode(mode, false).await
    }

    async fn change_proxy_mode(&mut self, mode: ProxyMode, direct: bool) -> Result<()> {
        if mode == ProxyMode::System {
            platform::ensure_system_proxy_supported()?;
        }
        if self.remote.is_some() {
            self.remote_mutate(ControlCommand::Proxy { mode, direct })
                .await?;
            return Ok(());
        }
        if self.settings.claude_protection.is_some() {
            bail!("Claude 保护正在接管 TUN，请先在 A÷检测中关闭保护");
        }
        #[cfg(target_os = "macos")]
        if mode == ProxyMode::System {
            self.prepare_mac_system(true).await?;
        }
        #[cfg(windows)]
        if mode == ProxyMode::Tun {
            self.prepare_windows_tun(true, true).await?;
        }
        #[cfg(target_os = "linux")]
        if mode == ProxyMode::Tun {
            self.prepare_linux_tun(true, true).await?;
        }
        #[cfg(target_os = "macos")]
        if mode == ProxyMode::Tun {
            self.prepare_mac_tun(true, true).await?;
        }
        let previous = crate::proxy::current(self).await?;
        let current: ConfigStatus = self.api.get("configs").await?;
        let settings = Settings {
            proxy_mode: mode,
            proxy_off_direct: direct,
            ..self.settings.clone()
        };
        // Leave the core alone unless this switch enters or leaves direct
        // routing, so an unrelated live mode is not overwritten.
        let routing_changes = settings.routes_direct() || self.settings.routes_direct();
        let configs = if routing_changes {
            let id = settings.active_profile.as_deref().context("请先选择订阅")?;
            let raw = read_profile(&self.store.profile_path(id)?)?;
            let next = self.profile_payload(&raw, &settings, id)?;
            let previous = read_runtime_config(&self.store.runtime().join("config.yaml"))?;
            Some((previous, next))
        } else {
            None
        };
        let mut transaction =
            self.stage_mode_settings(&settings, configs.as_ref().map(|(_, next)| next.as_str()))?;
        let result = async {
            // Restore routing before the system sends traffic to the core.
            if let Some((_, next)) = &configs
                && !settings.routes_direct()
            {
                self.api.reload_in_place(next).await?;
                self.mode(settings.core_mode()).await?;
            }
            self.proxy_mode(mode).await?;
            // Read the system's resolvers only after TUN has released them.
            if let Some((_, next)) = &configs
                && settings.routes_direct()
            {
                self.mode(settings.core_mode()).await?;
                self.api.reload_in_place(next).await?;
            }
            transaction.commit()?;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(error) = result {
            let runtime = async {
                if let Some((previous, _)) = &configs {
                    self.api.reload_in_place(previous).await?;
                    self.mode(&current.mode).await?;
                }
                self.proxy_mode(previous).await
            }
            .await;
            let disk = transaction.rollback();
            return Err(error.context(format!(
                "代理模式保存失败；运行状态恢复：{}；文件恢复：{}",
                runtime.err().map_or("成功".into(), |e| e.to_string()),
                disk.err().map_or("成功".into(), |e| e.to_string())
            )));
        }
        self.settings = settings;
        if self.settings.routes_direct()
            && let Err(error) = self.api.close_proxied_connections().await
        {
            // New connections are already direct, so the switch itself stands.
            append(
                &self.logs,
                format!("[客户端] 代理已关闭，但部分已有的节点连接未能断开：{error:#}"),
            );
        }
        Ok(())
    }

    pub async fn restore_proxy_mode(&mut self) -> Result<()> {
        use startup::NetworkStage;

        if self.is_remote() {
            return Ok(());
        }
        if let Some(protection) = self.settings.claude_protection.clone() {
            let interactive = !std::env::args_os().any(|arg| arg == "--background");
            self.prepare_protection_tun(interactive, false)
                .await
                .context(NetworkStage("prepare_protection_tun", "准备保护 TUN 失败"))?;
            self.mode(protection.run_mode())
                .await
                .context(NetworkStage(
                    "restore_protection_mode",
                    "恢复保护分流模式失败",
                ))?;
            self.proxy_mode(ProxyMode::Tun)
                .await
                .context(NetworkStage("restore_protection_tun", "恢复保护 TUN 失败"))?;
            #[cfg(target_os = "linux")]
            self.check_protection_tun_routes()
                .await
                .context(NetworkStage("verify_protection_routes", "验证保护路由失败"))?;
            #[cfg(target_os = "macos")]
            self.mac_protection_dns(true)
                .await
                .context(NetworkStage("restore_protection_dns", "恢复保护 DNS 失败"))?;
            self.start_protection_guard();
            append(
                &self.logs,
                format!(
                    "[客户端] 已恢复 Claude 保护；原状态恢复记录保留，使用节点 {}",
                    protection.node
                ),
            );
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        if self.settings.proxy_mode == ProxyMode::System {
            let interactive = !std::env::args_os().any(|arg| arg == "--background");
            self.prepare_mac_system(interactive)
                .await
                .context(NetworkStage("prepare_system_proxy", "准备系统代理失败"))?;
        }
        #[cfg(windows)]
        if self.settings.proxy_mode == ProxyMode::Tun {
            let interactive = !std::env::args_os().any(|arg| arg == "--background");
            self.prepare_windows_tun(interactive, false)
                .await
                .context(NetworkStage("prepare_tun", "准备 TUN 失败"))?;
        }
        #[cfg(target_os = "linux")]
        if self.settings.proxy_mode == ProxyMode::Tun {
            // Background startup must not repeatedly request administrator access.
            let interactive = !std::env::args_os().any(|arg| arg == "--background");
            self.prepare_linux_tun(interactive, false)
                .await
                .context(NetworkStage("prepare_tun", "准备 TUN 失败"))?;
        }
        #[cfg(target_os = "macos")]
        if self.settings.proxy_mode == ProxyMode::Tun {
            let interactive = !std::env::args_os().any(|arg| arg == "--background");
            self.prepare_mac_tun(interactive, false)
                .await
                .context(NetworkStage("prepare_tun", "准备 TUN 失败"))?;
        }
        self.proxy_mode(self.settings.proxy_mode)
            .await
            .context(NetworkStage("apply_proxy_mode", "应用代理模式失败"))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    async fn prepare_mac_system(&self, interactive: bool) -> Result<()> {
        let journal = self.journal();
        tokio::task::spawn_blocking(move || {
            platform::macos::service::ensure_available(interactive)?;
            platform::adopt_owned_proxy(&journal)
        })
        .await??;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    async fn open_mac_tun(
        interactive: bool,
        mut trace: Option<&mut startup::Trace>,
    ) -> Result<platform::macos::tun::Session> {
        if let Some(trace) = trace.as_mut() {
            trace.stage("prepare_network_helper");
        }
        tokio::task::spawn_blocking(move || {
            platform::macos::service::ensure_available(interactive)
        })
        .await??;
        if let Some(trace) = trace {
            trace.stage("prepare_tun_session");
        }
        tokio::task::spawn_blocking(platform::macos::tun::Session::authorize).await?
    }

    #[cfg(target_os = "macos")]
    async fn prepare_mac_tun(&mut self, interactive: bool, refresh: bool) -> Result<()> {
        let choice = self.core_choice();
        let outdated = interactive && choice.needs_authorization();
        if self
            .mac_tun
            .as_ref()
            .is_some_and(|session| session.is_available())
            && !(refresh && outdated)
        {
            return Ok(());
        }
        let previous = self.restart_state().await?.context("请先启动内核")?;
        // Replacing the helper ends its sessions, and a session keeps the core
        // it was opened with, so authorize before opening the new one.
        if outdated {
            self.authorize_running(choice, Some(&previous)).await?;
        }
        self.mac_tun = None;
        let session = Self::open_mac_tun(interactive, None).await?;
        self.stop().await?;
        self.mac_tun = Some(session);
        if let Err(error) = self.resume(&previous).await {
            self.stop_process().await?;
            self.mac_tun = None;
            self.resume(&previous)
                .await
                .context("TUN 授权失败后恢复原内核失败")?;
            return Err(error.context("TUN 授权后内核重启失败，已恢复原模式"));
        }
        Ok(())
    }

    #[cfg(windows)]
    async fn ensure_windows_service(&self, interactive: bool) -> Result<()> {
        let helper = self
            .resources
            .parent()
            .context("无法定位 Windows 网络助手")?
            .join("clash-tun-launcher.exe");
        tokio::task::spawn_blocking(move || {
            platform::windows_service::ensure_available(&helper, interactive)
        })
        .await??;
        Ok(())
    }

    #[cfg(windows)]
    async fn prepare_windows_tun(&mut self, interactive: bool, refresh: bool) -> Result<()> {
        let choice = self.core_choice();
        let outdated = interactive && choice.needs_authorization();
        if self.windows_tun && !(refresh && outdated) {
            return Ok(());
        }
        let previous = self.restart_state().await?.context("请先启动内核")?;
        // Complete installation/repair before interrupting the current route.
        // Replacing the core installs a missing helper in the same step.
        if outdated {
            Self::authorize_core(choice).await?;
        }
        self.ensure_windows_service(interactive).await?;
        self.stop().await?;
        self.windows_tun = true;
        if let Err(error) = self.resume(&previous).await {
            self.stop_process().await?;
            self.windows_tun = false;
            self.resume(&previous)
                .await
                .context("服务启动失败后恢复原内核失败")?;
            return Err(error.context("Windows 网络助手启动失败，已恢复原代理模式"));
        }
        append(
            &self.logs,
            "[客户端] Windows 网络服务已接管内核，桌面界面保持普通用户运行",
        );
        Ok(())
    }

    #[cfg(target_os = "linux")]
    async fn prepare_linux_tun(&mut self, interactive: bool, refresh: bool) -> Result<()> {
        platform::check_tun_environment()?;
        let pid = self
            .child
            .as_ref()
            .and_then(Child::id)
            .context("请先启动内核")?;
        let choice = self.core_choice();
        let outdated = choice.needs_authorization();
        if platform::core_has_tun_permissions(pid)? && !(refresh && outdated) {
            return Ok(());
        }
        if !interactive {
            bail!("TUN 需要网络权限，请打开客户端并点击 TUN 模式完成授权");
        }
        let previous = self.restart_state().await?.context("请先启动内核")?;
        // Authorize before interrupting the old core. Cancellation leaves routing intact.
        let core = assets::core_path(&self.resources)?;
        let authorized = tokio::task::spawn_blocking(move || {
            // Replacing the core also grants the launcher in the same prompt.
            if outdated {
                choice.authorize(false)?;
            }
            platform::authorize_tun(&core)
        })
        .await?;
        if let Err(error) = authorized {
            // Without any way to ask, the core approved earlier still works.
            if platform::core_has_tun_permissions(pid)?
                && error.to_string() == platform::NO_AUTHORIZATION_AGENT
            {
                append(
                    &self.logs,
                    "[客户端] 当前会话无法请求管理员授权，TUN 继续使用此前授权的内核",
                );
                return Ok(());
            }
            return Err(error);
        }
        let result = async {
            self.stop().await?;
            self.resume(&previous).await?;
            let pid = self
                .child
                .as_ref()
                .and_then(Child::id)
                .context("内核重启失败")?;
            if !platform::core_has_tun_permissions(pid)? {
                bail!("内核没有获得 TUN 网络权限，请检查文件系统挂载选项与启动环境");
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(error) = result {
            let rollback = async {
                self.stop().await?;
                self.resume(&previous).await
            }
            .await;
            return match rollback {
                Ok(()) => Err(error.context("TUN 授权后重启失败，已恢复原代理模式")),
                Err(rollback) => {
                    Err(error.context(format!("TUN 重启失败，恢复原模式也失败：{rollback:#}")))
                }
            };
        }
        append(
            &self.logs,
            "[客户端] 已授权并重启 mihomo，桌面界面保持普通用户运行",
        );
        Ok(())
    }

    pub async fn mode(&self, mode: &str) -> Result<()> {
        if let Some(remote) = &self.remote {
            return remote
                .request(ControlCommand::Mode { mode: mode.into() })
                .await;
        }
        if !matches!(mode, "rule" | "global" | "direct") {
            bail!("模式无效");
        }
        self.healthy().await?;
        self.api.patch(json!({"mode": mode})).await
    }

    pub async fn system_proxy(&self, enabled: bool) -> Result<()> {
        if let Some(remote) = &self.remote {
            return remote
                .request(ControlCommand::Proxy {
                    mode: if enabled {
                        ProxyMode::System
                    } else {
                        ProxyMode::Off
                    },
                    direct: false,
                })
                .await;
        }
        if enabled {
            self.proxy_mode(ProxyMode::System).await
        } else {
            platform::restore(&self.journal())?;
            Ok(())
        }
    }

    pub async fn tun(&self, enabled: bool) -> Result<()> {
        if let Some(remote) = &self.remote {
            return remote
                .request(ControlCommand::Proxy {
                    mode: if enabled {
                        ProxyMode::Tun
                    } else {
                        ProxyMode::Off
                    },
                    direct: false,
                })
                .await;
        }
        if enabled {
            return self.proxy_mode(ProxyMode::Tun).await;
        }
        self.healthy().await?;
        self.set_tun_state(false).await
    }

    pub async fn proxy_mode(&self, mode: ProxyMode) -> Result<()> {
        if let Some(remote) = &self.remote {
            return remote
                .request(ControlCommand::Proxy {
                    mode,
                    direct: false,
                })
                .await;
        }
        if mode == ProxyMode::Off && !self.running() {
            platform::restore(&self.journal())?;
            return Ok(());
        }
        self.healthy().await?;
        crate::proxy::select(self, mode).await
    }

    async fn set_tun_state(&self, enabled: bool) -> Result<()> {
        #[cfg(target_os = "macos")]
        if !enabled {
            self.mac_protection_dns(false).await?;
        }
        #[cfg(target_os = "linux")]
        if enabled {
            platform::check_tun_environment()?;
            let pid = self
                .child
                .as_ref()
                .and_then(Child::id)
                .context("请先启动内核")?;
            if !platform::core_has_tun_permissions(pid)? {
                bail!("mihomo 缺少 TUN 网络权限，请点击 TUN 模式完成授权");
            }
        }
        #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
        let config = self.apply_tun_switch(enabled).await?;
        #[cfg(target_os = "linux")]
        if enabled {
            if config["ipv6"].as_bool() == Some(true)
                && crate::platform::host_network::ipv6_tun_configured(&config) == Some(false)
            {
                append(
                    &self.logs,
                    "[客户端] TUN 未配置 IPv6 地址（tun_ipv6_not_configured）；IPv6 接管尚未建立",
                );
            }
            self.check_tun_routes(&config, false).await?;
        }
        Ok(())
    }

    /// Switch TUN and return the configuration the core reports afterwards.
    async fn apply_tun_switch(&self, enabled: bool) -> Result<Value> {
        // Linux releases a closed TUN device slightly later. Until then the
        // core cannot reopen it (EBUSY), yet the request itself succeeds.
        let mut retries = if cfg!(target_os = "linux") && enabled {
            5
        } else {
            0
        };
        loop {
            self.api
                .patch(json!({"tun":{"enable":enabled}}))
                .await
                .context("TUN 切换失败；请确认内核拥有创建虚拟网卡及修改路由的权限")?;
            let config: Value = self.api.get("configs").await?;
            if config["tun"]["enable"].as_bool() == Some(enabled) {
                return Ok(config);
            }
            if retries == 0 {
                bail!("TUN 状态未生效，请查看内核日志和权限");
            }
            retries -= 1;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    #[cfg(target_os = "macos")]
    async fn mac_protection_dns(&self, enabled: bool) -> Result<()> {
        let port = if enabled {
            Some(
                self.settings
                    .claude_protection
                    .as_ref()
                    .and_then(|protection| protection.mac_dns_port)
                    .context("保护 DNS 本机端口缺失，请重新开启保护")?,
            )
        } else {
            None
        };
        tokio::task::spawn_blocking(move || platform::macos::service::protection_dns_at(port))
            .await??;
        Ok(())
    }

    pub fn set_logs(&mut self, enabled: bool) {
        if self.is_remote() {
            return;
        }
        let enabled = enabled
            || self
                .external_logs_until
                .is_some_and(|deadline| deadline > Instant::now());
        if !enabled {
            if let Some(handle) = self.log_pump.take() {
                handle.abort();
                stream(|s| s.stopped());
            }
            return;
        }
        if !self.running() || self.log_pump.is_some() {
            return;
        }
        let api = self.api.clone();
        let logs = self.logs.clone();
        self.log_pump = Some(tokio::spawn(async move {
            loop {
                match api.logs().await {
                    Ok(response) => {
                        stream(|s| s.opened());
                        let mut chunks = response.bytes_stream();
                        let mut frames = LogFrames::default();
                        loop {
                            match chunks.next().await {
                                Some(Ok(chunk)) => {
                                    stream(|s| {
                                        s.last_received_at =
                                            Some(clash_client_core::support::timestamp())
                                    });
                                    frames.push_core_events(&chunk, &logs);
                                }
                                end => {
                                    stream(|s| {
                                        s.failed(if end.is_none() { "eof" } else { "read" })
                                    });
                                    break;
                                }
                            }
                        }
                    }
                    Err(_) => stream(|s| s.failed("connect")),
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }));
    }

    pub fn clear_logs(&self) -> Result<()> {
        if let Some(remote) = &self.remote {
            let _: Value = remote.call(ControlCommand::Logs { clear: true })?;
            return Ok(());
        }
        self.logs
            .lock()
            .map_err(|_| anyhow::anyhow!("日志缓冲区不可用"))?
            .clear();
        Ok(())
    }
    pub fn record_failure(&self, error: &str) {
        if let Some(remote) = &self.remote {
            let _: Result<Value> = remote.call(ControlCommand::RecordFailure {
                message: error.into(),
            });
            return;
        }
        append(
            &self.logs,
            format!(
                "[客户端] 操作失败：{}",
                error.replace(&self.settings.secret, "[密钥]")
            ),
        );
    }
    pub(crate) fn subscription_error(&mut self, stage: &'static str, error: &anyhow::Error) {
        let (message, critical) = clash_client_core::subscription::scheduled_failure(stage, error);
        self.record_failure(&message);
        self.subscription_failure_revision = self.subscription_failure_revision.wrapping_add(1);
        self.subscription_failure = Some(clash_client_core::subscription::UpdateFailure {
            revision: self.subscription_failure_revision,
            message,
            critical,
        });
    }
    /// Clone the endpoint so diagnostic I/O does not hold the engine lock.
    pub fn diagnostic_remote(&self) -> Option<crate::control::Remote> {
        self.remote.clone()
    }
    pub fn log_snapshot(&self) -> Result<Vec<String>> {
        if let Some(remote) = &self.remote {
            return remote.call(ControlCommand::Logs { clear: false });
        }
        Ok(self
            .logs
            .lock()
            .map_err(|_| anyhow::anyhow!("日志缓冲区不可用"))?
            .iter()
            .map(|line| line.to_string())
            .collect())
    }

    pub fn export_logs(&self) -> Result<PathBuf> {
        if let Some(remote) = &self.remote {
            return remote.call(ControlCommand::ExportLogs);
        }
        let path = self.store.root.join("logs-export.txt");
        let logs = self
            .logs
            .lock()
            .map_err(|_| anyhow::anyhow!("日志缓冲区不可用"))?;
        atomic_write(
            &path,
            logs.iter()
                .map(|line| line.as_ref())
                .collect::<Vec<_>>()
                .join("\n")
                .as_bytes(),
        )?;
        Ok(path)
    }

    fn clear_header_path(&self) {
        if let Some(root) = self.node_root.lock().expect("header route lock").as_mut() {
            root.manual_path = None;
        }
    }

    async fn current_route(&self, mode: &str, proxies: &Proxies) -> Result<Option<Vec<String>>> {
        if let Some(protection) = &self.settings.claude_protection {
            return Ok(Some(vec![protection.node.clone()]));
        }
        let default = if mode == "rule" {
            self.default_route()?
        } else {
            String::new()
        };
        let mut name = crate::active_route::start(mode, &default).to_owned();
        if !proxies.proxies.is_empty() {
            self.clear_header_path();
            return Ok(crate::active_route::path_from_snapshot(&name, proxies));
        }
        let mut manual = mode == "rule";
        if manual {
            let mut cache = self.node_root.lock().expect("header route lock");
            if let Some(root) = cache.as_mut() {
                if let Some((at, path)) = &root.manual_path
                    && at.elapsed() < Duration::from_secs(5)
                {
                    return Ok(Some(path.clone()));
                }
                root.manual_path = None;
            }
        } else {
            self.clear_header_path();
        }
        let mut visited = std::collections::BTreeSet::new();
        let mut path = Vec::new();
        loop {
            if path.len() >= crate::active_route::MAX_DEPTH {
                return Ok(None);
            }
            if crate::active_route::terminal(&name) {
                path.push(name);
                break;
            }
            if !visited.insert(name.clone()) {
                return Ok(None);
            }
            path.push(name.clone());
            let Some(proxy) = self.api.proxy_selection(&name).await? else {
                return Ok((visited.len() > 1).then_some(path));
            };
            if proxy.now.is_empty() {
                manual &= !matches!(
                    proxy.kind.as_str(),
                    "Selector" | "URLTest" | "Fallback" | "LoadBalance"
                );
                break;
            }
            // URLTest, Fallback and other automatic groups may change without a user action.
            manual &= proxy.kind == "Selector";
            name = proxy.now;
        }
        if manual && let Some(root) = self.node_root.lock().expect("header route lock").as_mut() {
            root.manual_path = Some((Instant::now(), path.clone()));
        }
        Ok(Some(path))
    }

    pub async fn poll(&mut self, scope: Scope) -> Result<Snapshot> {
        self.poll_with_header(scope, false).await
    }

    pub async fn poll_with_header(&mut self, scope: Scope, header: bool) -> Result<Snapshot> {
        if self.is_remote() {
            return self.remote_poll(scope, header).await;
        }
        let mut snapshot = Snapshot {
            subscription_failure: self.subscription_failure.clone(),
            ..Snapshot::default()
        };
        if let Some(child) = &mut self.child
            && let Some(status) = child.try_wait()?
        {
            self.child = None;
            self.protection_guard = None;
            self.last_totals = None;
            self.version.clear();
            self.external_logs_until = None;
            self.set_logs(false);
            for mut reader in self.readers.drain(..) {
                if tokio::time::timeout(Duration::from_millis(200), &mut reader)
                    .await
                    .is_err()
                {
                    reader.abort();
                }
            }
            #[cfg(unix)]
            let signal = {
                use std::os::unix::process::ExitStatusExt;
                status.signal()
            };
            #[cfg(not(unix))]
            let signal: Option<i32> = None;
            let restore = async {
                #[cfg(target_os = "macos")]
                self.mac_protection_dns(false).await?;
                platform::restore(&self.journal())
            }
            .await;
            let lines = self.log_snapshot().unwrap_or_default();
            let record = diagnostics::record_exit(
                json!({"kind":"unexpected","started_at":self.launched_at.take(),
                "code":status.code(),"signal":signal,"network_restore":match &restore{
                    Ok(true)=>"restored",Ok(false)=>"unchanged",Err(_)=>"failed"
                },"restore_cause":restore.as_ref().err().map(diagnostics::cause),
                "recent_errors":diagnostics::error_tail(lines.iter().map(String::as_str)),
                "recent_log_events":diagnostics::log_events(lines.iter().map(String::as_str))}),
            );
            if atomic_write(
                &self.store.root.join("core-exit.json"),
                record.to_string().as_bytes(),
            )
            .is_err()
            {
                append(&self.logs, "[客户端] 无法保存内核退出记录");
            }
            restore.context("内核意外退出，恢复网络设置失败")?;
            append(
                &self.logs,
                format!("[客户端] 内核意外退出：{status}，已尝试恢复系统代理"),
            );
        }
        snapshot.running = self.running();
        if scope == Scope::Claude {
            snapshot.claude_guard = self.protection_guard.as_ref().map(|guard| guard.snapshot());
        }
        #[cfg(target_os = "macos")]
        if (header || scope == Scope::Claude) && self.running() {
            let error = if let Some(port) = self
                .settings
                .claude_protection
                .as_ref()
                .and_then(|protection| protection.mac_dns_port)
            {
                tokio::task::spawn_blocking(move || {
                    platform::macos::service::check_protection_dns(port)
                })
                .await?
                .err()
                .map(|error| format!("{error:#}"))
            } else {
                None
            };
            if let Some(error) = &error {
                if self.mac_dns_error.as_ref() != Some(error) {
                    self.record_failure(error);
                }
                let guard = snapshot.claude_guard.get_or_insert_with(Default::default);
                guard.connected = false;
                guard.error = error.clone();
            }
            self.mac_dns_error = error;
        }
        snapshot.system_proxy = platform::is_owned(&self.journal())?;
        self.set_logs(scope == Scope::Logs);
        if scope == Scope::Logs {
            snapshot.logs = self
                .logs
                .lock()
                .map(|l| l.iter().cloned().collect())
                .unwrap_or_default();
        }
        if !snapshot.running {
            snapshot.protection_status = clash_client_core::protection::status::Status::observe(
                self.settings.claude_protection.is_some(),
                false,
                false,
                false,
                None,
            );
            return Ok(snapshot);
        }
        snapshot.version = self.version.clone();
        let config: ConfigStatus = self.api.get("configs").await?;
        snapshot.mode = if config.mode.is_empty() {
            "rule".into()
        } else {
            self.chosen_mode(&config.mode).into()
        };
        snapshot.tun = config.tun.enable;
        if self.settings.claude_protection.is_some() {
            snapshot.protection_status = self.protection_guard.as_ref().map_or_else(
                || {
                    clash_client_core::protection::status::Status::observe(
                        true,
                        false,
                        snapshot.running,
                        snapshot.tun,
                        None,
                    )
                },
                |guard| guard.status(snapshot.running, snapshot.tun),
            );
            #[cfg(target_os = "macos")]
            if let Some(error) = &self.mac_dns_error {
                snapshot.protection_status = clash_client_core::protection::status::Status {
                    state: clash_client_core::protection::status::State::Error,
                    message: error.clone(),
                };
            }
        }
        if matches!(scope, Scope::Home | Scope::Connections) || self.settings.tray_speed {
            if scope == Scope::Home {
                let preview: crate::api::ConnectionPreview = self.api.get("connections").await?;
                snapshot.connection_count = preview.count;
                snapshot.connections = preview.connections;
            } else if scope != Scope::Connections {
                let stats: ConnectionStats = self.api.get("connections").await?;
                snapshot.connection_count = stats.count;
                snapshot.connections.upload_total = stats.upload_total;
                snapshot.connections.download_total = stats.download_total;
            } else {
                snapshot.connections = self.api.get("connections").await?;
                snapshot.connection_count = snapshot.connections.connections.len();
            }
            let now = Instant::now();
            if matches!(scope, Scope::Home | Scope::Connections) {
                snapshot.connections_sampled_at = Some(now);
            }
            let up = snapshot.connections.upload_total;
            let down = snapshot.connections.download_total;
            if let Some((last, old_up, old_down)) = self.last_totals {
                let seconds = now.duration_since(last).as_secs_f64().max(0.001);
                snapshot.upload_rate = (up.saturating_sub(old_up) as f64 / seconds) as u64;
                snapshot.download_rate = (down.saturating_sub(old_down) as f64 / seconds) as u64;
            }
            self.last_totals = Some((now, up, down));
        }
        if scope == Scope::Proxies {
            snapshot.proxies = self.api.get("proxies").await?;
            let route = self.default_route().ok();
            snapshot.active_group = route.as_deref().and_then(|route| {
                crate::active_route::group(&snapshot.mode, route, &snapshot.proxies)
                    .map(str::to_owned)
            });
            snapshot.route_group = route.as_deref().and_then(|route| {
                crate::active_route::group("rule", route, &snapshot.proxies).map(str::to_owned)
            });
        }
        if scope == Scope::Rules {
            snapshot.rules = self.api.get("rules").await?;
        }
        if header {
            // Header failures do not erase useful page data or report a core
            // failure. Hidden-window polling does not request any node details.
            snapshot.active_route = tokio::time::timeout(
                Duration::from_millis(900),
                self.current_route(&snapshot.mode, &snapshot.proxies),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .flatten();
            snapshot.active_node = snapshot
                .active_route
                .as_ref()
                .and_then(|route| route.last().cloned());
        }
        Ok(snapshot)
    }
}

impl crate::proxy::Backend for Engine {
    async fn tun_enabled(&self) -> Result<bool> {
        let config: Value = self.api.get("configs").await?;
        Ok(config["tun"]["enable"].as_bool().unwrap_or(false))
    }
    fn system_enabled(&self) -> Result<bool> {
        platform::is_owned(&self.journal())
    }
    async fn set_tun(&self, enabled: bool) -> Result<()> {
        self.set_tun_state(enabled).await
    }
    fn set_system(&self, enabled: bool) -> Result<()> {
        if enabled {
            platform::restore(&self.journal())?;
            platform::enable(&self.journal(), self.settings.mixed_port)
        } else {
            platform::restore(&self.journal())?;
            Ok(())
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if self.is_remote() || self._instance_lock.is_none() {
            return;
        }
        // Best-effort recovery also covers initialization/runtime errors. A failed
        // restore leaves its journal for the next launch.
        let _ = platform::restore(&self.journal());
        #[cfg(target_os = "macos")]
        let _ = platform::macos::service::protection_dns(false);
        if let Some(handle) = self.log_pump.take() {
            handle.abort();
        }
        for handle in &self.readers {
            handle.abort();
        }
        if let Some(child) = &mut self.child {
            #[cfg(target_os = "macos")]
            if let Some(pid) = child.id() {
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = child.start_kill();
        }
    }
}

fn validation_error_detail(error: &str) -> &str {
    let error = error.trim();
    if error.is_empty() {
        return "内核未返回错误详情";
    }
    let start = error.char_indices().rev().nth(2047).map_or(0, |(i, _)| i);
    &error[start..]
}

#[cfg(all(test, target_os = "linux"))]
mod startup_tests {
    use super::*;

    fn startup_resources(resources: &std::path::Path, version: &str, data: &[u8]) {
        std::fs::create_dir_all(resources).unwrap();
        std::fs::write(resources.join("mihomo"), b"fixture").unwrap();
        std::fs::write(
            resources.join("default.yaml"),
            include_bytes!("../../../../resources/default.yaml"),
        )
        .unwrap();
        let files = assets::GEO_FILES
            .iter()
            .map(|name| {
                let path = resources.join(name);
                std::fs::write(&path, data).unwrap();
                let (sha256, size) = assets::hash_file(&path).unwrap();
                assets::GeoFile {
                    name: (*name).into(),
                    source: String::new(),
                    sha256,
                    size,
                }
            })
            .collect();
        let manifest = assets::GeoManifest {
            version: version.into(),
            updated: 0,
            installed_at: None,
            files,
        };
        std::fs::write(
            resources.join(assets::MANIFEST),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn cold_backend_after_an_app_upgrade_uses_the_newer_geo_bundle() {
        use clash_client_core::protection::{Previous, Protection};

        let directory = tempfile::tempdir().unwrap();
        let resources = directory.path().join("resources");
        let store = Store::at(directory.path().join("data")).unwrap();
        let old = "latest | 2026-11-25T00:00:00Z";
        let new = "latest | 2026-11-26T00:00:00Z";
        startup_resources(&resources, old, b"old data");
        let engine = Engine::with_resources(store.clone(), resources.clone()).unwrap();
        assert_eq!(engine.geo_manifest.version, old);
        let mut settings = engine.settings.clone();
        drop(engine);

        startup_resources(&resources, new, b"new data");
        settings.claude_protection = Some(Arc::new(Protection::new(
            settings.active_profile.clone().unwrap(),
            "fixture".into(),
            Previous {
                mode: "rule".into(),
                proxy_mode: ProxyMode::Off,
                selectors: Default::default(),
            },
        )));
        store.save_settings(&settings).unwrap();
        let engine = Engine::with_resources(store.clone(), resources.clone()).unwrap();
        assert_eq!(engine.geo_manifest.version, old);
        assert_eq!(assets::verify_geo(&store.runtime()).unwrap().version, old);
        drop(engine);

        settings.claude_protection = None;
        store.save_settings(&settings).unwrap();
        let engine = Engine::with_resources(store.clone(), resources.clone()).unwrap();
        assert_eq!(engine.geo_manifest.version, new);
        assert_eq!(assets::verify_geo(&store.runtime()).unwrap().version, new);
        drop(engine);

        startup_resources(&resources, old, b"old data");
        let engine = Engine::with_resources(store.clone(), resources).unwrap();
        assert_eq!(engine.geo_manifest.version, new);
        assert_eq!(assets::verify_geo(&store.runtime()).unwrap().version, new);
    }

    #[test]
    fn missing_empty_or_invalid_profile_index_preserves_the_active_subscription() {
        let directory = tempfile::tempdir().unwrap();
        let resources = directory.path().join("resources");
        startup_resources(&resources, "fixture", b"fixture");
        let store = Store::at(directory.path().join("data")).unwrap();
        let mut engine = Engine::with_resources(store.clone(), resources.clone()).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let profile = store.profile_path(&id).unwrap();
        let raw = b"proxies: []\nrules: ['MATCH,DIRECT']\n";
        std::fs::write(&profile, raw).unwrap();
        engine.profiles.push(Profile {
            builtin: false,
            id: id.clone(),
            name: "Fixture".into(),
            source: String::new(),
            updated: 0,
            usage: None,
        });
        engine.settings.active_profile = Some(id.clone());
        store.save_profiles(&engine.profiles).unwrap();
        store.save_settings(&engine.settings).unwrap();
        drop(engine);
        let settings = store.root.join("settings.json");
        let index = store.root.join("profiles.json");
        let runtime = store.runtime().join("config.yaml");
        std::fs::write(&runtime, b"existing runtime").unwrap();
        let settings_bytes = std::fs::read(&settings).unwrap();
        let index_bytes = std::fs::read(&index).unwrap();
        let mut incomplete_records: Vec<serde_json::Value> =
            serde_json::from_slice(&index_bytes).unwrap();
        incomplete_records.retain(|record| record["id"] != id);
        let incomplete_index = serde_json::to_vec(&incomplete_records).unwrap();
        for record in &mut incomplete_records {
            record.as_object_mut().unwrap().remove("builtin");
        }
        let incomplete_legacy_index = serde_json::to_vec(&incomplete_records).unwrap();

        for (contents, reason) in [
            (None, "当前订阅已丢失"),
            (Some(b"[]".as_slice()), "当前订阅已丢失"),
            (Some(incomplete_index.as_slice()), "当前订阅已丢失"),
            (Some(incomplete_legacy_index.as_slice()), "当前订阅已丢失"),
            (Some(b"[{invalid index".as_slice()), "订阅索引格式错误"),
        ] {
            match contents {
                Some(bytes) => std::fs::write(&index, bytes).unwrap(),
                None => std::fs::remove_file(&index).unwrap(),
            }
            let error = Engine::with_resources(store.clone(), resources.clone())
                .err()
                .expect("an active subscription without its index must not be replaced");
            assert!(error.to_string().contains(reason), "{error:#}");
            assert_eq!(std::fs::read(&settings).unwrap(), settings_bytes);
            assert_eq!(std::fs::read(&profile).unwrap(), raw);
            assert_eq!(std::fs::read(&runtime).unwrap(), b"existing runtime");
            match contents {
                Some(bytes) => assert_eq!(std::fs::read(&index).unwrap(), bytes),
                None => assert!(!index.exists()),
            }
            std::fs::write(&index, &index_bytes).unwrap();
            let restored = Engine::with_resources(store.clone(), resources.clone()).unwrap();
            assert_eq!(
                restored.settings.active_profile.as_deref(),
                Some(id.as_str())
            );
        }
        let mut without_selection = store.load_settings().unwrap();
        without_selection.active_profile = None;
        store.save_settings(&without_selection).unwrap();
        std::fs::write(&index, &incomplete_index).unwrap();
        let restored = Engine::with_resources(store.clone(), resources).unwrap();
        assert_eq!(restored.settings.active_profile, None);
        assert_eq!(std::fs::read(&profile).unwrap(), raw);
        assert_eq!(std::fs::read(&runtime).unwrap(), b"existing runtime");
    }
}

#[cfg(test)]
mod memory_tests {
    use super::*;

    #[tokio::test]
    async fn a_stopped_core_saves_proxy_off_even_when_the_profile_is_broken() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store {
            root: temp.path().into(),
        };
        let mut engine = test_support::fixture(store.clone());
        let id = uuid::Uuid::new_v4().to_string();
        let path = store.profile_path(&id).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "proxies: [").unwrap();
        engine.settings.active_profile = Some(id);
        engine.settings.proxy_mode = ProxyMode::Tun;
        let settings = Settings {
            proxy_mode: ProxyMode::Off,
            proxy_off_direct: true,
            ..engine.settings.clone()
        };
        assert!(settings.routes_direct() && !engine.settings.routes_direct());

        engine.save_settings(settings).await.unwrap();
        assert!(engine.settings.routes_direct());
        assert!(store.load_settings().unwrap().routes_direct());
    }

    #[tokio::test]
    async fn changing_the_mode_closes_connections_that_kept_the_old_route() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let temp = tempfile::tempdir().unwrap();
        let mut engine = test_support::fixture(Store {
            root: temp.path().into(),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        engine.settings.controller_port = listener.local_addr().unwrap().port();
        engine.api = Api::new(&engine.settings).unwrap();
        let server = tokio::spawn(async move {
            // Selecting the current mode again must leave connections alone.
            for (query, body) in [
                ("GET /configs ", r#"{"mode":"global"}"#),
                ("GET /version ", "{}"),
                ("PATCH /configs ", "{}"),
                ("DELETE /connections ", "{}"),
                ("GET /configs ", r#"{"mode":"rule"}"#),
                ("GET /version ", "{}"),
                ("PATCH /configs ", "{}"),
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                loop {
                    let mut chunk = [0; 1024];
                    let n = socket.read(&mut chunk).await.unwrap();
                    assert_ne!(n, 0);
                    bytes.extend_from_slice(&chunk[..n]);
                    if bytes.windows(4).any(|value| value == b"\r\n\r\n")
                        && (!query.starts_with("PATCH") || bytes.ends_with(b"}"))
                    {
                        break;
                    }
                }
                assert!(
                    bytes.starts_with(query.as_bytes()),
                    "expected {query}, got {}",
                    String::from_utf8_lossy(&bytes)
                );
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            }
        });
        engine.select_mode("rule").await.unwrap();
        engine.select_mode("rule").await.unwrap();
        assert_eq!(engine.settings.run_mode, "rule");
        server.await.unwrap();
    }

    /// Answers TUN switches with the given states and counts the requests.
    #[cfg(target_os = "linux")]
    async fn switch_tun(enabled: bool, states: &'static [bool]) -> (Result<Value>, usize) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let temp = tempfile::tempdir().unwrap();
        let mut engine = test_support::fixture(Store {
            root: temp.path().into(),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        engine.settings.controller_port = listener.local_addr().unwrap().port();
        engine.api = Api::new(&engine.settings).unwrap();
        let switches = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = switches.clone();
        let server = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                loop {
                    let mut chunk = [0; 1024];
                    let n = socket.read(&mut chunk).await.unwrap();
                    assert_ne!(n, 0);
                    bytes.extend_from_slice(&chunk[..n]);
                    if bytes.windows(4).any(|value| value == b"\r\n\r\n")
                        && (!bytes.starts_with(b"PATCH") || bytes.ends_with(b"}"))
                    {
                        break;
                    }
                }
                let body = if bytes.starts_with(b"PATCH /configs ") {
                    seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    "{}".into()
                } else {
                    assert!(bytes.starts_with(b"GET /configs "));
                    let count = seen.load(std::sync::atomic::Ordering::SeqCst);
                    let state = states[(count - 1).min(states.len() - 1)];
                    json!({"tun":{"enable":state}}).to_string()
                };
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            }
        });
        let result = engine.apply_tun_switch(enabled).await;
        server.abort();
        (result, switches.load(std::sync::atomic::Ordering::SeqCst))
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn reopening_tun_waits_for_the_previous_device_to_be_released() {
        let (result, switches) = switch_tun(true, &[false, true]).await;
        assert_eq!(result.unwrap()["tun"]["enable"], true);
        assert_eq!(switches, 2);

        // A core that never opens TUN is still reported, and turning TUN off
        // is not repeated.
        let (result, switches) = switch_tun(true, &[false]).await;
        assert!(result.unwrap_err().to_string().contains("TUN 状态未生效"));
        assert_eq!(switches, 6);
        let (result, switches) = switch_tun(false, &[true]).await;
        assert!(result.is_err());
        assert_eq!(switches, 1);
    }

    #[tokio::test]
    async fn header_caches_manual_paths_until_selection_or_reload_but_tracks_automatic_groups() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let temp = tempfile::tempdir().unwrap();
        let mut engine = test_support::fixture(Store {
            root: temp.path().into(),
        });
        let config = engine.store.runtime().join("config.yaml");
        atomic_write(&config, b"rules: [\"MATCH,Group\"]").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        engine.settings.controller_port = listener.local_addr().unwrap().port();
        engine.api = Api::new(&engine.settings).unwrap();
        let server = tokio::spawn(async move {
            for (query, body) in [
                ("GET /proxies/Group ", r#"{"type":"Selector","now":"A"}"#),
                ("GET /proxies/A ", r#"{"type":"ss"}"#),
                ("PUT /proxies/Group ", "{}"),
                (
                    "GET /connections ",
                    r#"{"connections":[{"id":"a","chains":["A","Group"]}]}"#,
                ),
                ("DELETE /connections/a ", "{}"),
                (
                    "GET /proxies/Group ",
                    r#"{"type":"Selector","now":"DIRECT"}"#,
                ),
                ("GET /proxies/Auto ", r#"{"type":"URLTest","now":"DIRECT"}"#),
                ("GET /proxies/Auto ", r#"{"type":"URLTest","now":"REJECT"}"#),
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                loop {
                    let mut chunk = [0; 1024];
                    let n = socket.read(&mut chunk).await.unwrap();
                    assert_ne!(n, 0);
                    bytes.extend_from_slice(&chunk[..n]);
                    if bytes.windows(4).any(|value| value == b"\r\n\r\n")
                        && (!query.starts_with("PUT") || bytes.ends_with(b"}"))
                    {
                        break;
                    }
                }
                assert!(bytes.starts_with(query.as_bytes()));
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            }
        });
        let proxies = Proxies::default();
        for _ in 0..3 {
            assert_eq!(
                engine
                    .current_route("rule", &proxies)
                    .await
                    .unwrap()
                    .unwrap(),
                ["Group", "A"]
            );
        }
        engine.select_node("Group", "DIRECT").await.unwrap();
        assert_eq!(
            engine
                .current_route("rule", &proxies)
                .await
                .unwrap()
                .unwrap(),
            ["Group", "DIRECT"]
        );
        atomic_write(&config, b"rules: [\"MATCH,Auto\"]").unwrap();
        engine.node_root.lock().unwrap().take();
        for leaf in ["DIRECT", "REJECT"] {
            assert_eq!(
                engine
                    .current_route("rule", &proxies)
                    .await
                    .unwrap()
                    .unwrap(),
                ["Auto", leaf]
            );
        }
        server.await.unwrap();
    }

    #[test]
    fn startup_waits_for_the_disabled_tun_configuration_after_listeners_bind() {
        let mut config = json!({"mixed-port": 7897});
        assert!(!startup_config_ready(&config, 7897));
        config["tun"] = json!({
            "enable": false, "auto-route": false, "auto-detect-interface": false
        });
        assert!(!startup_config_ready(&config, 7897));
        config["tun"]["auto-route"] = true.into();
        assert!(!startup_config_ready(&config, 7897));
        config["tun"]["auto-detect-interface"] = true.into();
        assert!(startup_config_ready(&config, 7897));
        assert!(!startup_config_ready(&config, 7898));
        config["tun"]["enable"] = true.into();
        assert!(!startup_config_ready(&config, 7897));
    }

    #[test]
    fn protection_disables_the_direct_download_listener() {
        let mut settings = Settings::default();
        assert!(needs_direct_listener(&settings));
        assert!(!protection_pauses_network(&settings));
        settings.claude_protection =
            Some(Arc::new(clash_client_core::protection::Protection::new(
                uuid::Uuid::nil().to_string(),
                "Node".into(),
                clash_client_core::protection::Previous {
                    mode: "rule".into(),
                    proxy_mode: ProxyMode::Off,
                    selectors: Vec::new(),
                },
            )));
        assert!(!needs_direct_listener(&settings));
        assert!(protection_pauses_network(&settings));
        assert_eq!(settings.download_ports().direct, 0);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn mac_port_probe_reuses_closed_connections_and_rejects_live_listeners() {
        let listener = mac_port_probe(0).unwrap();
        let address = listener.local_addr().unwrap();
        assert!(mac_port_probe(address.port()).is_err());
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        drop(server);
        assert_eq!(client.read(&mut [0; 1]).await.unwrap(), 0);
        drop(client);
        drop(listener);
        let rebound = mac_port_probe(address.port()).unwrap();
        assert!(mac_port_probe(address.port()).is_err());
        drop(rebound);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn mac_port_wait_rejects_a_real_listener_without_waiting() {
        let listener = mac_port_probe(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            wait_for_mac_port(port, &logs, Duration::ZERO),
        )
        .await
        .expect("an active listener must not trigger the TIME_WAIT delay");
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
        assert!(logs.lock().unwrap().is_empty());
        drop(listener);
        wait_for_mac_port(port, &logs, Duration::ZERO)
            .await
            .unwrap();
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn mac_update_port_grace_waits_for_exit_but_remains_bounded() {
        let listener = mac_port_probe(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        let closing = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            drop(listener);
        });
        wait_for_mac_port(port, &logs, Duration::from_secs(1))
            .await
            .unwrap();
        closing.await.unwrap();
        let _listener = mac_port_probe(port).unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            wait_for_mac_port(port, &logs, Duration::from_millis(100)),
        )
        .await
        .unwrap();
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn mac_port_wait_retries_inconclusive_connections_until_bind_succeeds() {
        use std::io::{Error, ErrorKind};
        for kind in [
            ErrorKind::ConnectionReset,
            ErrorKind::TimedOut,
            ErrorKind::AddrNotAvailable,
        ] {
            let mut probes = 0;
            let logs = Arc::new(Mutex::new(VecDeque::new()));
            wait_for_mac_port_state(
                12345,
                &logs,
                Duration::ZERO,
                Duration::from_secs(3),
                || {
                    probes += 1;
                    if probes < 3 {
                        Err(Error::from(ErrorKind::AddrInUse))
                    } else {
                        Ok(())
                    }
                },
                || std::future::ready(Err(Error::from(kind))),
            )
            .await
            .unwrap();
            assert_eq!(probes, 3);
            assert_eq!(logs.lock().unwrap().len(), 1);
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn mac_port_wait_retries_a_connection_timeout_until_bind_succeeds() {
        let mut probes = 0;
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        tokio::time::timeout(
            Duration::from_secs(3),
            wait_for_mac_port_state(
                12345,
                &logs,
                Duration::ZERO,
                Duration::from_secs(3),
                || {
                    probes += 1;
                    if probes < 3 {
                        Err(std::io::ErrorKind::AddrInUse.into())
                    } else {
                        Ok(())
                    }
                },
                std::future::pending::<std::io::Result<()>>,
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(probes, 3);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn mac_port_wait_allows_closed_listener_states_after_shutdown_grace() {
        let mut probes = 0;
        let mut connections = 0;
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        wait_for_mac_port_state(
            12345,
            &logs,
            Duration::from_millis(100),
            Duration::from_secs(3),
            || {
                probes += 1;
                if probes < 3 {
                    Err(std::io::ErrorKind::AddrInUse.into())
                } else {
                    Ok(())
                }
            },
            || {
                connections += 1;
                std::future::ready(if connections == 1 {
                    Ok(())
                } else {
                    Err(std::io::ErrorKind::ConnectionRefused.into())
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(probes, 3);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn mac_update_port_grace_stays_bounded_when_a_listener_stops_responding() {
        let mut connections = 0;
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            wait_for_mac_port_state(
                12345,
                &logs,
                Duration::from_millis(100),
                Duration::from_secs(3),
                || Err(std::io::ErrorKind::AddrInUse.into()),
                || {
                    connections += 1;
                    let first = connections == 1;
                    async move {
                        if first {
                            Ok(())
                        } else {
                            std::future::pending::<std::io::Result<()>>().await
                        }
                    }
                },
            ),
        )
        .await
        .unwrap();
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn mac_port_wait_stays_bounded_when_connections_remain_inconclusive() {
        let logs = Arc::new(Mutex::new(VecDeque::new()));
        let error = tokio::time::timeout(
            Duration::from_secs(2),
            wait_for_mac_port_state(
                12345,
                &logs,
                Duration::ZERO,
                Duration::from_millis(100),
                || Err(std::io::ErrorKind::AddrInUse.into()),
                std::future::pending::<std::io::Result<()>>,
            ),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
        assert!(error.to_string().contains("连接超时"));
        assert!(logs.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn validation_output_is_drained_after_capture_limit() {
        use tokio::io::AsyncWriteExt;
        let (reader, mut writer) = tokio::io::duplex(64);
        let producer = tokio::spawn(async move {
            writer
                .write_all(&vec![b'x'; LOG_FRAME_LIMIT * 3])
                .await
                .unwrap();
        });
        let captured = capture_output(reader).await.unwrap();
        producer.await.unwrap();
        assert_eq!(captured.len(), LOG_FRAME_LIMIT);
    }

    #[test]
    fn validation_error_keeps_the_fatal_tail_on_a_utf8_boundary() {
        let message = "启动信息".repeat(2000) + "\n根因：无效代理类型";
        let detail = validation_error_detail(&message);
        assert_eq!(detail.chars().count(), 2048);
        assert!(detail.ends_with("根因：无效代理类型"));
        assert_eq!(validation_error_detail(" \n\r\t"), "内核未返回错误详情");
    }

    #[tokio::test]
    async fn startup_log_observer_captures_known_launcher_errors_without_leaking_core_logs() {
        use tokio::io::AsyncWriteExt;

        let launcher_line = "无法安全打开安装文件 /opt/clash-of-rust/resources/mihomo（当前权限 0111，属主 0:0）：Permission denied (os error 13)；请检查文件权限或重新安装 DEB";
        assert!(is_known_launcher_error(launcher_line));
        assert_eq!(
            startup_hint("listen tcp 127.0.0.1:8000: bind: address already in use secret"),
            Some("监听地址已被占用，请检查端口设置")
        );
        assert_eq!(startup_hint("provider secret"), None);
        assert!(!is_known_launcher_error(
            "level=error msg=\"proxy secret example\""
        ));

        let logs = Arc::new(Mutex::new(std::collections::VecDeque::new()));
        let captured = Arc::new(Mutex::new(None::<String>));
        let (reader, mut writer) = tokio::io::duplex(256);
        let producer = tokio::spawn(async move {
            writer
                .write_all(format!("level=info msg=boot\n{launcher_line}\n").as_bytes())
                .await
                .unwrap();
        });
        let slot = captured.clone();
        let mut remaining = 8usize;
        read_core_logs_observing(reader, logs.clone(), move |line| {
            let trimmed = line.trim();
            if is_known_launcher_error(trimmed) {
                *slot.lock().unwrap() = Some(trimmed.to_owned());
                return false;
            }
            remaining = remaining.saturating_sub(1);
            remaining > 0
        })
        .await;
        producer.await.unwrap();
        assert_eq!(captured.lock().unwrap().as_deref(), Some(launcher_line));
        assert_eq!(logs.lock().unwrap().len(), 2);
    }
}
