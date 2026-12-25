//! Managed Mihomo core download, verification, architecture validation, and atomic storage.
//! Every downloaded version lives in `<data_dir>/cores/mihomo/<tag>/`, next to the saved
//! selection. Unprivileged modes run the selected version directly; privileged TUN modes
//! only execute binaries explicitly synchronized into each platform's root/SYSTEM-protected
//! core directory after administrator authorization.
use crate::config::{Language, atomic_write, persist_file};
use anyhow::{Context, Result, bail, ensure};
use flate2::{Crc, read::DeflateDecoder, read::GzDecoder};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, symlink_metadata},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::io::AsyncWriteExt;

pub const REPOSITORY: &str = "MetaCubeX/mihomo";
pub const RELEASES_URL: &str = "https://api.github.com/repos/MetaCubeX/mihomo/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/MetaCubeX/mihomo/releases";
/// Older releases reject the client's default `mips` TUN stack.
pub const MINIMUM_VERSION: &str = "v1.19.31";
const RELEASE_TAG_URL: &str = "https://api.github.com/repos/MetaCubeX/mihomo/releases/tags/";
const RELEASE_LIST_URL: &str = "https://api.github.com/repos/MetaCubeX/mihomo/releases?per_page=10";
const MANIFEST_FILE: &str = "manifest.json";
const CORE_MANIFEST_FILE: &str = "core.json";
const SELECTION_FILE: &str = "selection.json";
const MAX_METADATA_BYTES: usize = 1024 * 1024;
// One release lists every platform's assets, so ten of them are close to 3 MiB.
const MAX_RELEASE_LIST_BYTES: usize = 8 * 1024 * 1024;
const MAX_CHECKSUM_BYTES: usize = 128 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 160 * 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 192 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundledMihomo {
    pub version: String,
    pub exe_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledMihomo {
    pub tag: String,
    pub version: String,
    pub asset: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    pub installed_at: u64,
    /// Measured from the binary whenever the installed versions are listed.
    #[serde(default)]
    pub size: u64,
}

/// Which core to run: the newest usable one, the bundled one, or a pinned download.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Selection {
    #[default]
    Auto,
    Bundled,
    Version(String),
}

impl Selection {
    pub fn parse(value: &str) -> Result<Self> {
        match value.trim() {
            "auto" => Ok(Self::Auto),
            "bundled" => Ok(Self::Bundled),
            other => canonical_tag(other)
                .map(Self::Version)
                .context("内核版本应为 auto、bundled 或 v1.19.36 这样的正式版本号"),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Auto => "auto",
            Self::Bundled => "bundled",
            Self::Version(tag) => tag,
        }
    }
}

impl TryFrom<String> for Selection {
    type Error = anyhow::Error;
    fn try_from(value: String) -> Result<Self> {
        Self::parse(&value)
    }
}

