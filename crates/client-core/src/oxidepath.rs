//! On-demand download, verification and atomic installation for the optional
//! Oxidepath proxy core (`Fu021/Oxidepath`). Never bundled into installers.
use crate::config::{Language, atomic_write, persist_file};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Local, Utc};
use flate2::read::GzDecoder;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, symlink_metadata},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::io::AsyncWriteExt;

pub const REPOSITORY: &str = "Fu021/Oxidepath";
pub const RELEASES_URL: &str = "https://api.github.com/repos/Fu021/Oxidepath/releases?per_page=10";
pub const RELEASES_PAGE: &str = "https://github.com/Fu021/Oxidepath/releases";
const MANIFEST_FILE: &str = "manifest.json";
const MAX_METADATA_BYTES: usize = 1024 * 1024;
const MAX_CHECKSUM_BYTES: usize = 8 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 160 * 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 192 * 1024 * 1024;
const MAX_TAR_SCAN_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledOxidepath {
    pub tag: String,
    pub version: String,
    pub asset: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    pub installed_at: u64,
}

impl InstalledOxidepath {
    pub fn display_status(&self, language: Language) -> String {
        let updated = i64::try_from(self.installed_at)
            .ok()
            .and_then(|value| DateTime::<Utc>::from_timestamp(value, 0))
            .map(|date| {
                date.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| language.text("暂无记录", "No record").to_owned());
        if language == Language::English {
            format!("Installed {} · Updated {}", self.tag, updated)
        } else {
            format!("已安装 {} · 更新于 {}", self.tag, updated)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OxidepathRelease {
    pub tag: String,
    pub version: String,
    pub prerelease: bool,
    pub published_at: Option<String>,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub sha256_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckOutcome {
    UpToDate {
        current: String,
    },
    Available {
        current: Option<String>,
        latest: OxidepathRelease,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    UpToDate(InstalledOxidepath),
    Installed {
        installed: InstalledOxidepath,
        previous_tag: Option<String>,
    },
}

impl UpdateOutcome {
    pub fn installed(&self) -> &InstalledOxidepath {
        match self {
            Self::UpToDate(item)
            | Self::Installed {
                installed: item, ..
            } => item,
        }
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
}

pub fn binary_name() -> &'static str {
    if cfg!(windows) {
        "oxidepath.exe"
    } else {
        "oxidepath"
    }
}

pub fn core_dir(root: &Path) -> PathBuf {
    root.join("cores").join("oxidepath")
}

pub fn binary_path(root: &Path) -> PathBuf {
    core_dir(root).join(binary_name())
}

pub fn manifest_path(root: &Path) -> PathBuf {
    core_dir(root).join(MANIFEST_FILE)
}

pub fn platform_target() -> Option<(&'static str, &'static str)> {
    let os = if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        return None;
    };
    Some((os, arch))
}

pub fn installed_binary(root: &Path) -> Option<PathBuf> {
    let path = binary_path(root);
    let info = symlink_metadata(&path).ok()?;
    if !info.is_file() || info.len() == 0 {
        return None;
    }
    Some(path)
}

pub fn installed(root: &Path) -> Option<InstalledOxidepath> {
    installed_binary(root)?;
    let bytes = fs::read(manifest_path(root)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn status_text(root: &Path, language: Language) -> String {
    match installed(root) {
        Some(item) => item.display_status(language),
        None => {
            if platform_target().is_some() {
                language
                    .text(
                        "未安装，切换或启动时将自动下载最新版",
                        "Not installed; switching or starting will download the latest release",
                    )
                    .to_owned()
            } else {
                language
                    .text(
                        "当前平台暂未提供 Oxidepath 预编译包",
                        "No Oxidepath prebuilt package is available for this platform",
                    )
                    .to_owned()
            }
        }
    }
}

fn parse_release_version(tag: &str) -> Option<Version> {
    let trimmed = tag.trim().strip_prefix('v').unwrap_or(tag.trim());
    Version::parse(trimmed).ok()
}

fn select_release(releases: &[GithubRelease], os: &str, arch: &str) -> Result<OxidepathRelease> {
    let mut best: Option<(Version, OxidepathRelease)> = None;
    let mut saw_any_release = false;
    for release in releases {
        if release.draft {
            continue;
        }
        let Some(version) = parse_release_version(&release.tag_name) else {
            continue;
        };
        saw_any_release = true;
        let expected_names = [
            format!("oxidepath-{version}-{os}-{arch}.tar.gz"),
            format!("oxidepath-{version}-{os}-{arch}.zip"),
        ];
        let matched = expected_names.iter().find_map(|candidate| {
            let asset = release.assets.iter().find(|item| item.name == *candidate)?;
            let checksum_name = format!("{candidate}.sha256");
            let checksum = release
                .assets
                .iter()
                .find(|item| item.name == checksum_name)?;
            Some((asset, checksum))
        });
        let Some((asset, checksum)) = matched else {
            continue;
        };
        if best
            .as_ref()
            .is_some_and(|(current, _)| *current >= version)
        {
            continue;
        }
        best = Some((
            version.clone(),
            OxidepathRelease {
                tag: release.tag_name.clone(),
                version: version.to_string(),
                prerelease: release.prerelease,
                published_at: release.published_at.clone(),
                asset_name: asset.name.clone(),
                asset_url: asset.browser_download_url.clone(),
                asset_size: asset.size,
                sha256_url: checksum.browser_download_url.clone(),
            },
        ));
    }
    if let Some((_, release)) = best {
        return Ok(release);
    }
    if saw_any_release {
        bail!("当前平台（{os}-{arch}）暂未提供 Oxidepath 预编译包，请继续使用内置 mihomo");
    }
    bail!("未找到可用的 Oxidepath 发布版本")
}

pub fn parse_sha256_sidecar(text: &str, expected_filename: &str) -> Result<String> {
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        match parts.next() {
            None => return Ok(hash.to_ascii_lowercase()),
            Some(name) => {
                let normalized = name.trim_start_matches('*');
                let base = Path::new(normalized)
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or(normalized);
                if base == expected_filename {
                    return Ok(hash.to_ascii_lowercase());
                }
            }
        }
    }
    bail!("Oxidepath SHA256 校验文件格式无效或文件名不匹配")
}

fn download_client(route: &crate::network::Route) -> Result<reqwest::Client> {
    Ok(route
        .apply(
            crate::network::client_builder()
                .user_agent(format!("Clash-of-Rust/{}", crate::VERSION))
                .connect_timeout(Duration::from_secs(20))
                .read_timeout(Duration::from_secs(30))
                .timeout(Duration::from_secs(15 * 60)),
        )?
        .build()?)
}

async fn fetch_releases_via(
    routes: &[crate::network::Route],
    endpoint: &str,
) -> Result<Vec<GithubRelease>> {
    let mut errors = Vec::new();
    for route in routes {
        let result = async {
            let client = download_client(route)?;
            let response = client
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
                .map_err(|error| crate::network::request_error(error, "Oxidepath 发布信息"))?
            {
                if chunk.len() > MAX_METADATA_BYTES.saturating_sub(bytes.len()) {
                    bail!("Oxidepath 发布信息超过大小限制");
                }
                bytes.extend_from_slice(&chunk);
            }
            serde_json::from_slice::<Vec<GithubRelease>>(&bytes)
                .context("Oxidepath 发布信息格式无效")
        }
        .await;
        match result {
            Ok(releases) => return Ok(releases),
            Err(error) => errors.push(format!("{}：{error:#}", route.label)),
        }
    }
    bail!("Oxidepath 发布信息获取失败：{}", errors.join("；"))
}

async fn fetch_text_via(routes: &[crate::network::Route], url: &str) -> Result<String> {
    let mut errors = Vec::new();
    for route in routes {
        let result = async {
            let client = download_client(route)?;
            let response = crate::download::response(client.get(url)).await?;
            let mut response = crate::update::metadata::check_github_response(response).await?;
            crate::download::require_complete_response(&response)?;
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| crate::network::request_error(error, "Oxidepath 校验文件"))?
            {
                if chunk.len() > MAX_CHECKSUM_BYTES.saturating_sub(bytes.len()) {
                    bail!("Oxidepath 校验文件超过大小限制");
                }
                bytes.extend_from_slice(&chunk);
            }
            String::from_utf8(bytes).context("Oxidepath 校验文件编码无效")
        }
        .await;
        match result {
            Ok(text) => return Ok(text),
            Err(error) => errors.push(format!("{}：{error:#}", route.label)),
        }
    }
    bail!("Oxidepath 校验文件下载失败：{}", errors.join("；"))
}

async fn download_verified_archive(
    routes: &[crate::network::Route],
    release: &OxidepathRelease,
    expected_sha256: &str,
    directory: &Path,
) -> Result<tempfile::NamedTempFile> {
    ensure!(
        release.asset_size > 0 && release.asset_size <= MAX_ARCHIVE_BYTES,
        "Oxidepath 安装包大小异常"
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
                    bail!("Oxidepath 归档大小与发布信息不一致");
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
                        bail!("Oxidepath 归档超过预期大小");
                    }
                    hash.update(bytes);
                    writer.write_all(bytes).await?;
                }
                writer.flush().await?;
                writer.into_inner().sync_all().await?;
                let actual = crate::file_hash::hex(hash.finalize());
                ensure!(
                    written == release.asset_size && actual.eq_ignore_ascii_case(expected_sha256),
                    "Oxidepath 归档 SHA256 或大小校验失败，已有内核保持不变"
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
    bail!("Oxidepath 下载失败：{}", errors.join("；"))
}

fn parse_tar_octal(field: &[u8]) -> Result<u64> {
    let trimmed = field
        .iter()
        .copied()
        .take_while(|&byte| byte != 0)
        .collect::<Vec<_>>();
    let text = std::str::from_utf8(&trimmed)
        .context("tar 头部数值无效")?
        .trim();
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8).context("tar 头部八进制数值无效")
}

fn tar_string(field: &[u8]) -> Result<String> {
    let end = field
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(field.len());
    Ok(std::str::from_utf8(&field[..end])
        .context("tar 路径不是有效 UTF-8")?
        .to_owned())
}

fn safe_relative_entry(raw: &str) -> Result<PathBuf> {
    let path = Path::new(raw);
    ensure!(!path.is_absolute(), "归档包含非法绝对路径");
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => clean.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("归档包含非法路径跳转")
            }
        }
    }
    ensure!(!clean.as_os_str().is_empty(), "归档条目路径为空");
    Ok(clean)
}

fn matches_target_binary(entry_path: &Path, expected_binary: &str) -> bool {
    let components: Vec<_> = entry_path
        .components()
        .filter_map(|item| match item {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();
    match components.as_slice() {
        [name] => *name == expected_binary,
        [_, name] => *name == expected_binary,
        _ => false,
    }
}

fn extract_tar_gz_binary(
    archive_path: &Path,
    expected_binary: &str,
    directory: &Path,
) -> Result<tempfile::NamedTempFile> {
    let file = File::open(archive_path).context("无法打开下载的 Oxidepath 归档")?;
    let mut decoder = GzDecoder::new(file);
    let mut header = [0u8; 512];
    let mut total_scanned = 0u64;
    let mut pax_path: Option<String> = None;
    loop {
        let mut read = 0usize;
        while read < header.len() {
            let n = decoder
                .read(&mut header[read..])
                .context("解压 Oxidepath 归档失败")?;
            if n == 0 {
                if read == 0 {
                    break;
                }
                bail!("Oxidepath 归档意外截断");
            }
            read += n;
        }
        if read == 0 || header.iter().all(|&byte| byte == 0) {
            break;
        }
        total_scanned = total_scanned.saturating_add(512);
        ensure!(
            total_scanned <= MAX_TAR_SCAN_BYTES,
            "Oxidepath 归档解压超限"
        );
        let typeflag = header[156];
        let size = parse_tar_octal(&header[124..136])?;
        ensure!(size <= MAX_BINARY_BYTES, "Oxidepath 归档内单文件超过上限");
        let padded = size.div_ceil(512) * 512;
        total_scanned = total_scanned.saturating_add(padded);
        ensure!(
            total_scanned <= MAX_TAR_SCAN_BYTES,
            "Oxidepath 归档解压超限"
        );

        if typeflag == b'x' {
            let mut pax = vec![0u8; size as usize];
            decoder.read_exact(&mut pax)?;
            skip_padding(&mut decoder, padded - size)?;
            pax_path = parse_pax_path(&pax);
            continue;
        }
        if typeflag == b'L' {
            let mut long_name = vec![0u8; size as usize];
            decoder.read_exact(&mut long_name)?;
            skip_padding(&mut decoder, padded - size)?;
            pax_path = Some(tar_string(&long_name)?);
            continue;
        }

        let name = if let Some(override_name) = pax_path.take() {
            override_name
        } else {
            let prefix = tar_string(&header[345..500])?;
            let short = tar_string(&header[0..100])?;
            if prefix.is_empty() {
                short
            } else {
                format!("{prefix}/{short}")
            }
        };

        if matches!(typeflag, b'0' | 0) {
            let clean = safe_relative_entry(&name)?;
            if matches_target_binary(&clean, expected_binary) {
                ensure!(size > 0, "归档内的 Oxidepath 二进制为空");
                let mut temp = tempfile::NamedTempFile::new_in(directory)?;
                let mut limited = (&mut decoder).take(size);
                let copied = std::io::copy(&mut limited, temp.as_file_mut())
                    .context("提取 Oxidepath 二进制失败")?;
                ensure!(copied == size, "Oxidepath 二进制提取不完整");
                temp.as_file_mut().flush()?;
                temp.as_file_mut().sync_all()?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o755))?;
                }
                return Ok(temp);
            }
        } else if matches!(typeflag, b'1' | b'2') {
            // Skip symlinks/hardlinks safely; never materialize them on disk.
        }

        let mut discard = (&mut decoder).take(padded);
        std::io::copy(&mut discard, &mut std::io::sink())?;
    }
    bail!("下载的归档中未找到可执行文件 {expected_binary}")
}

