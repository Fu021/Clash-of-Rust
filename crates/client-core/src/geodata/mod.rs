//! Portable Geo data validation, downloads and recoverable installation transactions.
use crate::config::{atomic_write, persist_file};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Restore {
    Restored,
    StopFailed,
    FilesFailed,
    RestartFailed,
    ReloadFailed,
}
impl Restore {
    pub fn critical(self) -> bool {
        !matches!(self, Self::Restored)
    }
    pub fn notice(error: &anyhow::Error) -> (String, bool) {
        match error.downcast_ref::<Self>() {
            Some(stage) => (format!("{error:#}"), stage.critical()),
            None => (format!("Geo 更新失败：{error:#}"), false),
        }
    }
}
impl std::fmt::Display for Restore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Restored => "Geo 更新失败，已恢复旧数据",
            Self::FilesFailed => "Geo 更新失败，恢复旧文件也失败",
            Self::StopFailed => "Geo 回滚时停止内核失败",
            Self::RestartFailed => "Geo 文件已恢复，但内核重新启动失败",
            Self::ReloadFailed => "Geo 文件已恢复，但旧内核配置重载失败",
        })
    }
}

pub const GEO_FILES: [&str; 4] = ["GeoIP.dat", "GeoSite.dat", "Country.mmdb", "ASN.mmdb"];
pub(crate) const RELEASE_ASSETS: [(&str, &str); 4] = [
    ("geoip.dat", "GeoIP.dat"),
    ("geosite.dat", "GeoSite.dat"),
    ("country.mmdb", "Country.mmdb"),
    ("GeoLite2-ASN.mmdb", "ASN.mmdb"),
];
pub const MANIFEST: &str = "geodata.json";
const JOURNAL: &str = "geo-transaction.json";
const COMMITTED_SUFFIX: &str = ".committed";
const LIMIT: u64 = 128 * 1024 * 1024;
const RELEASE: &str = "https://api.github.com/repos/MetaCubeX/meta-rules-dat/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoFile {
    pub name: String,
    pub source: String,
    pub sha256: String,
    pub size: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoManifest {
    pub version: String,
    pub updated: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<u64>,
    pub files: Vec<GeoFile>,
}

pub use crate::file_hash::hash_file;

pub fn read_manifest(directory: &Path) -> Result<GeoManifest> {
    Ok(serde_json::from_slice(
        &std::fs::read(directory.join(MANIFEST)).context("Geo 数据清单缺失")?,
    )?)
}