impl From<Selection> for String {
    fn from(value: Selection) -> Self {
        value.as_str().to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MihomoRelease {
    pub tag: String,
    pub version: String,
    pub published_at: Option<String>,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub asset_sha256: Option<String>,
    pub checksums_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckOutcome {
    UpToDate {
        current: String,
    },
    Available {
        current: String,
        latest: MihomoRelease,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum UpdateOutcome {
    UpToDate {
        version: String,
    },
    Installed {
        installed: InstalledMihomo,
        previous_version: Option<String>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MihomoStatus {
    pub bundled_version: Option<String>,
    pub selection: Selection,
    /// The downloaded version the selection resolves to; `None` means the bundled core.
    pub active_download: Option<String>,
    /// Downloaded versions, newest first.
    pub versions: Vec<InstalledMihomo>,
}

impl MihomoStatus {
    pub fn read(root: &Path, bundled: Option<&BundledMihomo>) -> Self {
        let versions = installed_versions(root);
        let selection = selection(root);
        let active_download = resolve(&selection, bundled, &versions).map(|item| item.tag.clone());
        Self {
            bundled_version: bundled.map(|item| item.version.clone()),
            selection,
            active_download,
            versions,
        }
    }

    pub fn current_version(&self) -> Option<&str> {
        self.active_download
            .as_deref()
            .or(self.bundled_version.as_deref())
    }

    pub fn display_status(&self, language: Language) -> String {
        let english = language == Language::English;
        let version = self.current_version().unwrap_or("-");
        let source = match (&self.selection, &self.active_download) {
            (Selection::Auto, _) if english => "newest version, automatic",
            (Selection::Auto, _) => "自动使用最新",
            (_, None) if english => "bundled",
            (_, None) => "内置",
            (_, Some(_)) if english => "selected version",
            (_, Some(_)) => "指定版本",
        };
        format!("{version} · {source}")
    }
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

pub fn binary_name() -> &'static str {
    if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    }
}

pub fn core_dir(root: &Path) -> PathBuf {
    root.join("cores").join("mihomo")
}

fn version_dir(root: &Path, tag: &str) -> PathBuf {
    core_dir(root).join(tag)
}

pub fn binary_path(root: &Path, tag: &str) -> PathBuf {
    version_dir(root, tag).join(binary_name())
}

pub fn platform_target() -> Option<(&'static str, &'static str)> {
    let os = if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "amd64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        return None;
    };
    Some((os, arch))
}

pub fn arch_label(arch: &str) -> &'static str {
    match arch {
        "arm64" => "arm64",
        _ => "x64",
    }
}

pub fn read_bundled_info(resources: &Path) -> Option<BundledMihomo> {
    let bytes = fs::read(resources.join(CORE_MANIFEST_FILE)).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let version = value.get("version")?.as_str()?.trim();
    let exe_sha256 = value.get("exe_sha256")?.as_str()?.trim();
    if version.is_empty() || !valid_sha256_hex(exe_sha256) {
        return None;
    }
    Some(BundledMihomo {
        version: version.to_owned(),
        exe_sha256: exe_sha256.to_ascii_lowercase(),
    })
}

fn read_installed(root: &Path, tag: &str) -> Option<InstalledMihomo> {
    let info = symlink_metadata(binary_path(root, tag)).ok()?;
    if !info.is_file() || info.len() == 0 {
        return None;
    }
    let bytes = fs::read(version_dir(root, tag).join(MANIFEST_FILE)).ok()?;
    let mut item: InstalledMihomo = serde_json::from_slice(&bytes).ok()?;
    if item.tag != tag || !valid_sha256_hex(&item.sha256) {
        return None;
    }
    item.size = info.len();
    Some(item)
}

/// Downloaded versions, newest first. Incomplete directories are ignored.
pub fn installed_versions(root: &Path) -> Vec<InstalledMihomo> {
    let Ok(entries) = fs::read_dir(core_dir(root)) else {
        return Vec::new();
    };
    let mut versions: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let tag = canonical_tag(&name).filter(|tag| *tag == name)?;
            Some((parse_version(&tag)?, read_installed(root, &tag)?))
        })
        .collect();
    versions.sort_by(|a, b| b.0.cmp(&a.0));
    versions.into_iter().map(|(_, item)| item).collect()
}

pub fn selection(root: &Path) -> Selection {
    #[derive(Deserialize)]
    struct Saved {
        version: Selection,
    }
    fs::read(core_dir(root).join(SELECTION_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
        .map(|saved| saved.version)
        .unwrap_or_default()
}

pub fn save_selection(root: &Path, selection: &Selection) -> Result<()> {
    let dir = core_dir(root);
    fs::create_dir_all(&dir).context("无法创建 Mihomo 内核目录")?;
    atomic_write(
        &dir.join(SELECTION_FILE),
        &serde_json::to_vec_pretty(&serde_json::json!({"version": selection}))?,
    )
    .context("无法保存内核版本选择")
}

/// The downloaded version to run, or `None` for the bundled core. A pinned
/// version that is no longer present falls back to the automatic choice.
fn resolve<'a>(
    selection: &Selection,
    bundled: Option<&BundledMihomo>,
    versions: &'a [InstalledMihomo],
) -> Option<&'a InstalledMihomo> {
    match selection {
        Selection::Bundled => return None,
        Selection::Version(tag) => {
            if let Some(item) = versions.iter().find(|item| item.tag == *tag) {
                return Some(item);
            }
        }
        Selection::Auto => {}
    }
    let newest = versions.iter().find(|item| supported(&item.tag))?;
    let bundled = bundled.and_then(|item| parse_version(&item.version));
    bundled
        .is_none_or(|bundled| parse_version(&newest.tag).is_some_and(|newest| newest > bundled))
        .then_some(newest)
}

/// Resolve `selection` against what is on disk; `None` means the bundled core.
pub fn resolve_selection(
    root: &Path,
    selection: &Selection,
    bundled: Option<&BundledMihomo>,
) -> Option<InstalledMihomo> {
    resolve(selection, bundled, &installed_versions(root)).cloned()
}

pub fn active(root: &Path, bundled: Option<&BundledMihomo>) -> Option<InstalledMihomo> {
    resolve_selection(root, &selection(root), bundled)
}

pub fn remove_version(root: &Path, tag: &str) -> Result<()> {
    let tag = canonical_tag(tag).context("内核版本号无效")?;
    let dir = version_dir(root, &tag);
    ensure!(dir.is_dir(), "未下载 Mihomo {tag}");
    // The manifest marks a complete version, so an interrupted removal can
    // never leave a listed version without its binary.
    match fs::remove_file(dir.join(MANIFEST_FILE)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(error).with_context(|| format!("无法删除 Mihomo {tag}"));
        }
        _ => {}
    }
    fs::remove_dir_all(&dir).with_context(|| format!("无法删除 Mihomo {tag}"))
}

/// Earlier versions kept a single updated core directly in the core directory.
/// Every step can be repeated after an interruption.
pub fn migrate_single_core(root: &Path) -> Result<()> {
    let dir = core_dir(root);
    let manifest = dir.join(MANIFEST_FILE);
    let Ok(bytes) = fs::read(&manifest) else {
        return Ok(());
    };
    let binary = dir.join(binary_name());
    let tag = serde_json::from_slice::<InstalledMihomo>(&bytes)
        .ok()
        .and_then(|item| canonical_tag(&item.tag).filter(|tag| *tag == item.tag))
        .context("原有的更新内核记录无效")?;
    let target = version_dir(root, &tag);
    fs::create_dir_all(&target)?;
    if binary.is_file() {
        fs::rename(&binary, target.join(binary_name()))?;
    }
    match fs::remove_file(dir.join(CORE_MANIFEST_FILE)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    fs::rename(&manifest, target.join(MANIFEST_FILE))?;
    Ok(())
}

/// `v1.19.36` for either spelling of a formal release; `None` for anything
/// else. The result is safe to use as a directory name.
pub fn canonical_tag(value: &str) -> Option<String> {
    let version = parse_version(value)?;
    (version.pre.is_empty() && version.build.is_empty()).then(|| format!("v{version}"))
}

pub fn supported(tag: &str) -> bool {
    parse_version(tag) >= parse_version(MINIMUM_VERSION)
}

pub fn valid_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn parse_version(tag: &str) -> Option<Version> {
    let trimmed = tag.trim().strip_prefix('v').unwrap_or(tag.trim());
    Version::parse(trimmed).ok()
}

pub fn expected_asset_name(tag: &str, os: &str, arch: &str) -> Result<String> {
    let ext = if os == "windows" { "zip" } else { "gz" };
    let arch_part = match arch {
        "amd64" => "amd64-compatible",
        "arm64" => "arm64",
        other => bail!("不支持的 Mihomo 架构：{other}"),
    };
    Ok(format!("mihomo-{os}-{arch_part}-{tag}.{ext}"))
}

fn parse_digest(digest: Option<&str>) -> Option<String> {
    let raw = digest?.trim();
    let hex = raw.strip_prefix("sha256:").unwrap_or(raw).trim();
    valid_sha256_hex(hex).then(|| hex.to_ascii_lowercase())
}

fn select_release(release: &GithubRelease, os: &str, arch: &str) -> Result<MihomoRelease> {
    ensure!(
        !release.draft && !release.prerelease,
        "Mihomo 最新版本不是正式发布版本"
    );
    let version = parse_version(&release.tag_name).context("Mihomo 发布版本号无效")?;
    let expected = expected_asset_name(&release.tag_name, os, arch)?;
    let asset = release
        .assets
        .iter()
        .find(|item| item.name == expected)
        .with_context(|| format!("当前平台（{os}-{arch}）暂未提供 Mihomo 发布包 {expected}"))?;
    let asset_sha256 = parse_digest(asset.digest.as_deref());
    let checksums_url = release
        .assets
        .iter()
        .find(|item| {
            matches!(
                item.name.to_ascii_lowercase().as_str(),
                "sha256sum.txt" | "checksums.txt" | "sha256sums.txt"
            )
        })
        .map(|item| item.browser_download_url.clone());
    ensure!(
        asset_sha256.is_some() || checksums_url.is_some(),
        "Mihomo 发布缺少 SHA256 校验信息，已取消更新"
    );
    Ok(MihomoRelease {
        tag: release.tag_name.clone(),
        version: version.to_string(),
        published_at: release.published_at.clone(),
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        asset_sha256,
        checksums_url,
    })
}

pub fn parse_checksum_file(text: &str, expected_filename: &str) -> Result<String> {
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if !valid_sha256_hex(hash) {
            continue;
        }
        let Some(filename) = parts.next() else {
            continue;
        };
        let normalized = filename.trim_start_matches('*');
        if normalized == expected_filename || normalized.ends_with(&format!("/{expected_filename}"))
        {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    bail!("Mihomo 校验文件中未找到 {expected_filename} 的 SHA256 记录")
}

/// Verify the extracted binary matches the target OS and CPU architecture header.
pub fn validate_binary_header(path: &Path, os: &str, arch: &str) -> Result<()> {
    let mut file = File::open(path).context("无法打开待校验的 Mihomo 内核文件")?;
    let len = file.metadata()?.len();
    ensure!(
        (64..=MAX_BINARY_BYTES).contains(&len),
        "Mihomo 内核文件体积异常"
    );
    let mut header = [0u8; 64];
    file.read_exact(&mut header)
        .context("无法读取 Mihomo 内核文件头")?;
    match os {
        "linux" => {
            ensure!(
                &header[0..4] == b"\x7fELF" && header[4] == 2 && header[5] == 1,
                "Mihomo 内核不是 64 位 ELF 可执行文件"
            );
            let machine = u16::from_le_bytes([header[18], header[19]]);
            let expected = match arch {
                "amd64" => 0x003Eu16,
                "arm64" => 0x00B7u16,
                other => bail!("不支持的 Linux 架构：{other}"),
            };
            ensure!(
                machine == expected,
                "Mihomo 内核架构与当前系统不匹配（ELF machine=0x{machine:04x}）"
            );
        }
        "darwin" => {
            let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
            ensure!(
                magic == 0xFEED_FACF,
                "Mihomo 内核不是 64 位 Mach-O 可执行文件"
            );
            let cpu = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
            let expected = match arch {
                "amd64" => 0x0100_0007u32,
                "arm64" => 0x0100_000Cu32,
                other => bail!("不支持的 macOS 架构：{other}"),
            };
            ensure!(
                cpu == expected,
                "Mihomo 内核架构与当前 macOS 不匹配（cpu=0x{cpu:08x}）"
            );
        }
        "windows" => {
            ensure!(
                &header[0..2] == b"MZ",
                "Mihomo 内核不是有效的 Windows PE 文件"
            );
            let pe_offset =
                u32::from_le_bytes([header[60], header[61], header[62], header[63]]) as u64;
            ensure!(
                pe_offset <= len.saturating_sub(6),
                "Mihomo 内核 PE 头部偏移无效"
            );
            file.seek(SeekFrom::Start(pe_offset))?;
            let mut pe = [0u8; 6];
            file.read_exact(&mut pe)?;
            ensure!(&pe[0..4] == b"PE\0\0", "Mihomo 内核缺少有效的 PE 签名");
            let machine = u16::from_le_bytes([pe[4], pe[5]]);
            let expected = match arch {
                "amd64" => 0x8664u16,
                "arm64" => 0xAA64u16,
                other => bail!("不支持的 Windows 架构：{other}"),
            };
            ensure!(
                machine == expected,
                "Mihomo 内核架构与当前 Windows 不匹配（machine=0x{machine:04x}）"
            );
        }
        other => bail!("不支持的系统类型：{other}"),
    }
    Ok(())
}

fn api_client(route: &crate::network::Route) -> Result<reqwest::Client> {
    Ok(route
        .apply(
            crate::network::client_builder()
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(20))
                .user_agent(format!("clash-of-rust/{}", crate::VERSION)),
        )?
        .build()?)
}

fn download_client(route: &crate::network::Route) -> Result<reqwest::Client> {
    Ok(route
        .apply(
            crate::network::client_builder()
                .connect_timeout(Duration::from_secs(15))
                .user_agent(format!("clash-of-rust/{}", crate::VERSION)),
        )?
        .build()?)
}

async fn fetch_metadata_via<T: serde::de::DeserializeOwned>(
    routes: &[crate::network::Route],
    endpoint: &str,
    limit: usize,
) -> Result<T> {
    let mut errors = Vec::new();
    for route in routes {
        let result = async {
            let client = api_client(route)?;
            let response = client
                .get(endpoint)
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .send()
                .await
                .map_err(|error| crate::network::request_error(error, "GitHub API"))?;
            let mut response = crate::update::metadata::check_github_response(response).await?;
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                if bytes.len() + chunk.len() > limit {
                    bail!("Mihomo 发布元数据超过大小限制");
                }
                bytes.extend_from_slice(&chunk);
            }
            serde_json::from_slice::<T>(&bytes).context("Mihomo 发布信息格式无效")
        }
        .await;
        match result {
            Ok(release) => return Ok(release),
            Err(error) => errors.push(format!("{}：{error:#}", route.label)),
        }
    }
    bail!("获取 Mihomo 发布信息失败：{}", errors.join("；"))
}

async fn fetch_text_via(routes: &[crate::network::Route], url: &str) -> Result<String> {
    let mut errors = Vec::new();
    for route in routes {
        let result = async {
            let client = api_client(route)?;
            let response = client
                .get(url)
                .send()
                .await
                .map_err(|error| crate::network::request_error(error, "下载"))?;
            let mut response = crate::update::metadata::check_github_response(response).await?;
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                if bytes.len() + chunk.len() > MAX_CHECKSUM_BYTES {
                    bail!("Mihomo 校验文件超过大小限制");
                }
                bytes.extend_from_slice(&chunk);
            }
            String::from_utf8(bytes).context("Mihomo 校验文件编码无效")
        }
        .await;
        match result {
            Ok(text) => return Ok(text),
            Err(error) => errors.push(format!("{}：{error:#}", route.label)),
        }
    }
    bail!("Mihomo 校验文件下载失败：{}", errors.join("；"))
}

