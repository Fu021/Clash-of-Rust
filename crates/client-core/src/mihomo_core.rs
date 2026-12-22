//! Managed Mihomo core download, verification, architecture validation, and atomic storage.
//! Unprivileged modes run `<data_dir>/cores/mihomo/mihomo(.exe)` directly when present;
//! privileged TUN modes only execute binaries explicitly synchronized into each platform's
//! root/SYSTEM-protected core directory after administrator authorization.
use crate::config::{Language, atomic_write, persist_file};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Local, Utc};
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
const MANIFEST_FILE: &str = "manifest.json";
const CORE_MANIFEST_FILE: &str = "core.json";
const MAX_METADATA_BYTES: usize = 1024 * 1024;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    UpToDate(InstalledMihomo),
    BundledUpToDate {
        version: String,
    },
    Installed {
        installed: InstalledMihomo,
        previous_version: Option<String>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MihomoStatus {
    pub bundled_version: Option<String>,
    pub installed_version: Option<String>,
    pub installed_sha256: Option<String>,
    pub installed_at: Option<u64>,
}

impl MihomoStatus {
    pub fn current_version(&self) -> Option<&str> {
        self.installed_version
            .as_deref()
            .or(self.bundled_version.as_deref())
    }

    pub fn display_status(&self, language: Language) -> String {
        let bundled = self.bundled_version.as_deref().unwrap_or("-");
        if let Some(installed) = &self.installed_version {
            let updated = self
                .installed_at
                .and_then(|value| i64::try_from(value).ok())
                .and_then(|value| DateTime::<Utc>::from_timestamp(value, 0))
                .map(|date| {
                    date.with_timezone(&Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                });
            return match (language, updated) {
                (Language::English, Some(time)) => {
                    format!("Updated {installed} (bundled {bundled}) · {time}")
                }
                (Language::English, None) => {
                    format!("Updated {installed} (bundled {bundled})")
                }
                (_, Some(time)) => {
                    format!("已更新至 {installed}（内置 {bundled}）· {time}")
                }
                (_, None) => format!("已更新至 {installed}（内置 {bundled}）"),
            };
        }
        if language == Language::English {
            format!("Bundled {bundled}")
        } else {
            format!("内置 {bundled}")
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

pub fn binary_path(root: &Path) -> PathBuf {
    core_dir(root).join(binary_name())
}

pub fn manifest_path(root: &Path) -> PathBuf {
    core_dir(root).join(MANIFEST_FILE)
}

pub fn core_manifest_path(root: &Path) -> PathBuf {
    core_dir(root).join(CORE_MANIFEST_FILE)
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

pub fn system_label(os: &str) -> &'static str {
    match os {
        "darwin" => "macos",
        "windows" => "windows",
        _ => "linux",
    }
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

pub fn installed_binary(root: &Path) -> Option<PathBuf> {
    let path = binary_path(root);
    let info = symlink_metadata(&path).ok()?;
    if !info.is_file() || info.len() == 0 {
        return None;
    }
    Some(path)
}

pub fn installed(root: &Path) -> Option<InstalledMihomo> {
    installed_binary(root)?;
    let bytes = fs::read(manifest_path(root)).ok()?;
    let item: InstalledMihomo = serde_json::from_slice(&bytes).ok()?;
    if !valid_sha256_hex(&item.sha256) {
        return None;
    }
    Some(item)
}

pub fn remove_installed(root: &Path) -> Result<bool> {
    let mut removed = false;
    for path in [
        binary_path(root),
        manifest_path(root),
        core_manifest_path(root),
    ] {
        match fs::remove_file(&path) {
            Ok(()) => removed = true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("无法删除 {}", path.display()));
            }
        }
    }
    Ok(removed)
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

async fn fetch_release_via(
    routes: &[crate::network::Route],
    endpoint: &str,
) -> Result<GithubRelease> {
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
                if bytes.len() + chunk.len() > MAX_METADATA_BYTES {
                    bail!("Mihomo 发布元数据超过大小限制");
                }
                bytes.extend_from_slice(&chunk);
            }
            serde_json::from_slice::<GithubRelease>(&bytes).context("Mihomo 发布信息格式无效")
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

pub async fn check_latest_from(
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<MihomoRelease> {
    let release = fetch_release_via(routes, endpoint).await?;
    select_release(&release, os, arch)
}

pub async fn check_update_from(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<CheckOutcome> {
    let release = check_latest_from(routes, endpoint, os, arch).await?;
    let current = installed(root);
    if let Some(existing) = current.as_ref() {
        if let (Some(cur), Some(latest)) = (
            parse_version(&existing.version),
            parse_version(&release.version),
        ) && cur >= latest
        {
            return Ok(CheckOutcome::UpToDate {
                current: existing.tag.clone(),
            });
        }
        if existing.tag == release.tag {
            return Ok(CheckOutcome::UpToDate {
                current: existing.tag.clone(),
            });
        }
        return Ok(CheckOutcome::Available {
            current: existing.tag.clone(),
            latest: release,
        });
    }
    if let Some(bundled) = bundled {
        if let (Some(cur), Some(latest)) = (
            parse_version(&bundled.version),
            parse_version(&release.version),
        ) && cur >= latest
        {
            return Ok(CheckOutcome::UpToDate {
                current: bundled.version.clone(),
            });
        }
        return Ok(CheckOutcome::Available {
            current: bundled.version.clone(),
            latest: release,
        });
    }
    Ok(CheckOutcome::Available {
        current: "-".into(),
        latest: release,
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

pub struct StagedMihomo {
    extracted: tempfile::NamedTempFile,
    pub record: InstalledMihomo,
    pub previous_version: Option<String>,
    os: String,
    arch: String,
}

impl StagedMihomo {
    pub fn binary_path(&self) -> &Path {
        self.extracted.path()
    }

    pub fn commit(self, root: &Path) -> Result<UpdateOutcome> {
        let target = binary_path(root);
        persist_file(self.extracted, &target).context("无法安装新版 Mihomo 内核")?;
        let core_json = serde_json::json!({
            "system": system_label(&self.os),
            "arch": arch_label(&self.arch),
            "version": self.record.tag,
            "exe_sha256": self.record.sha256,
        });
        atomic_write(
            &core_manifest_path(root),
            &serde_json::to_vec_pretty(&core_json)?,
        )
        .context("无法保存 Mihomo 校验清单")?;
        atomic_write(
            &manifest_path(root),
            &serde_json::to_vec_pretty(&self.record)?,
        )
        .context("无法保存 Mihomo 版本记录")?;
        Ok(UpdateOutcome::Installed {
            installed: self.record,
            previous_version: self.previous_version,
        })
    }
}

pub enum StageOutcome {
    UpToDate(InstalledMihomo),
    BundledUpToDate { version: String },
    Staged(Box<StagedMihomo>),
}

pub async fn stage_latest_from(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<StageOutcome> {
    let release = check_latest_from(routes, endpoint, os, arch).await?;
    let current = installed(root);
    if let Some(existing) = current.as_ref()
        && existing.tag == release.tag
        && existing.asset == release.asset_name
        && installed_binary(root).is_some()
    {
        return Ok(StageOutcome::UpToDate(existing.clone()));
    }
    if current.is_none()
        && let Some(bundled) = bundled
        && let (Some(bundled_ver), Some(latest_ver)) = (
            parse_version(&bundled.version),
            parse_version(&release.version),
        )
        && bundled_ver >= latest_ver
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
    let dir_clone = dir.clone();
    let is_zip = release.asset_name.ends_with(".zip");
    let os_owned = os.to_owned();
    let arch_owned = arch.to_owned();
    let extracted = tokio::task::spawn_blocking(move || -> Result<tempfile::NamedTempFile> {
        let extracted = if is_zip {
            extract_zip_exe_binary(&archive_path, &dir_clone)?
        } else {
            extract_gzip_binary(&archive_path, &dir_clone)?
        };
        validate_binary_header(extracted.path(), &os_owned, &arch_owned)?;
        Ok(extracted)
    })
    .await??;

    let (exe_sha256, _) = crate::file_hash::hash_file(extracted.path())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let record = InstalledMihomo {
        tag: release.tag.clone(),
        version: release.version.clone(),
        asset: release.asset_name.clone(),
        sha256: exe_sha256,
        published_at: release.published_at.clone(),
        installed_at: now,
    };
    let previous_version = current
        .map(|item| item.tag)
        .or_else(|| bundled.map(|item| item.version.clone()));
    Ok(StageOutcome::Staged(Box::new(StagedMihomo {
        extracted,
        record,
        previous_version,
        os: os.to_owned(),
        arch: arch.to_owned(),
    })))
}

pub async fn stage_latest(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
) -> Result<StageOutcome> {
    let (os, arch) = platform_target().context("当前平台不支持自动更新 Mihomo 内核")?;
    stage_latest_from(root, bundled, routes, RELEASES_URL, os, arch).await
}

pub async fn install_latest_from(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
    endpoint: &str,
    os: &str,
    arch: &str,
) -> Result<UpdateOutcome> {
    match stage_latest_from(root, bundled, routes, endpoint, os, arch).await? {
        StageOutcome::UpToDate(installed) => Ok(UpdateOutcome::UpToDate(installed)),
        StageOutcome::BundledUpToDate { version } => Ok(UpdateOutcome::BundledUpToDate { version }),
        StageOutcome::Staged(staged) => staged.commit(root),
    }
}

pub async fn install_latest(
    root: &Path,
    bundled: Option<&BundledMihomo>,
    routes: &[crate::network::Route],
) -> Result<UpdateOutcome> {
    let (os, arch) = platform_target().context("当前平台不支持自动更新 Mihomo 内核")?;
    install_latest_from(root, bundled, routes, RELEASES_URL, os, arch).await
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
    fn parses_checksum_file_and_formats_status() {
        let hash = "a".repeat(64);
        assert_eq!(
            parse_checksum_file(
                &format!("{hash}  mihomo-linux-arm64-v1.19.36.gz\n"),
                "mihomo-linux-arm64-v1.19.36.gz"
            )
            .unwrap(),
            hash
        );
        let status = MihomoStatus {
            bundled_version: Some("v1.19.35".into()),
            installed_version: Some("v1.19.36".into()),
            installed_sha256: Some(hash),
            installed_at: Some(1_700_000_000),
        };
        assert_eq!(status.current_version(), Some("v1.19.36"));
        assert!(
            status
                .display_status(Language::SimplifiedChinese)
                .contains("已更新至 v1.19.36（内置 v1.19.35）")
        );
        assert!(
            status
                .display_status(Language::English)
                .contains("Updated v1.19.36 (bundled v1.19.35)")
        );
    }

    #[tokio::test]
    async fn downloads_verifies_installs_and_resets_mihomo_core() {
        let payload = fake_elf("arm64");
        let gz = build_gz(&payload);
        let gz_sha = crate::file_hash::hex(Sha256::digest(&gz));
        let exe_sha = crate::file_hash::hex(Sha256::digest(&payload));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let gz_clone = gz.clone();
        let gz_sha_clone = gz_sha.clone();
        let server = tokio::spawn(async move {
            for _ in 0..4 {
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
        let bundled = BundledMihomo {
            version: "v1.19.35".into(),
            exe_sha256: "0".repeat(64),
        };
        let endpoint = format!("http://{addr}/latest");
        let outcome = install_latest_from(
            root.path(),
            Some(&bundled),
            &routes,
            &endpoint,
            "linux",
            "arm64",
        )
        .await
        .unwrap();
        let UpdateOutcome::Installed {
            installed: record,
            previous_version,
        } = outcome
        else {
            panic!("expected Installed outcome");
        };
        assert_eq!(record.tag, "v1.19.36");
        assert_eq!(record.sha256, exe_sha);
        assert_eq!(previous_version.as_deref(), Some("v1.19.35"));
        assert_eq!(fs::read(binary_path(root.path())).unwrap(), payload);

        // Second check returns UpToDate without re-downloading.
        let second = install_latest_from(
            root.path(),
            Some(&bundled),
            &routes,
            &endpoint,
            "linux",
            "arm64",
        )
        .await
        .unwrap();
        assert!(matches!(second, UpdateOutcome::UpToDate(_)));

        // Reset removes installed files cleanly.
        assert!(remove_installed(root.path()).unwrap());
        assert!(installed(root.path()).is_none());
        server.abort();
    }
}