fn skip_padding(reader: &mut impl Read, count: u64) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let mut limited = reader.take(count);
    std::io::copy(&mut limited, &mut std::io::sink())?;
    Ok(())
}

fn parse_pax_path(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?;
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once(' ')
            && let Some(path) = rest.strip_prefix("path=")
        {
            return Some(path.to_owned());
        }
    }
    None
}

pub async fn check_latest_from(
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<OxidepathRelease> {
    let releases = fetch_releases_via(routes, endpoint).await?;
    select_release(&releases, os, arch)
}

pub async fn install_latest_from(
    root: &Path,
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
    expected_binary: &str,
) -> Result<UpdateOutcome> {
    let release = check_latest_from(routes, endpoint, os, arch).await?;
    let current = installed(root);
    if let Some(existing) = current.as_ref()
        && existing.tag == release.tag
        && existing.asset == release.asset_name
        && installed_binary(root).is_some()
    {
        return Ok(UpdateOutcome::UpToDate(existing.clone()));
    }
    let dir = core_dir(root);
    fs::create_dir_all(&dir).context("无法创建 Oxidepath 内核目录")?;
    let sidecar = fetch_text_via(routes, &release.sha256_url).await?;
    let expected_sha256 = parse_sha256_sidecar(&sidecar, &release.asset_name)?;
    let archive = download_verified_archive(routes, &release, &expected_sha256, &dir).await?;
    ensure!(
        release.asset_name.ends_with(".tar.gz"),
        "暂不支持的 Oxidepath 归档格式：{}",
        release.asset_name
    );
    let archive_path = archive.path().to_path_buf();
    let dir_clone = dir.clone();
    let bin_name = expected_binary.to_owned();
    let extracted = tokio::task::spawn_blocking(move || {
        extract_tar_gz_binary(&archive_path, &bin_name, &dir_clone)
    })
    .await??;

    let destination = dir.join(expected_binary);
    persist_file(extracted, &destination)?;
    let installed_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let record = InstalledOxidepath {
        tag: release.tag,
        version: release.version,
        asset: release.asset_name,
        sha256: expected_sha256,
        published_at: release.published_at,
        installed_at,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&record)?;
    atomic_write(&manifest_path(root), &manifest_bytes)?;
    Ok(UpdateOutcome::Installed {
        installed: record,
        previous_tag: current.map(|item| item.tag),
    })
}

pub async fn install_latest(
    root: &Path,
    routes: &[crate::network::Route],
) -> Result<UpdateOutcome> {
    let (os, arch) = platform_target().context("当前平台暂不支持 Oxidepath 预编译内核")?;
    install_latest_from(root, routes, RELEASES_URL, os, arch, binary_name()).await
}

pub async fn check_latest(routes: &[crate::network::Route]) -> Result<OxidepathRelease> {
    let (os, arch) = platform_target().context("当前平台暂不支持 Oxidepath 预编译内核")?;
    check_latest_from(routes, RELEASES_URL, os, arch).await
}

pub async fn check_update(root: &Path, routes: &[crate::network::Route]) -> Result<CheckOutcome> {
    let release = check_latest(routes).await?;
    let current = installed(root);
    if let Some(existing) = current.as_ref() {
        if existing.tag == release.tag {
            return Ok(CheckOutcome::UpToDate {
                current: existing.tag.clone(),
            });
        }
        if let (Ok(cur), Ok(latest)) = (
            Version::parse(existing.version.trim().trim_start_matches('v')),
            Version::parse(release.version.trim().trim_start_matches('v')),
        ) && cur >= latest
        {
            return Ok(CheckOutcome::UpToDate {
                current: existing.tag.clone(),
            });
        }
        return Ok(CheckOutcome::Available {
            current: Some(existing.tag.clone()),
            latest: release,
        });
    }
    Ok(CheckOutcome::Available {
        current: None,
        latest: release,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn build_tar_gz(entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, typeflag, content) in entries {
            let mut header = [0u8; 512];
            let name_bytes = name.as_bytes();
            header[..name_bytes.len()].copy_from_slice(name_bytes);
            header[100..108].copy_from_slice(b"0000755\0");
            header[108..116].copy_from_slice(b"0000000\0");
            header[116..124].copy_from_slice(b"0000000\0");
            let size_oct = format!("{:011o}\0", content.len());
            header[124..136].copy_from_slice(size_oct.as_bytes());
            header[136..148].copy_from_slice(b"00000000000\0");
            header[148..156].fill(b' ');
            header[156] = *typeflag;
            header[257..263].copy_from_slice(b"ustar\0");
            header[263..265].copy_from_slice(b"00");
            let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
            let check = format!("{sum:06o}\0 ");
            header[148..156].copy_from_slice(check.as_bytes());
            tar.extend_from_slice(&header);
            tar.extend_from_slice(content);
            let rem = content.len() % 512;
            if rem != 0 {
                tar.resize(tar.len() + (512 - rem), 0);
            }
        }
        tar.resize(tar.len() + 1024, 0);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&tar).unwrap();
        encoder.finish().unwrap()
    }

    async fn serve_mock(
        responses: std::collections::HashMap<String, (u16, String, Vec<u8>)>,
    ) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let responses = std::sync::Arc::new(responses);
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let responses = responses.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = socket.read(&mut buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");
                    if let Some((status, content_type, body)) = responses.get(path) {
                        let head = format!(
                            "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = socket.write_all(head.as_bytes()).await;
                        let _ = socket.write_all(body).await;
                    } else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    }
                });
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn parses_sidecar_and_rejects_traversal_in_tar() {
        let hash = "a".repeat(64);
        assert_eq!(
            parse_sha256_sidecar(
                &format!("{hash}  oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz\n"),
                "oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz"
            )
            .unwrap(),
            hash
        );
        assert!(
            parse_sha256_sidecar(
                &format!("{hash}  other-file.tar.gz\n"),
                "oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz"
            )
            .is_err()
        );

        let dir = tempfile::tempdir().unwrap();
        let bad_archive = dir.path().join("bad.tar.gz");
        fs::write(
            &bad_archive,
            build_tar_gz(&[("../oxidepath", b'0', b"evil")]),
        )
        .unwrap();
        assert!(extract_tar_gz_binary(&bad_archive, "oxidepath", dir.path()).is_err());
    }

    #[tokio::test]
    async fn downloads_verifies_updates_and_preserves_old_binary_on_checksum_failure() {
        let archive_v1 = build_tar_gz(&[(
            "oxidepath-0.1.0-alpha.2-linux-x86_64/oxidepath",
            b'0',
            b"oxidepath-binary-v1",
        )]);
        let sha_v1 = crate::file_hash::hex(Sha256::digest(&archive_v1));
        let archive_v2 = build_tar_gz(&[(
            "oxidepath-0.1.0-alpha.3-linux-x86_64/oxidepath",
            b'0',
            b"oxidepath-binary-v2",
        )]);
        let sha_v2 = crate::file_hash::hex(Sha256::digest(&archive_v2));

        let mut map = std::collections::HashMap::new();
        map.insert(
            "/v1.tar.gz".into(),
            (200, "application/gzip".into(), archive_v1.clone()),
        );
        map.insert(
            "/v1.tar.gz.sha256".into(),
            (
                200,
                "text/plain".into(),
                format!("{sha_v1}  oxidepath-0.1.0-alpha.2-linux-x86_64.tar.gz\n").into_bytes(),
            ),
        );
        map.insert(
            "/v2.tar.gz".into(),
            (200, "application/gzip".into(), archive_v2.clone()),
        );
        map.insert(
            "/v2.tar.gz.sha256".into(),
            (
                200,
                "text/plain".into(),
                format!("{sha_v2}  oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz\n").into_bytes(),
            ),
        );
        map.insert(
            "/bad.sha256".into(),
            (
                200,
                "text/plain".into(),
                format!(
                    "{}  oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz\n",
                    "0".repeat(64)
                )
                .into_bytes(),
            ),
        );
        let base = serve_mock(map).await;

        let releases_v1 = serde_json::json!([{
            "tag_name": "v0.1.0-alpha.2",
            "draft": false,
            "prerelease": true,
            "published_at": "2026-12-03T00:00:00Z",
            "assets": [
                {"name": "oxidepath-0.1.0-alpha.2-linux-x86_64.tar.gz", "browser_download_url": format!("{base}/v1.tar.gz"), "size": archive_v1.len()},
                {"name": "oxidepath-0.1.0-alpha.2-linux-x86_64.tar.gz.sha256", "browser_download_url": format!("{base}/v1.tar.gz.sha256"), "size": 100}
            ]
        }]);
        let releases_v2 = serde_json::json!([{
            "tag_name": "v0.1.0-alpha.3",
            "draft": false,
            "prerelease": true,
            "published_at": "2026-12-19T16:34:44Z",
            "assets": [
                {"name": "oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz", "browser_download_url": format!("{base}/v2.tar.gz"), "size": archive_v2.len()},
                {"name": "oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz.sha256", "browser_download_url": format!("{base}/v2.tar.gz.sha256"), "size": 100}
            ]
        }]);
        let releases_bad = serde_json::json!([{
            "tag_name": "v0.1.0-alpha.3",
            "draft": false,
            "prerelease": true,
            "assets": [
                {"name": "oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz", "browser_download_url": format!("{base}/v2.tar.gz"), "size": archive_v2.len()},
                {"name": "oxidepath-0.1.0-alpha.3-linux-x86_64.tar.gz.sha256", "browser_download_url": format!("{base}/bad.sha256"), "size": 100}
            ]
        }]);

        let mut meta_map = std::collections::HashMap::new();
        meta_map.insert(
            "/releases-v1".into(),
            (
                200,
                "application/json".into(),
                serde_json::to_vec(&releases_v1).unwrap(),
            ),
        );
        meta_map.insert(
            "/releases-v2".into(),
            (
                200,
                "application/json".into(),
                serde_json::to_vec(&releases_v2).unwrap(),
            ),
        );
        meta_map.insert(
            "/releases-bad".into(),
            (
                200,
                "application/json".into(),
                serde_json::to_vec(&releases_bad).unwrap(),
            ),
        );
        let api_base = serve_mock(meta_map).await;

        let root = tempfile::tempdir().unwrap();
        let routes = [crate::network::Route {
            label: "直连",
            proxy: None,
        }];

        // 1. First install downloads v1.
        let outcome = install_latest_from(
            root.path(),
            &routes,
            &format!("{api_base}/releases-v1"),
            "linux",
            "x86_64",
            "oxidepath",
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome,
            UpdateOutcome::Installed {
                previous_tag: None,
                ..
            }
        ));
        assert_eq!(
            fs::read(core_dir(root.path()).join("oxidepath")).unwrap(),
            b"oxidepath-binary-v1"
        );

        // 2. Re-running on same release reports UpToDate.
        let same = install_latest_from(
            root.path(),
            &routes,
            &format!("{api_base}/releases-v1"),
            "linux",
            "x86_64",
            "oxidepath",
        )
        .await
        .unwrap();
        assert!(matches!(same, UpdateOutcome::UpToDate(_)));

        // 3. Bad checksum on upgrade fails and keeps v1 intact.
        assert!(
            install_latest_from(
                root.path(),
                &routes,
                &format!("{api_base}/releases-bad"),
                "linux",
                "x86_64",
                "oxidepath",
            )
            .await
            .is_err()
        );
        assert_eq!(
            fs::read(core_dir(root.path()).join("oxidepath")).unwrap(),
            b"oxidepath-binary-v1"
        );

        // 4. Valid upgrade replaces v1 with v2.
        let upgraded = install_latest_from(
            root.path(),
            &routes,
            &format!("{api_base}/releases-v2"),
            "linux",
            "x86_64",
            "oxidepath",
        )
        .await
        .unwrap();
        assert!(matches!(
            upgraded,
            UpdateOutcome::Installed {
                previous_tag: Some(ref prev),
                ..
            } if prev == "v0.1.0-alpha.2"
        ));
        assert_eq!(
            fs::read(core_dir(root.path()).join("oxidepath")).unwrap(),
            b"oxidepath-binary-v2"
        );

        // 5. Missing platform reports clear error.
        let unsupported = install_latest_from(
            root.path(),
            &routes,
            &format!("{api_base}/releases-v2"),
            "windows",
            "x86_64",
            "oxidepath.exe",
        )
        .await;
        assert!(unsupported.is_err());
    }
}