async fn download_verified_archive(
    routes: &[crate::network::Route],
    release: &MihomoRelease,
    expected_sha256: &str,
    directory: &Path,
) -> Result<tempfile::NamedTempFile> {
    ensure!(
        release.asset_size > 0 && release.asset_size <= MAX_ARCHIVE_BYTES,
        "Mihomo 安装包大小异常"
    );
    let mut errors = Vec::new();
    for (index, route) in routes.iter().enumerate() {
        let has_fallback = index + 1 < routes.len();
        for attempt in 0..2 {
            let result = async {
                let client = download_client(route)?;
                let response = crate::download::response(client.get(&release.asset_url)).await?;
                let mut response = crate::update::metadata::check_github_response(response).await?;
                crate::download::require_complete_response(&response)?;
                if response
                    .content_length()
                    .is_some_and(|size| size != release.asset_size)
                {
                    bail!("Mihomo 归档大小与发布信息不一致");
                }
                let temporary = tempfile::NamedTempFile::new_in(directory)?;
                let file = tokio::fs::File::from_std(temporary.reopen()?);
                let mut writer =
                    tokio::io::BufWriter::with_capacity(crate::download::BUFFER_CAPACITY, file);
                let mut watchdog = crate::download::Watchdog::new(crate::download::monitor_slow(
                    has_fallback,
                    attempt,
                ));
                let mut hash = Sha256::new();
                let mut written = 0u64;
                while let Some(chunk) = watchdog.chunk(&mut response).await? {
                    let bytes = chunk.as_ref();
                    written += bytes.len() as u64;
                    if written > release.asset_size || written > MAX_ARCHIVE_BYTES {
                        bail!("Mihomo 归档超过预期大小");
                    }
                    hash.update(bytes);
                    writer.write_all(bytes).await?;
                }
                writer.flush().await?;
                writer.into_inner().sync_all().await?;
                let actual = crate::file_hash::hex(hash.finalize());
                ensure!(
                    written == release.asset_size && actual.eq_ignore_ascii_case(expected_sha256),
                    "Mihomo 归档 SHA256 或大小校验失败，已有内核保持不变"
                );
                Ok::<_, anyhow::Error>(temporary)
            }
            .await;
            match result {
                Ok(file) => return Ok(file),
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
    bail!("Mihomo 下载失败：{}", errors.join("；"))
}

fn extract_gzip_binary(archive_path: &Path, directory: &Path) -> Result<tempfile::NamedTempFile> {
    let file = File::open(archive_path).context("无法打开下载的 Mihomo 归档")?;
    let mut decoder = GzDecoder::new(file);
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let count = decoder.read(&mut buf).context("解压 Mihomo 归档失败")?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        ensure!(
            total <= MAX_BINARY_BYTES,
            "解压后的 Mihomo 内核超过大小上限"
        );
        temp.as_file_mut().write_all(&buf[..count])?;
    }
    ensure!(total > 0, "解压后的 Mihomo 内核为空");
    temp.as_file_mut().flush()?;
    temp.as_file_mut().sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o755))?;
    }
    Ok(temp)
}