impl GeoManifest {
    pub fn display_status(&self) -> String {
        use chrono::{DateTime, Local, Utc};
        let version = if let Some(date) = self.version.split_whitespace().last()
            && let Ok(parsed) = DateTime::parse_from_rfc3339(date)
        {
            let tag = self
                .version
                .strip_suffix(date)
                .unwrap_or("")
                .trim_end_matches(|ch: char| {
                    ch.is_whitespace() || matches!(ch, '·' | '路' | '|' | 'Â')
                });
            let date = parsed.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S");
            if tag.is_empty() {
                date.to_string()
            } else {
                format!("{tag} · {date}")
            }
        } else {
            self.version.clone()
        };
        let updated = self
            .installed_at
            .and_then(|value| i64::try_from(value).ok())
            .and_then(|value| DateTime::<Utc>::from_timestamp(value, 0))
            .map(|date| {
                date.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_else(|| "暂无记录".into());
        format!("数据版本：{version}\n本机上次更新：{updated}")
    }
}

pub fn localize_status(status: &str, language: crate::config::Language) -> String {
    if language == crate::config::Language::SimplifiedChinese {
        return status.to_owned();
    }
    let Some((version, updated)) = status
        .strip_prefix("数据版本：")
        .and_then(|value| value.rsplit_once("\n本机上次更新："))
    else {
        return status.to_owned();
    };
    let updated = if updated == "暂无记录" {
        "No record"
    } else {
        updated
    };
    format!("Data version: {version}\nLast updated locally: {updated}")
}

pub fn verify_geo(directory: &Path) -> Result<GeoManifest> {
    let manifest = read_manifest(directory)?;
    if manifest.files.len() != GEO_FILES.len() {
        bail!("Geo 数据清单不完整");
    }
    for name in GEO_FILES {
        let record = manifest
            .files
            .iter()
            .find(|f| f.name == name)
            .context("Geo 数据清单缺少必要文件")?;
        let (digest, size) =
            hash_file(&directory.join(name)).with_context(|| format!("Geo 数据 {name} 缺失"))?;
        if size == 0 || size > LIMIT || digest != record.sha256 || size != record.size {
            bail!("Geo 数据 {name} 校验失败");
        }
    }
    Ok(manifest)
}

pub fn atomic_copy(source: &Path, destination: &Path) -> Result<()> {
    let parent = destination.parent().context("文件路径无效")?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    std::io::copy(&mut File::open(source)?, &mut file)?;
    file.as_file().sync_all()?;
    persist_file(file, destination)
}

fn newer_bundle(bundle: &GeoManifest, current: &GeoManifest) -> bool {
    let published = |manifest: &GeoManifest| {
        manifest
            .version
            .split_whitespace()
            .last()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
    };
    matches!((published(bundle), published(current)), (Some(bundle), Some(current)) if bundle > current)
}

fn should_upgrade(resources: &Path, current: &GeoManifest, allow_upgrade: bool) -> bool {
    allow_upgrade && read_manifest(resources).is_ok_and(|bundle| newer_bundle(&bundle, current))
}

pub fn needs_seed(resources: &Path, runtime: &Path, allow_upgrade: bool) -> Result<bool> {
    if runtime.join(JOURNAL).try_exists()? {
        return Ok(true);
    }
    let Ok(current) = verify_geo(runtime) else {
        return Ok(true);
    };
    Ok(should_upgrade(resources, &current, allow_upgrade))
}

pub fn seed(resources: &Path, runtime: &Path, allow_upgrade: bool) -> Result<GeoManifest> {
    if let Err(error) = recover(runtime) {
        if error.is::<MissingBackup>() {
            return retain_verified_runtime(runtime).with_context(|| {
                format!(
                    "{error:#}；当前 Geo 数据也未能安全保留。请保留 {} 及 .geo-backup-*，不要直接删除恢复记录",
                    runtime.join(JOURNAL).display()
                )
            });
        }
        return Err(error);
    }
    let previous = verify_geo(runtime).ok();
    if let Some(current) = &previous
        && !should_upgrade(resources, current, allow_upgrade)
    {
        return Ok(current.clone());
    }
    let bundle = match verify_geo(resources) {
        Ok(bundle) => bundle,
        Err(error) => {
            return previous
                .ok_or(error)
                .context("安装包离线 Geo 数据不完整，请重新安装");
        }
    };
    if let Some(current) = &previous
        && !newer_bundle(&bundle, current)
    {
        return Ok(current.clone());
    }
    std::fs::create_dir_all(runtime)?;
    let result = (|| {
        begin_install(resources, runtime)?;
        let installed = verify_geo(runtime)?;
        commit(runtime)?;
        Ok::<_, anyhow::Error>(installed)
    })();
    match result {
        Ok(installed) => Ok(installed),
        Err(error) => {
            recover(runtime).context("安装包 Geo 数据切换失败，恢复旧文件也失败")?;
            if previous.is_some() {
                let restored =
                    verify_geo(runtime).context("安装包 Geo 数据切换后旧数据校验失败")?;
                eprintln!("安装包 Geo 数据切换失败，已保留本机数据：{error:#}");
                Ok(restored)
            } else {
                Err(error.context("安装包 Geo 数据初始化失败"))
            }
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: String,
    assets: Vec<ReleaseAsset>,
}
#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

struct DownloadRoute {
    label: &'static str,
    route: crate::network::Route,
    client: Result<reqwest::Client>,
}

impl DownloadRoute {
    fn new(route: &crate::network::Route) -> Self {
        Self {
            label: route.label,
            route: route.clone(),
            client: download_client(route),
        }
    }

    fn client(&self) -> Result<&reqwest::Client> {
        self.client
            .as_ref()
            .map_err(|error| anyhow::anyhow!("{error:#}"))
    }
}

pub async fn download_geo(
    destination: &Path,
    proxy_port: Option<crate::network::DownloadPorts>,
) -> Result<GeoManifest> {
    let routes = crate::network::download_routes(proxy_port, None);
    download_geo_via(destination, &routes).await
}

pub async fn download_geo_via(
    destination: &Path,
    routes: &[crate::network::Route],
) -> Result<GeoManifest> {
    let routes: Vec<_> = routes.iter().map(DownloadRoute::new).collect();
    let release = fetch_release_via(&routes, RELEASE).await?;
    let mut manifest = GeoManifest {
        version: format!("{} · {}", release.tag_name, release.published_at),
        updated: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        installed_at: None,
        files: vec![],
    };
    for (remote, local) in RELEASE_ASSETS {
        let asset = release
            .assets
            .iter()
            .find(|a| a.name == remote)
            .with_context(|| format!("Geo 发布缺少 {remote}"))?;
        let digest = asset
            .digest
            .as_deref()
            .and_then(|v| v.strip_prefix("sha256:"))
            .context("Geo 发布缺少 SHA256 校验信息")?;
        if digest.len() != 64
            || !digest.chars().all(|c| c.is_ascii_hexdigit())
            || asset.size == 0
            || asset.size > LIMIT
        {
            bail!("Geo 数据校验信息无效");
        }
        let url = reqwest::Url::parse(&asset.browser_download_url)?;
        if url.scheme() != "https" || url.host_str() != Some("github.com") {
            bail!("Geo 下载源不是官方 HTTPS 发布");
        }
        download_asset(asset, &destination.join(local), &routes).await?;
        manifest.files.push(GeoFile {
            name: local.into(),
            source: asset.browser_download_url.clone(),
            sha256: digest.to_ascii_lowercase(),
            size: asset.size,
        });
    }
    atomic_write(
        &destination.join(MANIFEST),
        &serde_json::to_vec_pretty(&manifest)?,
    )?;
    verify_geo(destination).context("新下载的 Geo 数据无效")
}

fn download_client(route: &crate::network::Route) -> Result<reqwest::Client> {
    Ok(route
        .apply(
            crate::network::client_builder()
                .user_agent(format!("clash-of-rust/{}", crate::VERSION))
                .connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(30))
                .timeout(Duration::from_secs(30 * 60)),
        )?
        .build()?)
}

async fn fetch_release_via(routes: &[DownloadRoute], endpoint: &str) -> Result<Release> {
    let mut errors = Vec::new();
    for route in routes {
        match fetch_release(route, endpoint).await {
            Ok(release) => return Ok(release),
            Err(error) => errors.push(format!("{}：{error}", route.label)),
        }
    }
    bail!("Geo 发布信息获取失败：{}", errors.join("；"));
}

async fn fetch_release(route: &DownloadRoute, endpoint: &str) -> Result<Release> {
    let response = route
        .client()?
        .get(endpoint)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|error| crate::network::request_error(error, "GitHub API"))?;
    let mut response = crate::update::metadata::check_github_response(response).await?;
    crate::download::require_complete_response(&response)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| crate::network::request_error(error, "Geo 发布信息"))?
    {
        if chunk.len() > (1024 * 1024usize).saturating_sub(bytes.len()) {
            bail!("Geo 发布信息超过大小限制");
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).context("Geo 发布信息格式无效")
}

async fn download_asset(
    asset: &ReleaseAsset,
    destination: &Path,
    routes: &[DownloadRoute],
) -> Result<()> {
    let mut errors = Vec::new();
    for (index, route) in routes.iter().enumerate() {
        let has_fallback = index + 1 < routes.len();
        for attempt in 0..2 {
            if attempt > 0 {
                crate::runtime::diagnostics::retry();
            }
            let result = async {
                let client = if attempt == 0 {
                    route.client()?.clone()
                } else {
                    download_client(&route.route)?
                };
                let response =
                    crate::download::response(client.get(&asset.browser_download_url)).await?;
                let mut response = crate::update::metadata::check_github_response(response).await?;
                if response
                    .content_length()
                    .is_some_and(|size| size != asset.size)
                {
                    bail!("Geo 数据大小与发布信息不一致");
                }
                let temporary = tempfile::NamedTempFile::new_in(
                    destination.parent().context("Geo 下载路径无效")?,
                )?;
                let file = tokio::fs::File::from_std(temporary.reopen()?);
                let mut file =
                    tokio::io::BufWriter::with_capacity(crate::download::BUFFER_CAPACITY, file);
                let mut watchdog = crate::download::Watchdog::new(crate::download::monitor_slow(
                    has_fallback,
                    attempt,
                ));
                let mut hash = Sha256::new();
                let mut size = 0;
                while let Some(chunk) = watchdog.chunk(&mut response).await? {
                    let chunk = chunk.as_ref();
                    size += chunk.len() as u64;
                    if size > asset.size || size > LIMIT {
                        bail!("Geo 数据超过预期大小");
                    }
                    hash.update(chunk);
                    file.write_all(chunk).await?;
                }
                let actual = format!("sha256:{}", crate::file_hash::hex(hash.finalize()));
                if size != asset.size
                    || !asset
                        .digest
                        .as_ref()
                        .is_some_and(|digest| digest.eq_ignore_ascii_case(&actual))
                {
                    bail!("Geo 数据 SHA256/大小校验失败，已有数据保持不变");
                }
                file.flush().await?;
                file.into_inner().sync_all().await?;
                persist_file(temporary, destination)?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            match result {
                Ok(()) => return Ok(()),
                Err(error) => {
                    let reconnect = crate::download::retry_same_route(&error, attempt);
                    errors.push(format!("{}：{error:#}", route.label));
                    if !reconnect {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    bail!("Geo 下载失败：{}", errors.join("；"))
}

#[derive(Serialize, Deserialize)]
struct Transaction {
    backup: String,
    #[serde(default)]
    files: Option<Vec<BackupFile>>,
}
#[derive(Serialize, Deserialize)]
struct BackupFile {
    name: String,
    contents: Option<BackupContents>,
}
#[derive(Serialize, Deserialize)]
struct BackupContents {
    sha256: String,
    size: u64,
}

#[derive(Debug)]
struct MissingBackup;

impl std::fmt::Display for MissingBackup {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Geo 更新备份不完整，无法自动恢复")
    }
}

impl std::error::Error for MissingBackup {}

fn backup_error(error: anyhow::Error) -> anyhow::Error {
    if error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|cause| cause.kind() == std::io::ErrorKind::NotFound)
    {
        error.context(MissingBackup)
    } else {
        error.context("Geo 更新备份无法读取，无法自动恢复")
    }
}

fn retain_verified_runtime(runtime: &Path) -> Result<GeoManifest> {
    let mut manifest = verify_geo(runtime).context("当前整组 Geo 数据未通过校验")?;
    let journal: Transaction = serde_json::from_slice(&std::fs::read(runtime.join(JOURNAL))?)?;
    let previous_manifest = journal
        .files
        .as_ref()
        .and_then(|files| files.iter().find(|file| file.name == MANIFEST))
        .and_then(|file| file.contents.as_ref())
        .is_some_and(|contents| {
            hash_file(&runtime.join(MANIFEST))
                .is_ok_and(|(sha256, size)| sha256 == contents.sha256 && size == contents.size)
        });
    let archive = tempfile::Builder::new()
        .prefix(".geo-recovery-")
        .tempdir_in(runtime)?;
    atomic_copy(&runtime.join(MANIFEST), &archive.path().join(MANIFEST))?;
    atomic_copy(&runtime.join(JOURNAL), &archive.path().join(JOURNAL))?;
    let archive = archive.keep();
    if manifest.installed_at.is_some() && !previous_manifest {
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(runtime.join(MANIFEST))?)?;
        value
            .as_object_mut()
            .context("Geo 数据清单格式无效")?
            .remove("installed_at");
        atomic_write(&runtime.join(MANIFEST), &serde_json::to_vec_pretty(&value)?)?;
        manifest.installed_at = None;
    }
    crate::config::remove_file(&runtime.join(JOURNAL))
        .context("已保留中断的 Geo 更新记录，但无法解除原事务")?;
    eprintln!(
        "Geo 更新备份缺失；已保留通过完整校验的当前数据，未确认此前更新成功。恢复记录保存于 {}，原备份保持原位",
        archive.display()
    );
    Ok(manifest)
}

fn backup_path(runtime: &Path, journal: &Transaction) -> Result<PathBuf> {
    if !journal.backup.starts_with(".geo-backup-") || journal.backup.contains(['/', '\\', ':']) {
        bail!("Geo 恢复记录路径无效");
    }
    Ok(runtime.join(&journal.backup))
}

pub fn begin_install(staged: &Path, runtime: &Path) -> Result<()> {
    verify_geo(staged).context("新下载的 Geo 数据无效")?;
    if runtime.join(JOURNAL).exists() {
        bail!("存在尚未恢复的 Geo 更新事务");
    }
    let backup = tempfile::Builder::new()
        .prefix(".geo-backup-")
        .tempdir_in(runtime)?;
    let mut files = Vec::new();
    for name in GEO_FILES.into_iter().chain([MANIFEST]) {
        let source = runtime.join(name);
        let contents = if source.try_exists()? {
            atomic_copy(&source, &backup.path().join(name))?;
            let (sha256, size) = hash_file(&backup.path().join(name))?;
            Some(BackupContents { sha256, size })
        } else {
            None
        };
        files.push(BackupFile {
            name: name.into(),
            contents,
        });
    }
    let journal = Transaction {
        backup: backup
            .path()
            .file_name()
            .context("备份路径无效")?
            .to_string_lossy()
            .into_owned(),
        files: Some(files),
    };
    atomic_write(&runtime.join(JOURNAL), &serde_json::to_vec(&journal)?)?;
    let _ = backup.keep();
    let result = (|| {
        for name in GEO_FILES.into_iter().chain([MANIFEST]) {
            atomic_copy(&staged.join(name), &runtime.join(name))?;
        }
        Ok::<_, anyhow::Error>(())
    })();
    if let Err(error) = result {
        recover(runtime)?;
        return Err(error);
    }
    Ok(())
}

fn cleanup_committed_backup(
    marker: &Path,
    backup: &Path,
    remove_backup: impl FnOnce(&Path) -> std::io::Result<()>,
) {
    match remove_backup(backup) {
        Ok(()) => {}
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && matches!(backup.try_exists(), Ok(false)) => {}
        Err(_) => return,
    }
    let _ = std::fs::remove_file(marker);
}

fn remove_backup(path: &Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(path)
}

fn cleanup_committed_backups(runtime: &Path) {
    let Ok(entries) = std::fs::read_dir(runtime) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(".geo-backup-")
            || !name.ends_with(COMMITTED_SUFFIX)
            || !entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            continue;
        }
        let Ok(file) = File::open(entry.path()) else {
            continue;
        };
        let mut contents = Vec::new();
        if file.take(65_537).read_to_end(&mut contents).is_err() || contents.len() > 65_536 {
            continue;
        }
        let Ok(journal) = serde_json::from_slice::<Transaction>(&contents) else {
            continue;
        };
        if name != format!("{}{COMMITTED_SUFFIX}", journal.backup) {
            continue;
        }
        let Ok(backup) = backup_path(runtime, &journal) else {
            continue;
        };
        cleanup_committed_backup(&entry.path(), &backup, remove_backup);
    }
}

fn commit_with_cleanup(
    runtime: &Path,
    remove_backup: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<()> {
    let journal: Transaction = serde_json::from_slice(&std::fs::read(runtime.join(JOURNAL))?)?;
    let backup = backup_path(runtime, &journal)?;
    let marker = runtime.join(format!("{}{COMMITTED_SUFFIX}", journal.backup));
    if marker.try_exists()? {
        bail!("Geo 更新清理记录已存在");
    }
    // Moving the journal is the commit point. Cleanup may be retried on startup.
    std::fs::rename(runtime.join(JOURNAL), &marker)?;
    cleanup_committed_backup(&marker, &backup, remove_backup);
    Ok(())
}

pub fn commit(runtime: &Path) -> Result<()> {
    commit_with_cleanup(runtime, remove_backup)
}

// Called only after the new data has been loaded successfully. The journal
// still covers the manifest so a failed or interrupted update restores its time.
pub fn record_install(runtime: &Path) -> Result<GeoManifest> {
    if !runtime.join(JOURNAL).exists() {
        bail!("没有进行中的 Geo 更新事务");
    }
    let path = runtime.join(MANIFEST);
    let mut value: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    let installed_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    value
        .as_object_mut()
        .context("Geo 数据清单格式无效")?
        .insert("installed_at".into(), installed_at.into());
    let manifest = serde_json::from_value(value.clone())?;
    atomic_write(&path, &serde_json::to_vec_pretty(&value)?)?;
    Ok(manifest)
}

pub fn recover(runtime: &Path) -> Result<()> {
    cleanup_committed_backups(runtime);
    let path = runtime.join(JOURNAL);
    if !path.exists() {
        return Ok(());
    }
    let journal: Transaction = serde_json::from_slice(&std::fs::read(&path)?)?;
    let backup = backup_path(runtime, &journal)?;
    if let Some(files) = &journal.files {
        let expected = GEO_FILES.into_iter().chain([MANIFEST]);
        if files.len() != GEO_FILES.len() + 1
            || !files
                .iter()
                .zip(expected)
                .all(|(file, name)| file.name == name)
        {
            bail!("Geo 更新备份记录无效，无法自动恢复");
        }
        let mut missing = None;
        for file in files {
            if let Some(contents) = &file.contents {
                let (sha256, size) = match hash_file(&backup.join(&file.name))
                    .map_err(backup_error)
                    .with_context(|| format!("Geo 备份文件：{}", backup.join(&file.name).display()))
                {
                    Ok(value) => value,
                    Err(error) if error.is::<MissingBackup>() => {
                        let _ = missing.get_or_insert(error);
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                if sha256 != contents.sha256 || size != contents.size {
                    bail!("Geo 更新备份校验失败，无法自动恢复");
                }
            }
        }
        if let Some(error) = missing {
            return Err(error);
        }
        for file in files {
            let destination = runtime.join(&file.name);
            if file.contents.is_some() {
                atomic_copy(&backup.join(&file.name), &destination)?;
            } else if let Err(error) = std::fs::remove_file(destination)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(error.into());
            }
        }
    } else {
        // Journals from earlier versions used the original manifest for verification.
        verify_geo(&backup).map_err(backup_error)?;
        for name in GEO_FILES.into_iter().chain([MANIFEST]) {
            atomic_copy(&backup.join(name), &runtime.join(name))?;
        }
    }
    commit(runtime)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_status_preserves_version_and_unknown_messages() {
        let status = "数据版本：v1 · example\n本机上次更新：暂无记录";
        assert_eq!(
            localize_status(status, crate::config::Language::English),
            "Data version: v1 · example\nLast updated locally: No record"
        );
        assert_eq!(
            localize_status(status, crate::config::Language::SimplifiedChinese),
            status
        );
        assert_eq!(
            localize_status("custom status", crate::config::Language::English),
            "custom status"
        );
    }

    #[tokio::test]
    async fn partial_geo_release_metadata_falls_back_to_the_next_route() {
        use crate::download::tests::serve_responses;

        let partial = r#"{"tag_name":"partial","published_at":"fixture","assets":[]}"#;
        let complete = r#"{"tag_name":"complete","published_at":"fixture","assets":[{"name":"geoip.dat","size":3,"browser_download_url":"https://github.com/example"}]}"#;
        let (proxy, proxy_task) = serve_responses(vec![
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes 0-{}/{}\r\n\r\n{partial}",
                partial.len(),
                partial.len() - 1,
                complete.len(),
            )
            .into_bytes(),
        ])
        .await;
        let (endpoint, origin_task) = serve_responses(vec![
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{complete}",
                complete.len()
            )
            .into_bytes(),
        ])
        .await;
        let routes: Vec<_> = crate::network::routes(None, Some(proxy))
            .iter()
            .map(DownloadRoute::new)
            .collect();
        let release = fetch_release_via(&routes, &endpoint).await.unwrap();
        assert_eq!(release.tag_name, "complete");
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.assets[0].name, "geoip.dat");
        proxy_task.await.unwrap();
        origin_task.await.unwrap();
    }

    #[tokio::test]
    async fn a_geo_batch_reuses_its_route_connection_across_files() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            for _ in 0..2 {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut buffer = [0; 1024];
                    let count = socket.read(&mut buffer).await.unwrap();
                    assert!(count > 0 && request.len() + count <= 8192);
                    request.extend_from_slice(&buffer[..count]);
                }
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ngeo!")
                    .await
                    .unwrap();
            }
        });
        let asset = ReleaseAsset {
            name: "geoip.dat".into(),
            size: 4,
            digest: Some(format!(
                "sha256:{}",
                crate::file_hash::hex(Sha256::digest(b"geo!"))
            )),
            browser_download_url: format!("http://{address}/geo"),
        };
        let directory = tempfile::tempdir().unwrap();
        let routes = [DownloadRoute::new(&crate::network::Route {
            label: "测试网络",
            proxy: None,
        })];
        tokio::time::timeout(Duration::from_secs(5), async {
            for name in ["GeoIP.dat", "GeoSite.dat"] {
                download_asset(&asset, &directory.path().join(name), &routes)
                    .await
                    .unwrap();
                assert_eq!(std::fs::read(directory.path().join(name)).unwrap(), b"geo!");
            }
            server.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn interrupted_transfer_reconnects_preserving_old_bytes_until_verified() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let body = vec![42; 512 * 1024 + 3];
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("GeoIP.dat");
        std::fs::write(&destination, b"previous verified data").unwrap();
        let previous = destination.clone();
        let expected = body.clone();
        let server = tokio::spawn(async move {
            for attempt in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 8192];
                let mut count = 0;
                while !request[..count].ends_with(b"\r\n\r\n") {
                    let received = socket.read(&mut request[count..]).await.unwrap();
                    assert!(received > 0);
                    count += received;
                }
                assert_eq!(std::fs::read(&previous).unwrap(), b"previous verified data");
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            expected.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                socket
                    .write_all(if attempt == 0 {
                        &expected[..16384]
                    } else {
                        &expected
                    })
                    .await
                    .unwrap();
            }
        });
        let asset = ReleaseAsset {
            name: "geoip.dat".into(),
            size: body.len() as u64,
            digest: Some(format!(
                "sha256:{}",
                crate::file_hash::hex(Sha256::digest(&body))
            )),
            browser_download_url: format!("http://{address}/asset"),
        };
        let routes = [DownloadRoute::new(&crate::network::Route {
            label: "测试网络",
            proxy: None,
        })];
        tokio::time::timeout(
            Duration::from_secs(5),
            download_asset(&asset, &destination, &routes),
        )
        .await
        .unwrap()
        .unwrap();
        server.await.unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), body);
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn slow_transfer_reconnects_before_fallback_and_preserves_previous_file() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let body = vec![42; 64 * 1024];
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("GeoIP.dat");
        std::fs::write(&destination, b"previous verified data").unwrap();
        let previous = destination.clone();
        let expected = body.clone();
        let server = tokio::spawn(async move {
            let (mut first, _) = listener.accept().await.unwrap();
            let mut request = [0; 8192];
            assert!(first.read(&mut request).await.unwrap() > 0);
            first
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                        expected.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            first.write_all(&expected[..1024]).await.unwrap();
            let (mut retry, _) = listener.accept().await.unwrap();
            assert!(retry.read(&mut request).await.unwrap() > 0);
            assert_eq!(std::fs::read(&previous).unwrap(), b"previous verified data");
            retry
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        expected.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            retry.write_all(&expected).await.unwrap();
        });
        let asset = ReleaseAsset {
            name: "geoip.dat".into(),
            size: body.len() as u64,
            digest: Some(format!(
                "sha256:{}",
                crate::file_hash::hex(Sha256::digest(&body))
            )),
            browser_download_url: format!("http://{address}/asset"),
        };
        let routes = [
            DownloadRoute::new(&crate::network::Route {
                label: "测试网络",
                proxy: None,
            }),
            DownloadRoute::new(&crate::network::Route {
                label: "不可用的备用路线",
                proxy: Some("http://127.0.0.1:1".into()),
            }),
        ];
        tokio::time::timeout(
            Duration::from_secs(35),
            download_asset(&asset, &destination, &routes),
        )
        .await
        .unwrap()
        .unwrap();
        server.await.unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), body);
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }

    async fn asset_server(bytes: Vec<u8>) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/asset", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 8192];
            let mut count = 0;
            while !request[..count].ends_with(b"\r\n\r\n") {
                let n = socket.read(&mut request[count..]).await.unwrap();
                assert!(n > 0);
                count += n;
            }
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            for chunk in bytes.chunks(1024) {
                socket.write_all(chunk).await.unwrap();
            }
        });
        (url, task)
    }

    #[tokio::test]
    async fn corrupt_route_preserves_old_file_and_buffered_fallback_installs_verified_bytes() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("GeoIP.dat");
        std::fs::write(&destination, b"old-data").unwrap();
        let body = vec![42; 128 * 1024 + 3];
        let (bad_url, bad) = asset_server(vec![43; body.len()]).await;
        let (url, good) = asset_server(body.clone()).await;
        let asset = ReleaseAsset {
            name: "geoip.dat".into(),
            size: body.len() as u64,
            digest: Some(format!(
                "sha256:{}",
                crate::file_hash::hex(Sha256::digest(&body))
            )),
            browser_download_url: url,
        };
        let proxy = crate::network::Route {
            label: "测试代理",
            proxy: Some(bad_url),
        };
        assert!(
            download_asset(&asset, &destination, &[DownloadRoute::new(&proxy)])
                .await
                .is_err()
        );
        bad.await.unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"old-data");
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);

        let (bad_url, bad) = asset_server(vec![43; body.len()]).await;
        let routes = [
            crate::network::Route {
                proxy: Some(bad_url),
                ..proxy
            },
            crate::network::Route {
                label: "直连",
                proxy: None,
            },
        ];
        let routes: Vec<_> = routes.iter().map(DownloadRoute::new).collect();
        download_asset(&asset, &destination, &routes).await.unwrap();
        bad.await.unwrap();
        good.await.unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), body);
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }

    fn fixture(path: &Path, contents: &[u8]) {
        std::fs::create_dir_all(path).unwrap();
        let mut manifest = GeoManifest {
            version: "test".into(),
            updated: 1,
            installed_at: None,
            files: vec![],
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

    fn fixture_version(path: &Path, version: &str) {
        let mut manifest = read_manifest(path).unwrap();
        manifest.version = version.into();
        atomic_write(
            &path.join(MANIFEST),
            &serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn startup_selects_only_a_verified_newer_bundle() {
        let cases = [
            (
                "latest | 2026-11-26T04:16:13Z",
                "latest · 2026-11-25T04:16:13Z",
                true,
            ),
            (
                "latest | 2026-11-25T04:16:13Z",
                "latest · 2026-11-26T04:16:13Z",
                false,
            ),
            (
                "latest | 2026-11-26T12:16:13+08:00",
                "latest · 2026-11-26T04:16:13Z",
                false,
            ),
            ("latest | invalid", "latest · 2026-11-25T04:16:13Z", false),
            ("latest | 2026-11-26T04:16:13Z", "latest · invalid", false),
            ("latest", "latest", false),
        ];
        for (bundle_version, current_version, select_bundle) in cases {
            let tmp = tempfile::tempdir().unwrap();
            let runtime = tmp.path().join("runtime");
            let resources = tmp.path().join("resources");
            fixture(&runtime, b"current-data");
            fixture(&resources, b"bundled-data");
            fixture_version(&runtime, current_version);
            fixture_version(&resources, bundle_version);
            let original_manifest = std::fs::read(runtime.join(MANIFEST)).unwrap();

            assert_eq!(
                needs_seed(&resources, &runtime, true).unwrap(),
                select_bundle
            );
            let selected = seed(&resources, &runtime, true).unwrap();
            assert_eq!(
                selected.version,
                if select_bundle {
                    bundle_version
                } else {
                    current_version
                }
            );
            for name in GEO_FILES {
                assert_eq!(
                    std::fs::read(runtime.join(name)).unwrap(),
                    if select_bundle {
                        b"bundled-data"
                    } else {
                        b"current-data"
                    }
                );
            }
            if !select_bundle {
                assert_eq!(
                    std::fs::read(runtime.join(MANIFEST)).unwrap(),
                    original_manifest
                );
            }
            assert!(!runtime.join(JOURNAL).exists());
        }
    }

    #[test]
    fn startup_preserves_valid_runtime_if_upgrade_is_locked_or_bundle_is_invalid() {
        let tmp = tempfile::tempdir().unwrap();
        let runtime = tmp.path().join("runtime");
        let resources = tmp.path().join("resources");
        fixture(&runtime, b"current-data");
        fixture(&resources, b"bundled-data");
        fixture_version(&runtime, "latest · 2026-11-25T04:16:13Z");
        fixture_version(&resources, "latest | 2026-11-26T04:16:13Z");
        let original_manifest = std::fs::read(runtime.join(MANIFEST)).unwrap();

        assert!(!needs_seed(&resources, &runtime, false).unwrap());
        seed(&resources, &runtime, false).unwrap();
        assert_eq!(
            std::fs::read(runtime.join(MANIFEST)).unwrap(),
            original_manifest
        );

        std::fs::write(resources.join("GeoIP.dat"), b"corrupt").unwrap();
        assert!(needs_seed(&resources, &runtime, true).unwrap());
        seed(&resources, &runtime, true).unwrap();
        assert_eq!(
            std::fs::read(runtime.join(MANIFEST)).unwrap(),
            original_manifest
        );
        for name in GEO_FILES {
            assert_eq!(std::fs::read(runtime.join(name)).unwrap(), b"current-data");
        }
    }

    #[test]
    fn startup_recovers_interrupted_bundle_install_and_retries_as_a_set() {
        let tmp = tempfile::tempdir().unwrap();
        let runtime = tmp.path().join("runtime");
        let resources = tmp.path().join("resources");
        fixture(&runtime, b"current-data");
        fixture(&resources, b"bundled-data");
        fixture_version(&runtime, "latest · 2026-11-25T04:16:13Z");
        fixture_version(&resources, "latest | 2026-11-26T04:16:13Z");
        begin_install(&resources, &runtime).unwrap();
        std::fs::write(runtime.join("GeoSite.dat"), b"interrupted").unwrap();

        assert!(needs_seed(&resources, &runtime, true).unwrap());
        seed(&resources, &runtime, true).unwrap();
        assert!(!runtime.join(JOURNAL).exists());
        for name in GEO_FILES {
            assert_eq!(std::fs::read(runtime.join(name)).unwrap(), b"bundled-data");
        }
        assert!(verify_geo(&runtime).is_ok());
    }

    #[test]
    fn startup_repairs_an_invalid_or_absent_runtime_from_a_valid_bundle() {
        for damaged in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let runtime = tmp.path().join("runtime");
            let resources = tmp.path().join("resources");
            fixture(&resources, b"bundled-data");
            if damaged {
                fixture(&runtime, b"current-data");
                std::fs::write(runtime.join("ASN.mmdb"), b"corrupt").unwrap();
            }
            assert!(needs_seed(&resources, &runtime, false).unwrap());
            seed(&resources, &runtime, false).unwrap();
            for name in GEO_FILES {
                assert_eq!(std::fs::read(runtime.join(name)).unwrap(), b"bundled-data");
            }
            assert!(verify_geo(&runtime).is_ok());
        }
    }

    #[test]
    fn interrupted_update_restores_whole_set() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let staged = tmp.path().join("new");
        fixture(&old, b"old-data");
        fixture(&staged, b"new-data");
        let original_manifest = std::fs::read(old.join(MANIFEST)).unwrap();
        assert!(
            read_manifest(&old)
                .unwrap()
                .display_status()
                .contains("暂无记录")
        );
        begin_install(&staged, &old).unwrap();
        assert_eq!(std::fs::read(old.join("GeoSite.dat")).unwrap(), b"new-data");
        let recorded = record_install(&old).unwrap();
        assert!(recorded.installed_at.is_some());
        assert!(!recorded.display_status().contains("暂无记录"));
        recover(&old).unwrap();
        for name in GEO_FILES {
            assert_eq!(std::fs::read(old.join(name)).unwrap(), b"old-data");
        }
        assert_eq!(
            std::fs::read(old.join(MANIFEST)).unwrap(),
            original_manifest
        );
        assert!(!old.join(JOURNAL).exists());

        begin_install(&staged, &old).unwrap();
        let recorded = record_install(&old).unwrap();
        commit(&old).unwrap();
        assert_eq!(
            read_manifest(&old).unwrap().installed_at,
            recorded.installed_at
        );
        assert!(verify_geo(&old).is_ok());
        assert!(record_install(&old).is_err());
    }

    #[test]
    fn committed_update_survives_failed_cleanup_and_retries_on_recovery() {
        let tmp = tempfile::tempdir().unwrap();
        let runtime = tmp.path().join("runtime");
        let staged = tmp.path().join("new");
        fixture(&runtime, b"old-data");
        fixture(&staged, b"new-data");
        begin_install(&staged, &runtime).unwrap();
        let installed = record_install(&runtime).unwrap();
        let journal: Transaction =
            serde_json::from_slice(&std::fs::read(runtime.join(JOURNAL)).unwrap()).unwrap();
        let backup = backup_path(&runtime, &journal).unwrap();
        let marker = runtime.join(format!("{}{COMMITTED_SUFFIX}", journal.backup));

        commit_with_cleanup(&runtime, |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "backup is temporarily locked",
            ))
        })
        .unwrap();
        assert!(!runtime.join(JOURNAL).exists());
        assert!(marker.exists());
        assert!(backup.exists());
        assert_eq!(
            verify_geo(&runtime).unwrap().installed_at,
            installed.installed_at
        );

        cleanup_committed_backup(&marker, &backup, |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "a backup entry disappeared during cleanup",
            ))
        });
        assert!(marker.exists());
        assert!(backup.exists());

        recover(&runtime).unwrap();
        assert!(!marker.exists());
        assert!(!backup.exists());
        assert_eq!(
            std::fs::read(runtime.join("GeoSite.dat")).unwrap(),
            b"new-data"
        );
        assert_eq!(
            verify_geo(&runtime).unwrap().installed_at,
            installed.installed_at
        );
    }

    #[test]
    fn failed_commit_retains_rollback_journal_and_ignores_unrelated_markers() {
        let tmp = tempfile::tempdir().unwrap();
        let runtime = tmp.path().join("runtime");
        let staged = tmp.path().join("new");
        fixture(&runtime, b"old-data");
        fixture(&staged, b"new-data");
        begin_install(&staged, &runtime).unwrap();
        let journal: Transaction =
            serde_json::from_slice(&std::fs::read(runtime.join(JOURNAL)).unwrap()).unwrap();
        let marker = runtime.join(format!("{}{COMMITTED_SUFFIX}", journal.backup));
        std::fs::write(&marker, b"unrelated").unwrap();

        assert!(commit(&runtime).is_err());
        assert!(runtime.join(JOURNAL).exists());
        assert!(backup_path(&runtime, &journal).unwrap().exists());
        cleanup_committed_backups(&runtime);
        assert_eq!(std::fs::read(&marker).unwrap(), b"unrelated");
        std::fs::remove_file(marker).unwrap();

        recover(&runtime).unwrap();
        assert_eq!(
            std::fs::read(runtime.join("GeoSite.dat")).unwrap(),
            b"old-data"
        );
        assert!(verify_geo(&runtime).is_ok());
    }
    #[test]
    fn corrupted_download_cannot_replace_existing_data() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let staged = tmp.path().join("new");
        fixture(&old, b"old-data");
        fixture(&staged, b"new-data");
        std::fs::write(staged.join("GeoIP.dat"), b"corrupt").unwrap();
        assert!(begin_install(&staged, &old).is_err());
        assert_eq!(std::fs::read(old.join("GeoSite.dat")).unwrap(), b"old-data");
    }

    #[test]
    fn inconsistent_or_missing_old_data_can_be_replaced_and_restored_exactly() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let staged = tmp.path().join("new");
        fixture(&old, b"old-data");
        fixture(&staged, b"new-data");
        std::fs::write(old.join("GeoIP.dat"), b"old-modified").unwrap();
        std::fs::remove_file(old.join("ASN.mmdb")).unwrap();
        let original_manifest = std::fs::read(old.join(MANIFEST)).unwrap();
        assert!(verify_geo(&old).is_err());

        begin_install(&staged, &old).unwrap();
        assert_eq!(verify_geo(&old).unwrap().version, "test");
        recover(&old).unwrap();
        assert_eq!(
            std::fs::read(old.join("GeoIP.dat")).unwrap(),
            b"old-modified"
        );
        assert_eq!(std::fs::read(old.join("GeoSite.dat")).unwrap(), b"old-data");
        assert!(!old.join("ASN.mmdb").exists());
        assert_eq!(
            std::fs::read(old.join(MANIFEST)).unwrap(),
            original_manifest
        );

        begin_install(&staged, &old).unwrap();
        commit(&old).unwrap();
        assert_eq!(std::fs::read(old.join("GeoIP.dat")).unwrap(), b"new-data");
        assert!(verify_geo(&old).is_ok());
    }

    #[test]
    fn corrupted_backup_does_not_partially_restore_and_legacy_journal_still_works() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let staged = tmp.path().join("new");
        fixture(&old, b"old-data");
        fixture(&staged, b"new-data");
        begin_install(&staged, &old).unwrap();
        let journal: Transaction =
            serde_json::from_slice(&std::fs::read(old.join(JOURNAL)).unwrap()).unwrap();
        let backup = backup_path(&old, &journal).unwrap();
        std::fs::write(backup.join("GeoIP.dat"), b"damaged").unwrap();
        assert!(recover(&old).is_err());
        assert_eq!(std::fs::read(old.join("GeoSite.dat")).unwrap(), b"new-data");
        assert!(old.join(JOURNAL).exists());

        std::fs::write(backup.join("GeoIP.dat"), b"old-data").unwrap();
        let legacy = serde_json::json!({ "backup": journal.backup });
        atomic_write(&old.join(JOURNAL), &serde_json::to_vec(&legacy).unwrap()).unwrap();
        recover(&old).unwrap();
        assert_eq!(std::fs::read(old.join("GeoIP.dat")).unwrap(), b"old-data");
        assert!(verify_geo(&old).is_ok());
    }

    #[test]
    fn startup_retains_verified_data_and_evidence_when_backup_is_missing() {
        for legacy in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let runtime = tmp.path().join("runtime");
            let staged = tmp.path().join("new");
            fixture(&runtime, b"old-data");
            fixture(&staged, b"new-data");
            begin_install(&staged, &runtime).unwrap();
            record_install(&runtime).unwrap();
            let transaction: Transaction =
                serde_json::from_slice(&std::fs::read(runtime.join(JOURNAL)).unwrap()).unwrap();
            if legacy {
                atomic_write(
                    &runtime.join(JOURNAL),
                    &serde_json::to_vec(&serde_json::json!({"backup": &transaction.backup}))
                        .unwrap(),
                )
                .unwrap();
            }
            let journal = std::fs::read(runtime.join(JOURNAL)).unwrap();
            let original_manifest = std::fs::read(runtime.join(MANIFEST)).unwrap();
            let backup = backup_path(&runtime, &transaction).unwrap();
            std::fs::remove_file(backup.join("GeoIP.dat")).unwrap();

            assert!(recover(&runtime).unwrap_err().is::<MissingBackup>());
            assert!(runtime.join(JOURNAL).exists());
            let kept = seed(&tmp.path().join("absent-resources"), &runtime, true).unwrap();
            assert!(kept.installed_at.is_none());
            for name in GEO_FILES {
                assert_eq!(std::fs::read(runtime.join(name)).unwrap(), b"new-data");
            }
            assert!(!runtime.join(JOURNAL).exists());
            assert!(backup.join("GeoSite.dat").exists());
            let archives: Vec<_> = std::fs::read_dir(&runtime)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with(".geo-recovery-")
                })
                .collect();
            assert_eq!(archives.len(), 1);
            assert_eq!(std::fs::read(archives[0].join(JOURNAL)).unwrap(), journal);
            assert_eq!(
                std::fs::read(archives[0].join(MANIFEST)).unwrap(),
                original_manifest
            );
            recover(&runtime).unwrap();
            assert_eq!(verify_geo(&runtime).unwrap().installed_at, None);
            begin_install(&staged, &runtime).unwrap();
            commit(&runtime).unwrap();
            assert!(archives[0].join(JOURNAL).exists());
            assert!(backup.join("GeoSite.dat").exists());
        }
    }

    #[test]
    fn startup_preserves_the_proven_previous_install_time_when_backup_has_disappeared() {
        let tmp = tempfile::tempdir().unwrap();
        let runtime = tmp.path().join("runtime");
        let staged = tmp.path().join("new");
        fixture(&runtime, b"old-data");
        fixture(&staged, b"new-data");
        let mut manifest = read_manifest(&runtime).unwrap();
        manifest.installed_at = Some(123);
        atomic_write(
            &runtime.join(MANIFEST),
            &serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        begin_install(&staged, &runtime).unwrap();
        let transaction: Transaction =
            serde_json::from_slice(&std::fs::read(runtime.join(JOURNAL)).unwrap()).unwrap();
        let backup = backup_path(&runtime, &transaction).unwrap();
        for name in GEO_FILES.into_iter().chain([MANIFEST]) {
            atomic_copy(&backup.join(name), &runtime.join(name)).unwrap();
        }
        std::fs::remove_dir_all(backup).unwrap();

        let kept = seed(&staged, &runtime, true).unwrap();
        assert_eq!(kept.installed_at, Some(123));
        assert_eq!(
            std::fs::read(runtime.join("GeoIP.dat")).unwrap(),
            b"old-data"
        );
    }

    #[test]
    fn startup_does_not_replace_invalid_live_data_when_backup_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let runtime = tmp.path().join("runtime");
        let resources = tmp.path().join("resources");
        fixture(&runtime, b"old-data");
        fixture(&resources, b"new-data");
        begin_install(&resources, &runtime).unwrap();
        let transaction: Transaction =
            serde_json::from_slice(&std::fs::read(runtime.join(JOURNAL)).unwrap()).unwrap();
        let backup = backup_path(&runtime, &transaction).unwrap();
        std::fs::remove_dir_all(&backup).unwrap();
        std::fs::write(runtime.join("ASN.mmdb"), b"incomplete").unwrap();
        let journal = std::fs::read(runtime.join(JOURNAL)).unwrap();
        let manifest = std::fs::read(runtime.join(MANIFEST)).unwrap();

        let error = seed(&resources, &runtime, true).unwrap_err();
        assert!(format!("{error:#}").contains("当前整组 Geo 数据未通过校验"));
        assert_eq!(std::fs::read(runtime.join(JOURNAL)).unwrap(), journal);
        assert_eq!(std::fs::read(runtime.join(MANIFEST)).unwrap(), manifest);
        assert_eq!(
            std::fs::read(runtime.join("ASN.mmdb")).unwrap(),
            b"incomplete"
        );
        assert_eq!(
            std::fs::read(runtime.join("GeoIP.dat")).unwrap(),
            b"new-data"
        );
    }

    #[test]
    fn startup_rejects_corrupt_backup_and_invalid_transaction_paths() {
        for scenario in ["corrupt", "missing-and-corrupt", "invalid-path"] {
            let tmp = tempfile::tempdir().unwrap();
            let runtime = tmp.path().join("runtime");
            let staged = tmp.path().join("new");
            fixture(&runtime, b"old-data");
            fixture(&staged, b"new-data");
            begin_install(&staged, &runtime).unwrap();
            let mut transaction: Transaction =
                serde_json::from_slice(&std::fs::read(runtime.join(JOURNAL)).unwrap()).unwrap();
            if scenario == "invalid-path" {
                transaction.backup = ".geo-backup-../outside".into();
                atomic_write(
                    &runtime.join(JOURNAL),
                    &serde_json::to_vec(&transaction).unwrap(),
                )
                .unwrap();
            } else {
                let backup = backup_path(&runtime, &transaction).unwrap();
                if scenario == "missing-and-corrupt" {
                    std::fs::remove_file(backup.join("GeoIP.dat")).unwrap();
                }
                std::fs::write(backup.join("ASN.mmdb"), b"corrupt").unwrap();
            }
            let journal = std::fs::read(runtime.join(JOURNAL)).unwrap();
            assert!(seed(&staged, &runtime, true).is_err());
            assert_eq!(std::fs::read(runtime.join(JOURNAL)).unwrap(), journal);
            assert_eq!(
                std::fs::read(runtime.join("GeoIP.dat")).unwrap(),
                b"new-data"
            );
        }
    }

    #[tokio::test]
    async fn rate_limited_geo_release_reports_retry_hint_without_raw_urls() {
        use crate::download::tests::serve_responses;

        let (proxy, proxy_task) = serve_responses(vec![
            b"HTTP/1.1 403 Forbidden\r\nX-RateLimit-Remaining: 0\r\nRetry-After: 900\r\nContent-Length: 0\r\n\r\n"
                .to_vec(),
        ])
        .await;
        let (endpoint, origin_task) = serve_responses(vec![
            b"HTTP/1.1 403 Forbidden\r\nContent-Length: 55\r\n\r\n{\"message\":\"API rate limit exceeded for 203.0.113.10\"}".to_vec(),
        ])
        .await;
        let routes: Vec<_> = crate::network::routes(None, Some(proxy))
            .iter()
            .map(DownloadRoute::new)
            .collect();
        let error = fetch_release_via(&routes, &endpoint)
            .await
            .err()
            .unwrap()
            .to_string();
        assert_eq!(
            error,
            "Geo 发布信息获取失败：系统代理：GitHub 暂时限制请求，请约 15 分钟后再试；直连：GitHub 暂时限制请求，请稍后再试"
        );
        assert!(!error.contains("http://") && !error.contains("https://"));
        assert_eq!(
            crate::error_message::localize(&error, crate::config::Language::English),
            "Could not retrieve Geo release information: System proxy: GitHub is temporarily rate limiting requests; retry in about 15 minutes; Direct: GitHub is temporarily rate limiting requests; retry later"
        );
        proxy_task.await.unwrap();
        origin_task.await.unwrap();
    }
}