fn extract_zip_exe_binary(
    archive_path: &Path,
    directory: &Path,
) -> Result<tempfile::NamedTempFile> {
    let mut file = File::open(archive_path).context("无法打开下载的 Mihomo ZIP 归档")?;
    let file_len = file.metadata()?.len();
    ensure!(
        (22..=MAX_ARCHIVE_BYTES).contains(&file_len),
        "Mihomo ZIP 归档大小无效"
    );
    let search_len = file_len.min(65_557) as usize;
    file.seek(SeekFrom::Start(file_len - search_len as u64))?;
    let mut tail = vec![0u8; search_len];
    file.read_exact(&mut tail)?;
    let eocd_pos = tail
        .windows(4)
        .rposition(|window| window == [0x50, 0x4B, 0x05, 0x06])
        .context("Mihomo ZIP 归档缺少中央目录尾部")?;
    ensure!(eocd_pos + 22 <= tail.len(), "Mihomo ZIP 尾部不完整");
    let eocd = &tail[eocd_pos..];
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]) as usize;
    let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as u64;
    let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;
    ensure!(
        total_entries <= 64
            && cd_size <= 1024 * 1024
            && cd_offset.saturating_add(cd_size) <= file_len,
        "Mihomo ZIP 中央目录超出边界"
    );
    file.seek(SeekFrom::Start(cd_offset))?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd)?;

    let mut cursor = 0usize;
    let mut target: Option<(u16, u32, u64, u64, u64)> = None;
    for _ in 0..total_entries {
        ensure!(cursor + 46 <= cd.len(), "Mihomo ZIP 中央目录条目损坏");
        let entry = &cd[cursor..];
        ensure!(&entry[0..4] == b"PK\x01\x02", "Mihomo ZIP 中央目录签名无效");
        let method = u16::from_le_bytes([entry[10], entry[11]]);
        let expected_crc = u32::from_le_bytes([entry[16], entry[17], entry[18], entry[19]]);
        let comp_size = u32::from_le_bytes([entry[20], entry[21], entry[22], entry[23]]) as u64;
        let uncomp_size = u32::from_le_bytes([entry[24], entry[25], entry[26], entry[27]]) as u64;
        let name_len = u16::from_le_bytes([entry[28], entry[29]]) as usize;
        let extra_len = u16::from_le_bytes([entry[30], entry[31]]) as usize;
        let comment_len = u16::from_le_bytes([entry[32], entry[33]]) as usize;
        let local_offset = u32::from_le_bytes([entry[42], entry[43], entry[44], entry[45]]) as u64;
        ensure!(
            cursor + 46 + name_len + extra_len + comment_len <= cd.len(),
            "Mihomo ZIP 条目长度越界"
        );
        let name = std::str::from_utf8(&entry[46..46 + name_len])
            .context("Mihomo ZIP 条目路径不是有效 UTF-8")?;
        cursor += 46 + name_len + extra_len + comment_len;

        if name.ends_with('/')
            || name.contains("..")
            || name.starts_with('/')
            || name.contains('\\')
        {
            continue;
        }
        let leaf = name.rsplit('/').next().unwrap_or(name);
        if leaf.to_ascii_lowercase().ends_with(".exe")
            && leaf.to_ascii_lowercase().contains("mihomo")
        {
            ensure!(
                uncomp_size > 0 && uncomp_size <= MAX_BINARY_BYTES && comp_size <= file_len,
                "Mihomo ZIP 内可执行文件大小异常"
            );
            target = Some((method, expected_crc, comp_size, uncomp_size, local_offset));
            break;
        }
    }
    let (method, expected_crc, comp_size, uncomp_size, local_offset) =
        target.context("下载的 ZIP 归档中未找到 Mihomo 可执行文件")?;
    ensure!(
        matches!(method, 0 | 8),
        "Mihomo ZIP 使用了不支持的压缩方法：{method}"
    );
    ensure!(
        local_offset.saturating_add(30) <= file_len,
        "Mihomo ZIP 本地头偏移无效"
    );
    file.seek(SeekFrom::Start(local_offset))?;
    let mut local = [0u8; 30];
    file.read_exact(&mut local)?;
    ensure!(&local[0..4] == b"PK\x03\x04", "Mihomo ZIP 本地头签名无效");
    let local_name_len = u16::from_le_bytes([local[26], local[27]]) as u64;
    let local_extra_len = u16::from_le_bytes([local[28], local[29]]) as u64;
    let data_offset = local_offset
        .saturating_add(30)
        .saturating_add(local_name_len)
        .saturating_add(local_extra_len);
    ensure!(
        data_offset.saturating_add(comp_size) <= file_len,
        "Mihomo ZIP 压缩数据超出文件边界"
    );
    file.seek(SeekFrom::Start(data_offset))?;

    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    let mut crc = Crc::new();
    let mut total = 0u64;
    let mut buf = [0u8; 64 * 1024];
    let limited = file.take(comp_size);
    let mut reader: Box<dyn Read> = if method == 0 {
        Box::new(limited)
    } else {
        Box::new(DeflateDecoder::new(limited))
    };
    loop {
        let count = reader.read(&mut buf).context("解压 Mihomo ZIP 数据失败")?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        ensure!(
            total <= uncomp_size && total <= MAX_BINARY_BYTES,
            "解压后的 Mihomo 内核超过预期体积"
        );
        crc.update(&buf[..count]);
        temp.as_file_mut().write_all(&buf[..count])?;
    }
    ensure!(total == uncomp_size, "Mihomo ZIP 解压后体积不完整");
    ensure!(crc.sum() == expected_crc, "Mihomo ZIP CRC32 校验失败");
    temp.as_file_mut().flush()?;
    temp.as_file_mut().sync_all()?;
    Ok(temp)
}

async fn fetch_release(
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<MihomoRelease> {
    let release = fetch_metadata_via(routes, endpoint, MAX_METADATA_BYTES).await?;
    select_release(&release, os, arch)
}

/// The version an update would replace: the newest one already available,
/// whether or not the user has pinned an older one.
fn newest_available(root: &Path, bundled: Option<&BundledMihomo>) -> Option<String> {
    resolve_selection(root, &Selection::Auto, bundled)
        .map(|item| item.tag)
        .or_else(|| bundled.map(|item| item.version.clone()))
}

fn at_least(current: &str, other: &str) -> bool {
    match (parse_version(current), parse_version(other)) {
        (Some(current), Some(other)) => current >= other,
        _ => current == other,
    }
}

async fn check_update_from(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<CheckOutcome> {
    let latest = fetch_release(routes, endpoint, os, arch).await?;
    let current = newest_available(root, bundled);
    Ok(match current {
        Some(current) if at_least(&current, &latest.tag) => CheckOutcome::UpToDate { current },
        current => CheckOutcome::Available {
            current: current.unwrap_or_else(|| "-".into()),
            latest,
        },
    })
}

pub async fn check_update(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
) -> Result<CheckOutcome> {
    let (os, arch) = platform_target().context("当前平台不支持自动更新 Mihomo 内核")?;
    check_update_from(root, bundled, routes, RELEASES_URL, os, arch).await
}

fn usable_releases(releases: &[GithubRelease], os: &str, arch: &str) -> Vec<MihomoRelease> {
    let mut usable: Vec<_> = releases
        .iter()
        .filter(|release| canonical_tag(&release.tag_name).as_ref() == Some(&release.tag_name))
        .filter(|release| supported(&release.tag_name))
        .filter_map(|release| select_release(release, os, arch).ok())
        .collect();
    usable.sort_by_key(|release| std::cmp::Reverse(parse_version(&release.tag)));
    usable
}

/// Recent formal releases that run on this platform, newest first.
pub async fn list_releases(routes: &[crate::network::Route]) -> Result<Vec<MihomoRelease>> {
    let (os, arch) = platform_target().context("当前平台不支持自动更新 Mihomo 内核")?;
    let releases: Vec<GithubRelease> =
        fetch_metadata_via(routes, RELEASE_LIST_URL, MAX_RELEASE_LIST_BYTES).await?;
    let releases = usable_releases(&releases, os, arch);
    ensure!(!releases.is_empty(), "暂未找到适用于当前平台的 Mihomo 版本");
    Ok(releases)
}

pub struct StagedMihomo {
    pub extracted: tempfile::NamedTempFile,
    pub record: InstalledMihomo,
}

impl StagedMihomo {
    /// Add the verified version next to the existing ones. The manifest is
    /// written last, so an interrupted installation is never listed.
    pub fn commit(self, root: &Path) -> Result<InstalledMihomo> {
        let dir = version_dir(root, &self.record.tag);
        fs::create_dir_all(&dir).context("无法创建 Mihomo 内核目录")?;
        persist_file(self.extracted, &dir.join(binary_name()))
            .context("无法安装新版 Mihomo 内核")?;
        atomic_write(
            &dir.join(MANIFEST_FILE),
            &serde_json::to_vec_pretty(&self.record)?,
        )
        .context("无法保存 Mihomo 版本记录")?;
        Ok(self.record)
    }
}

pub enum StageOutcome {
    UpToDate(InstalledMihomo),
    BundledUpToDate { version: String },
    Staged(Box<StagedMihomo>),
}

/// Download and verify one release unless it is already available locally.
async fn stage_release(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
    release: MihomoRelease,
    os: &str,
    arch: &str,
) -> Result<StageOutcome> {
    let tag = canonical_tag(&release.tag).context("Mihomo 发布版本号无效")?;
    ensure!(
        tag == release.tag && supported(&tag),
        "Mihomo {} 与当前软件不兼容，请选择 {MINIMUM_VERSION} 或更新的版本",
        release.tag
    );
    if let Some(existing) = read_installed(root, &tag) {
        return Ok(StageOutcome::UpToDate(existing));
    }
    if let Some(bundled) = bundled
        && canonical_tag(&bundled.version).as_ref() == Some(&tag)
    {
        return Ok(StageOutcome::BundledUpToDate {
            version: bundled.version.clone(),
        });
    }
    let dir = core_dir(root);
    fs::create_dir_all(&dir).context("无法创建 Mihomo 内核目录")?;
    let expected_sha256 = match &release.asset_sha256 {
        Some(hex) => hex.clone(),
        None => {
            let url = release
                .checksums_url
                .as_deref()
                .context("Mihomo 发布缺少校验文件")?;
            let text = fetch_text_via(routes, url).await?;
            parse_checksum_file(&text, &release.asset_name)?
        }
    };
    let archive = download_verified_archive(routes, &release, &expected_sha256, &dir).await?;
    let archive_path = archive.path().to_path_buf();
    let is_zip = release.asset_name.ends_with(".zip");
    let os_owned = os.to_owned();
    let arch_owned = arch.to_owned();
    let (extracted, sha256, size) = tokio::task::spawn_blocking(move || -> Result<_> {
        let extracted = if is_zip {
            extract_zip_exe_binary(&archive_path, &dir)?
        } else {
            extract_gzip_binary(&archive_path, &dir)?
        };
        validate_binary_header(extracted.path(), &os_owned, &arch_owned)?;
        let (sha256, size) = crate::file_hash::hash_file(extracted.path())?;
        Ok((extracted, sha256, size))
    })
    .await??;
    let record = InstalledMihomo {
        tag,
        version: release.version,
        asset: release.asset_name,
        sha256,
        published_at: release.published_at,
        installed_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        size,
    };
    Ok(StageOutcome::Staged(Box::new(StagedMihomo {
        extracted,
        record,
    })))
}

async fn stage_latest_from(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<StageOutcome> {
    let release = fetch_release(routes, endpoint, os, arch).await?;
    if let Some(bundled) = bundled
        && at_least(&bundled.version, &release.tag)
    {
        return Ok(StageOutcome::BundledUpToDate {
            version: bundled.version.clone(),
        });
    }
    stage_release(root, bundled, routes, release, os, arch).await
}

pub async fn stage_latest(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
) -> Result<StageOutcome> {
    let (os, arch) = platform_target().context("当前平台不支持自动更新 Mihomo 内核")?;
    stage_latest_from(root, bundled, routes, RELEASES_URL, os, arch).await
}

/// Download one formal release by version number.
pub async fn stage_version(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
    tag: &str,
) -> Result<StageOutcome> {
    let (os, arch) = platform_target().context("当前平台不支持自动更新 Mihomo 内核")?;
    let tag = canonical_tag(tag).context("内核版本号无效")?;
    ensure!(
        supported(&tag),
        "Mihomo {tag} 与当前软件不兼容，请选择 {MINIMUM_VERSION} 或更新的版本"
    );
    if let Some(existing) = read_installed(root, &tag) {
        return Ok(StageOutcome::UpToDate(existing));
    }
    let endpoint = format!("{RELEASE_TAG_URL}{tag}");
    let release = fetch_release(routes, &endpoint, os, arch).await?;
    ensure!(release.tag == tag, "Mihomo 发布版本与请求不一致");
    stage_release(root, bundled, routes, release, os, arch).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::DeflateEncoder, write::GzEncoder};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn fake_elf(arch: &str) -> Vec<u8> {
        let mut bytes = vec![0u8; 128];
        bytes[0..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 2;
        bytes[5] = 1;
        let machine = if arch == "arm64" {
            0x00B7u16
        } else {
            0x003Eu16
        };
        bytes[18..20].copy_from_slice(&machine.to_le_bytes());
        bytes
    }

    fn fake_macho(arch: &str) -> Vec<u8> {
        let mut bytes = vec![0u8; 128];
        bytes[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        let cpu = if arch == "arm64" {
            0x0100_000Cu32
        } else {
            0x0100_0007u32
        };
        bytes[4..8].copy_from_slice(&cpu.to_le_bytes());
        bytes
    }

    fn fake_pe(arch: &str) -> Vec<u8> {
        let mut bytes = vec![0u8; 128];
        bytes[0..2].copy_from_slice(b"MZ");
        bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
        bytes[64..68].copy_from_slice(b"PE\0\0");
        let machine = if arch == "arm64" {
            0xAA64u16
        } else {
            0x8664u16
        };
        bytes[68..70].copy_from_slice(&machine.to_le_bytes());
        bytes
    }

    fn build_gz(data: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    fn build_zip(name: &str, data: &[u8]) -> Vec<u8> {
        let mut crc = Crc::new();
        crc.update(data);
        let crc_val = crc.sum();
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).unwrap();
        let comp = encoder.finish().unwrap();

        let mut out = Vec::new();
        // Local file header
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc_val.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&comp);

        let cd_offset = out.len() as u32;
        // Central directory header
        out.extend_from_slice(b"PK\x01\x02");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc_val.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        let cd_size = (out.len() as u32) - cd_offset;

        // EOCD
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn validates_binary_headers_and_rejects_mismatched_architectures() {
        let dir = tempfile::tempdir().unwrap();
        for (os, arch, bytes) in [
            ("linux", "amd64", fake_elf("amd64")),
            ("linux", "arm64", fake_elf("arm64")),
            ("darwin", "amd64", fake_macho("amd64")),
            ("darwin", "arm64", fake_macho("arm64")),
            ("windows", "amd64", fake_pe("amd64")),
            ("windows", "arm64", fake_pe("arm64")),
        ] {
            let path = dir.path().join(format!("{os}-{arch}"));
            fs::write(&path, &bytes).unwrap();
            validate_binary_header(&path, os, arch).unwrap();
            let wrong_arch = if arch == "arm64" { "amd64" } else { "arm64" };
            assert!(validate_binary_header(&path, os, wrong_arch).is_err());
        }
        let zip_path = dir.path().join("mihomo.zip");
        fs::write(
            &zip_path,
            build_zip("mihomo-windows-amd64.exe", &fake_pe("amd64")),
        )
        .unwrap();
        let extracted = extract_zip_exe_binary(&zip_path, dir.path()).unwrap();
        validate_binary_header(extracted.path(), "windows", "amd64").unwrap();
    }

    #[test]
    fn parses_checksum_file() {
        let hash = "a".repeat(64);
        assert_eq!(
            parse_checksum_file(
                &format!("{hash}  mihomo-linux-arm64-v1.19.36.gz\n"),
                "mihomo-linux-arm64-v1.19.36.gz"
            )
            .unwrap(),
            hash
        );
    }

    fn bundled(version: &str) -> BundledMihomo {
        BundledMihomo {
            version: version.into(),
            exe_sha256: "0".repeat(64),
        }
    }

    fn record(tag: &str) -> InstalledMihomo {
        InstalledMihomo {
            tag: tag.into(),
            version: tag.trim_start_matches('v').into(),
            asset: format!("mihomo-{tag}"),
            sha256: "a".repeat(64),
            published_at: None,
            installed_at: 1_700_000_000,
            size: 0,
        }
    }

    fn add_version(root: &Path, tag: &str) {
        let mut extracted = tempfile::NamedTempFile::new().unwrap();
        extracted.write_all(b"core").unwrap();
        StagedMihomo {
            extracted,
            record: record(tag),
        }
        .commit(root)
        .unwrap();
    }

    #[test]
    fn automatic_selection_runs_the_newest_supported_version() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let shipped = bundled("v1.19.35");
        assert_eq!(selection(root), Selection::Auto);
        assert!(active(root, Some(&shipped)).is_none());

        for tag in ["v1.19.9", "v1.19.33", "v1.19.35"] {
            add_version(root, tag);
        }
        // Neither an older download nor the same version replaces the bundled core.
        assert!(active(root, Some(&shipped)).is_none());
        assert_eq!(
            installed_versions(root)
                .iter()
                .map(|item| (item.tag.as_str(), item.size))
                .collect::<Vec<_>>(),
            [("v1.19.35", 4), ("v1.19.33", 4), ("v1.19.9", 4)]
        );
        add_version(root, "v1.19.36");
        assert_eq!(active(root, Some(&shipped)).unwrap().tag, "v1.19.36");
        // A later client release can ship a newer core than the download.
        assert!(active(root, Some(&bundled("v1.20.0"))).is_none());
        // An unsupported download is never chosen automatically.
        for tag in ["v1.19.36", "v1.19.35", "v1.19.33"] {
            remove_version(root, tag).unwrap();
        }
        assert!(active(root, None).is_none());
        assert!(remove_version(root, "v1.19.36").is_err());
    }

    #[test]
    fn pinned_versions_persist_and_a_missing_one_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let shipped = bundled("v1.19.35");
        add_version(root, "v1.19.33");
        add_version(root, "v1.19.36");
        save_selection(root, &Selection::parse("1.19.33").unwrap()).unwrap();
        let status = MihomoStatus::read(root, Some(&shipped));
        assert_eq!(status.current_version(), Some("v1.19.33"));
        assert_eq!(
            status.display_status(Language::SimplifiedChinese),
            "v1.19.33 · 指定版本"
        );
        save_selection(root, &Selection::Bundled).unwrap();
        let status = MihomoStatus::read(root, Some(&shipped));
        assert_eq!(status.current_version(), Some("v1.19.35"));
        assert_eq!(
            status.display_status(Language::English),
            "v1.19.35 · bundled"
        );
        save_selection(root, &Selection::parse("v1.19.34").unwrap()).unwrap();
        assert_eq!(active(root, Some(&shipped)).unwrap().tag, "v1.19.36");
        fs::write(core_dir(root).join(SELECTION_FILE), b"{broken").unwrap();
        assert_eq!(selection(root), Selection::Auto);
    }

    #[test]
    fn version_names_cannot_leave_the_core_directory() {
        for value in [
            "../../x",
            "v1.19.36/..",
            "v1.19.36-alpha",
            "v1.19.36+1",
            "",
            "latest",
        ] {
            assert!(canonical_tag(value).is_none(), "{value}");
            assert!(Selection::parse(value).is_err(), "{value}");
        }
        assert_eq!(canonical_tag(" 1.19.36 ").as_deref(), Some("v1.19.36"));
        assert!(supported("v1.19.31") && supported("v1.20.0") && !supported("v1.19.30"));
    }

    #[test]
    fn a_single_updated_core_moves_into_its_version_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        migrate_single_core(root).unwrap();
        let cores = core_dir(root);
        fs::create_dir_all(&cores).unwrap();
        fs::write(cores.join(binary_name()), b"old core").unwrap();
        fs::write(cores.join(CORE_MANIFEST_FILE), b"{}").unwrap();
        // Records written before the size field must stay readable.
        let mut saved = serde_json::to_value(record("v1.19.36")).unwrap();
        saved.as_object_mut().unwrap().remove("size");
        fs::write(cores.join(MANIFEST_FILE), saved.to_string()).unwrap();
        migrate_single_core(root).unwrap();
        assert_eq!(active(root, Some(&bundled("v1.19.35"))).unwrap().size, 8);
        assert_eq!(fs::read_dir(&cores).unwrap().count(), 1);

        // An interruption after moving the binary resumes with the manifest.
        fs::rename(
            version_dir(root, "v1.19.36").join(MANIFEST_FILE),
            cores.join(MANIFEST_FILE),
        )
        .unwrap();
        assert!(installed_versions(root).is_empty());
        migrate_single_core(root).unwrap();
        assert_eq!(installed_versions(root).len(), 1);
    }

    #[test]
    fn release_list_keeps_only_usable_formal_versions() {
        let release = |tag: &str, prerelease: bool, digest: bool| GithubRelease {
            tag_name: tag.into(),
            draft: false,
            prerelease,
            published_at: Some("2026-12-24T00:00:00Z".into()),
            assets: vec![GithubAsset {
                name: format!("mihomo-linux-arm64-{tag}.gz"),
                browser_download_url: "https://example.com/core".into(),
                size: 10,
                digest: digest.then(|| format!("sha256:{}", "b".repeat(64))),
            }],
        };
        let releases = [
            release("Prerelease-Alpha", true, true),
            release("v1.19.31", false, true),
            release("v1.19.36", false, true),
            release("v1.19.35", false, false),
            release("v1.19.30", false, true),
        ];
        let tags = |arch| {
            usable_releases(&releases, "linux", arch)
                .into_iter()
                .map(|item| item.tag)
                .collect::<Vec<_>>()
        };
        assert_eq!(tags("arm64"), ["v1.19.36", "v1.19.31"]);
        assert!(tags("amd64").is_empty());
    }

    #[tokio::test]
    async fn downloads_verifies_adds_and_removes_a_version() {
        let payload = fake_elf("arm64");
        let gz = build_gz(&payload);
        let gz_sha = crate::file_hash::hex(Sha256::digest(&gz));
        let exe_sha = crate::file_hash::hex(Sha256::digest(&payload));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let gz_clone = gz.clone();
        let gz_sha_clone = gz_sha.clone();
        let server = tokio::spawn(async move {
            for _ in 0..5 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut req_buf = [0u8; 2048];
                let n = stream.read(&mut req_buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&req_buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (content_type, body): (&str, Vec<u8>) = if path == "/latest" {
                    let json = serde_json::json!({
                        "tag_name": "v1.19.36",
                        "draft": false,
                        "prerelease": false,
                        "assets": [{
                            "name": "mihomo-linux-arm64-v1.19.36.gz",
                            "browser_download_url": format!("http://{addr}/asset"),
                            "size": gz_clone.len(),
                            "digest": format!("sha256:{gz_sha_clone}"),
                        }]
                    });
                    ("application/json", serde_json::to_vec(&json).unwrap())
                } else {
                    ("application/octet-stream", gz_clone.clone())
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            }
        });

        let root = tempfile::tempdir().unwrap();
        let routes = vec![crate::network::Route {
            label: "直连",
            proxy: None,
        }];
        let shipped = bundled("v1.19.35");
        let endpoint = format!("http://{addr}/latest");
        let check = || {
            check_update_from(
                root.path(),
                Some(&shipped),
                &routes,
                &endpoint,
                "linux",
                "arm64",
            )
        };
        let stage = || {
            stage_latest_from(
                root.path(),
                Some(&shipped),
                &routes,
                &endpoint,
                "linux",
                "arm64",
            )
        };
        assert!(matches!(
            check().await.unwrap(),
            CheckOutcome::Available { current, latest }
                if current == "v1.19.35" && latest.tag == "v1.19.36"
        ));
        let StageOutcome::Staged(staged) = stage().await.unwrap() else {
            panic!("expected a staged core");
        };
        // Downloading alone changes nothing that is listed or run.
        assert!(installed_versions(root.path()).is_empty());
        let installed = staged.commit(root.path()).unwrap();
        assert_eq!(installed.tag, "v1.19.36");
        assert_eq!(installed.sha256, exe_sha);
        assert_eq!(
            fs::read(binary_path(root.path(), "v1.19.36")).unwrap(),
            payload
        );
        assert_eq!(active(root.path(), Some(&shipped)).unwrap().tag, "v1.19.36");

        // Pinning the bundled core does not offer the same download again.
        save_selection(root.path(), &Selection::Bundled).unwrap();
        assert!(matches!(
            check().await.unwrap(),
            CheckOutcome::UpToDate { current } if current == "v1.19.36"
        ));
        assert!(matches!(
            stage().await.unwrap(),
            StageOutcome::UpToDate(item) if item.tag == "v1.19.36"
        ));
        remove_version(root.path(), "v1.19.36").unwrap();
        assert!(installed_versions(root.path()).is_empty());
        server.abort();
    }
}
