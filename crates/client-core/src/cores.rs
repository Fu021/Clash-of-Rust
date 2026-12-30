//! Managed proxy cores: downloaded versions, verification and the saved choice.
//! Every downloaded version lives in `<data_dir>/cores/<name>/<tag>/`, next to the saved
//! selection. Unprivileged modes run the selected version directly; privileged TUN modes
//! only execute binaries explicitly synchronized into each platform's root/SYSTEM-protected
//! core directory after administrator authorization.
use crate::config::{CoreEngine, Language, atomic_write, persist_file};
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, symlink_metadata},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

mod archive;
mod download;

pub use archive::validate_binary_header;

const MANIFEST_FILE: &str = "manifest.json";
const CORE_MANIFEST_FILE: &str = "core.json";
const SELECTION_FILE: &str = "selection.json";
const MAX_METADATA_BYTES: usize = 1024 * 1024;
// One release lists every platform's assets, so ten of them are close to 3 MiB.
const MAX_RELEASE_LIST_BYTES: usize = 8 * 1024 * 1024;
const MAX_CHECKSUM_BYTES: usize = 128 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 160 * 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 192 * 1024 * 1024;

/// One proxy core project whose releases can be downloaded and chosen.
pub struct Family {
    /// The project's name in messages.
    pub label: &'static str,
    /// The oldest release this client works with.
    pub minimum: &'static str,
    /// Names the folder and the executable.
    name: &'static str,
    repository: &'static str,
    prereleases: bool,
    asset_name: fn(&Version, &str, &str) -> Result<String>,
}

/// Older releases reject the client's default `mips` TUN stack.
pub static MIHOMO: Family = Family {
    label: "Mihomo",
    minimum: "v1.19.31",
    name: "mihomo",
    repository: "MetaCubeX/mihomo",
    prereleases: false,
    asset_name: mihomo_asset,
};

/// An optional core that is never bundled into installers. Older releases have
/// no packages for macOS and Windows.
pub static OXIDEPATH: Family = Family {
    label: "Oxidepath",
    minimum: "v0.1.0-alpha.14",
    name: "oxidepath",
    repository: "Fu021/Oxidepath",
    prereleases: true,
    asset_name: oxidepath_asset,
};

impl CoreEngine {
    pub fn family(self) -> &'static Family {
        match self {
            Self::Mihomo => &MIHOMO,
            Self::Oxidepath => &OXIDEPATH,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundledCore {
    pub version: String,
    pub exe_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledCore {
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
            other => parse_version(other)
                .filter(|version| version.build.is_empty())
                .map(|version| Self::Version(format!("v{version}")))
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
pub struct CoreRelease {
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
        latest: CoreRelease,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum UpdateOutcome {
    UpToDate {
        version: String,
    },
    Installed {
        installed: InstalledCore,
        previous_version: Option<String>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreStatus {
    pub bundled_version: Option<String>,
    pub selection: Selection,
    /// The downloaded version the selection resolves to; `None` means the bundled core.
    pub active_download: Option<String>,
    /// Downloaded versions, newest first.
    pub versions: Vec<InstalledCore>,
}

impl CoreStatus {
    pub fn current_version(&self) -> Option<&str> {
        self.active_download
            .as_deref()
            .or(self.bundled_version.as_deref())
    }

    pub fn display_status(&self, language: Language) -> String {
        let english = language == Language::English;
        let Some(version) = self.current_version() else {
            return language.text("未下载", "Not downloaded").to_owned();
        };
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

pub fn platform_target() -> Option<(&'static str, &'static str)> {
    let os = if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "linux") {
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
    } else if cfg!(all(target_os = "android", target_arch = "arm")) {
        "armv7"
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

fn mihomo_asset(version: &Version, os: &str, arch: &str) -> Result<String> {
    let ext = if os == "windows" { "zip" } else { "gz" };
    let arch = match arch {
        "amd64" => "amd64-compatible",
        "arm64" => "arm64",
        other => anyhow::bail!("不支持的 Mihomo 架构：{other}"),
    };
    Ok(format!("mihomo-{os}-{arch}-v{version}.{ext}"))
}

fn oxidepath_asset(version: &Version, os: &str, arch: &str) -> Result<String> {
    let arch = match arch {
        "amd64" => "x86_64",
        "arm64" => "aarch64",
        "armv7" => "armv7",
        other => anyhow::bail!("不支持的 Oxidepath 架构：{other}"),
    };
    let (os, suffix) = match os {
        "darwin" => ("macos", ".tar.gz"),
        "windows" => ("windows", ".zip"),
        "linux" if !modern_glibc() => ("linux", "-musl.tar.gz"),
        os => (os, ".tar.gz"),
    };
    Ok(format!("oxidepath-{version}-{os}-{arch}{suffix}"))
}

/// The optimized Linux packages need glibc 2.34; the static ones run anywhere.
fn modern_glibc() -> bool {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: glibc returns a static NUL-terminated version string.
        let version = unsafe { std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()) };
        version
            .to_str()
            .ok()
            .and_then(|value| value.split_once('.'))
            .and_then(|(major, minor)| Some((major.parse().ok()?, minor.parse().ok()?)))
            .is_some_and(|version: (u32, u32)| version >= (2, 34))
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    false
}

pub fn read_bundled_info(resources: &Path) -> Option<BundledCore> {
    let bytes = fs::read(resources.join(CORE_MANIFEST_FILE)).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let version = value.get("version")?.as_str()?.trim();
    let exe_sha256 = value.get("exe_sha256")?.as_str()?.trim();
    if version.is_empty() || !valid_sha256_hex(exe_sha256) {
        return None;
    }
    Some(BundledCore {
        version: version.to_owned(),
        exe_sha256: exe_sha256.to_ascii_lowercase(),
    })
}

pub fn valid_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn parse_version(tag: &str) -> Option<Version> {
    let trimmed = tag.trim().strip_prefix('v').unwrap_or(tag.trim());
    Version::parse(trimmed).ok()
}

fn parse_digest(digest: Option<&str>) -> Option<String> {
    let raw = digest?.trim();
    let hex = raw.strip_prefix("sha256:").unwrap_or(raw).trim();
    valid_sha256_hex(hex).then(|| hex.to_ascii_lowercase())
}

fn at_least(current: &str, other: &str) -> bool {
    match (parse_version(current), parse_version(other)) {
        (Some(current), Some(other)) => current >= other,
        _ => current == other,
    }
}

/// Local versions and the saved choice.
impl Family {
    fn binary_name(&self) -> String {
        format!("{}{}", self.name, std::env::consts::EXE_SUFFIX)
    }

    pub fn dir(&self, root: &Path) -> PathBuf {
        root.join("cores").join(self.name)
    }

    fn version_dir(&self, root: &Path, tag: &str) -> PathBuf {
        self.dir(root).join(tag)
    }

    pub fn binary_path(&self, root: &Path, tag: &str) -> PathBuf {
        self.version_dir(root, tag).join(self.binary_name())
    }

    /// `v1.19.36` for either spelling of a release this project publishes;
    /// `None` for anything else. The result is safe to use as a directory name.
    pub fn canonical_tag(&self, value: &str) -> Option<String> {
        let version = parse_version(value)?;
        ((self.prereleases || version.pre.is_empty()) && version.build.is_empty())
            .then(|| format!("v{version}"))
    }

    pub fn supported(&self, tag: &str) -> bool {
        parse_version(tag) >= parse_version(self.minimum)
    }

    pub fn require_supported(&self, tag: &str) -> Result<()> {
        ensure!(
            self.supported(tag),
            "{} {tag} 与当前软件不兼容，请选择 {} 或更新的版本",
            self.label,
            self.minimum
        );
        Ok(())
    }

    fn read_installed(&self, root: &Path, tag: &str) -> Option<InstalledCore> {
        let info = symlink_metadata(self.binary_path(root, tag)).ok()?;
        if !info.is_file() || info.len() == 0 {
            return None;
        }
        let bytes = fs::read(self.version_dir(root, tag).join(MANIFEST_FILE)).ok()?;
        let mut item: InstalledCore = serde_json::from_slice(&bytes).ok()?;
        if item.tag != tag || !valid_sha256_hex(&item.sha256) {
            return None;
        }
        item.size = info.len();
        Some(item)
    }

    /// Downloaded versions, newest first. Incomplete directories are ignored.
    pub fn installed_versions(&self, root: &Path) -> Vec<InstalledCore> {
        let Ok(entries) = fs::read_dir(self.dir(root)) else {
            return Vec::new();
        };
        let mut versions: Vec<_> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let tag = self.canonical_tag(&name).filter(|tag| *tag == name)?;
                Some((parse_version(&tag)?, self.read_installed(root, &tag)?))
            })
            .collect();
        versions.sort_by(|a, b| b.0.cmp(&a.0));
        versions.into_iter().map(|(_, item)| item).collect()
    }

    pub fn selection(&self, root: &Path) -> Selection {
        #[derive(Deserialize)]
        struct Saved {
            version: Selection,
        }
        fs::read(self.dir(root).join(SELECTION_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .map(|saved| saved.version)
            .unwrap_or_default()
    }

    pub fn save_selection(&self, root: &Path, selection: &Selection) -> Result<()> {
        let dir = self.dir(root);
        fs::create_dir_all(&dir).with_context(|| format!("无法创建 {} 内核目录", self.label))?;
        atomic_write(
            &dir.join(SELECTION_FILE),
            &serde_json::to_vec_pretty(&serde_json::json!({"version": selection}))?,
        )
        .context("无法保存内核版本选择")
    }

    /// The downloaded version to run, or `None` for the bundled core. A pinned
    /// version that is no longer present falls back to the automatic choice.
    fn resolve<'a>(
        &self,
        selection: &Selection,
        bundled: Option<&BundledCore>,
        versions: &'a [InstalledCore],
    ) -> Option<&'a InstalledCore> {
        match selection {
            Selection::Bundled if bundled.is_some() => return None,
            Selection::Version(tag) => {
                if let Some(item) = versions.iter().find(|item| item.tag == *tag) {
                    return Some(item);
                }
            }
            Selection::Auto | Selection::Bundled => {}
        }
        let newest = versions.iter().find(|item| self.supported(&item.tag))?;
        let bundled = bundled.and_then(|item| parse_version(&item.version));
        bundled
            .is_none_or(|bundled| parse_version(&newest.tag).is_some_and(|newest| newest > bundled))
            .then_some(newest)
    }

    /// Resolve `selection` against what is on disk; `None` means the bundled core.
    pub fn resolve_selection(
        &self,
        root: &Path,
        selection: &Selection,
        bundled: Option<&BundledCore>,
    ) -> Option<InstalledCore> {
        self.resolve(selection, bundled, &self.installed_versions(root))
            .cloned()
    }

    pub fn status(&self, root: &Path, bundled: Option<&BundledCore>) -> CoreStatus {
        let versions = self.installed_versions(root);
        let selection = self.selection(root);
        let active_download = self
            .resolve(&selection, bundled, &versions)
            .map(|item| item.tag.clone());
        CoreStatus {
            bundled_version: bundled.map(|item| item.version.clone()),
            selection,
            active_download,
            versions,
        }
    }

    pub fn remove_version(&self, root: &Path, tag: &str) -> Result<()> {
        let tag = self.canonical_tag(tag).context("内核版本号无效")?;
        let dir = self.version_dir(root, &tag);
        ensure!(dir.is_dir(), "未下载 {} {tag}", self.label);
        // The manifest marks a complete version, so an interrupted removal can
        // never leave a listed version without its binary.
        let failed = || format!("无法删除 {} {tag}", self.label);
        match fs::remove_file(dir.join(MANIFEST_FILE)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).with_context(failed);
            }
            _ => {}
        }
        fs::remove_dir_all(&dir).with_context(failed)
    }

    /// Earlier versions kept a single core directly in the core directory.
    /// Every step can be repeated after an interruption.
    pub fn migrate_single_core(&self, root: &Path) -> Result<()> {
        let dir = self.dir(root);
        let manifest = dir.join(MANIFEST_FILE);
        let Ok(bytes) = fs::read(&manifest) else {
            return Ok(());
        };
        let binary = dir.join(self.binary_name());
        let mut record = serde_json::from_slice::<InstalledCore>(&bytes)
            .ok()
            .filter(|item| self.canonical_tag(&item.tag).as_ref() == Some(&item.tag))
            .context("原有的更新内核记录无效")?;
        let target = self.version_dir(root, &record.tag);
        fs::create_dir_all(&target)?;
        if binary.is_file() {
            fs::rename(&binary, target.join(self.binary_name()))?;
        }
        match fs::remove_file(dir.join(CORE_MANIFEST_FILE)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        // Old Oxidepath records name the archive's digest instead of the binary's.
        record.sha256 = crate::file_hash::hash_file(&target.join(self.binary_name()))?.0;
        atomic_write(
            &target.join(MANIFEST_FILE),
            &serde_json::to_vec_pretty(&record)?,
        )?;
        fs::remove_file(&manifest)?;
        Ok(())
    }

    /// The version an update would replace: the newest one already available,
    /// whether or not the user has pinned an older one.
    fn newest_available(&self, root: &Path, bundled: Option<&BundledCore>) -> Option<String> {
        self.resolve_selection(root, &Selection::Auto, bundled)
            .map(|item| item.tag)
            .or_else(|| bundled.map(|item| item.version.clone()))
    }
}

/// Published releases.
impl Family {
    fn target(&self) -> Result<(&'static str, &'static str)> {
        platform_target().with_context(|| format!("当前平台不支持自动更新 {} 内核", self.label))
    }

    fn select_release(&self, release: &GithubRelease, os: &str, arch: &str) -> Result<CoreRelease> {
        ensure!(
            !release.draft && (self.prereleases || !release.prerelease),
            "{} 最新版本不是正式发布版本",
            self.label
        );
        let version = parse_version(&release.tag_name)
            .with_context(|| format!("{} 发布版本号无效", self.label))?;
        let expected = (self.asset_name)(&version, os, arch)?;
        let asset = release
            .assets
            .iter()
            .find(|item| item.name == expected)
            .with_context(|| {
                format!(
                    "当前平台（{os}-{arch}）暂未提供 {} 发布包 {expected}",
                    self.label
                )
            })?;
        let asset_sha256 = parse_digest(asset.digest.as_deref());
        let sidecar = format!("{expected}.sha256");
        let checksums_url = release
            .assets
            .iter()
            .find(|item| {
                item.name == sidecar
                    || matches!(
                        item.name.to_ascii_lowercase().as_str(),
                        "sha256sum.txt" | "checksums.txt" | "sha256sums.txt"
                    )
            })
            .map(|item| item.browser_download_url.clone());
        ensure!(
            asset_sha256.is_some() || checksums_url.is_some(),
            "{} 发布缺少 SHA256 校验信息，已取消更新",
            self.label
        );
        Ok(CoreRelease {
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

    fn usable_releases(
        &self,
        releases: &[GithubRelease],
        os: &str,
        arch: &str,
    ) -> Vec<CoreRelease> {
        let mut usable: Vec<_> = releases
            .iter()
            .filter(|release| {
                self.canonical_tag(&release.tag_name).as_ref() == Some(&release.tag_name)
            })
            .filter(|release| self.supported(&release.tag_name))
            .filter_map(|release| self.select_release(release, os, arch).ok())
            .collect();
        usable.sort_by_key(|release| std::cmp::Reverse(parse_version(&release.tag)));
        usable
    }

    fn api(&self, path: &str) -> String {
        format!("https://api.github.com/repos/{}/{path}", self.repository)
    }

    async fn fetch_release(
        &self,
        routes: &[crate::network::Route],
        endpoint: &str,
        os: &str,
        arch: &str,
    ) -> Result<CoreRelease> {
        let release =
            download::fetch_metadata_via(self.label, routes, endpoint, MAX_METADATA_BYTES).await?;
        self.select_release(&release, os, arch)
    }

    async fn list_releases_from(
        &self,
        routes: &[crate::network::Route],
        endpoint: &str,
        os: &str,
        arch: &str,
    ) -> Result<Vec<CoreRelease>> {
        let releases: Vec<GithubRelease> =
            download::fetch_metadata_via(self.label, routes, endpoint, MAX_RELEASE_LIST_BYTES)
                .await?;
        let releases = self.usable_releases(&releases, os, arch);
        ensure!(
            !releases.is_empty(),
            "暂未找到适用于当前平台的 {} 版本",
            self.label
        );
        Ok(releases)
    }

    /// Recent releases that run on this platform, newest first.
    pub async fn list_releases(
        &self,
        routes: &[crate::network::Route],
    ) -> Result<Vec<CoreRelease>> {
        let (os, arch) = self.target()?;
        self.list_releases_from(routes, &self.api("releases?per_page=10"), os, arch)
            .await
    }

    /// GitHub's "latest" skips prereleases, so projects without formal
    /// releases are read from the list.
    async fn latest_release(&self, routes: &[crate::network::Route]) -> Result<CoreRelease> {
        if self.prereleases {
            return Ok(self.list_releases(routes).await?.swap_remove(0));
        }
        let (os, arch) = self.target()?;
        self.fetch_release(routes, &self.api("releases/latest"), os, arch)
            .await
    }

    fn compare(
        &self,
        root: &Path,
        bundled: Option<&BundledCore>,
        latest: CoreRelease,
    ) -> CheckOutcome {
        match self.newest_available(root, bundled) {
            Some(current) if at_least(&current, &latest.tag) => CheckOutcome::UpToDate { current },
            current => CheckOutcome::Available {
                current: current.unwrap_or_else(|| "-".into()),
                latest,
            },
        }
    }

    pub async fn check_update(
        &self,
        root: &Path,
        bundled: Option<&BundledCore>,
        routes: &[crate::network::Route],
    ) -> Result<CheckOutcome> {
        let latest = self.latest_release(routes).await?;
        Ok(self.compare(root, bundled, latest))
    }

    /// Download and verify one release unless it is already available locally.
    async fn stage_release(
        &'static self,
        root: &Path,
        bundled: Option<&BundledCore>,
        routes: &[crate::network::Route],
        release: CoreRelease,
        os: &str,
        arch: &str,
    ) -> Result<StageOutcome> {
        let tag = self
            .canonical_tag(&release.tag)
            .with_context(|| format!("{} 发布版本号无效", self.label))?;
        ensure!(tag == release.tag, "{} 发布版本与请求不一致", self.label);
        self.require_supported(&tag)?;
        if let Some(existing) = self.read_installed(root, &tag) {
            return Ok(StageOutcome::UpToDate(existing));
        }
        if let Some(bundled) = bundled
            && self.canonical_tag(&bundled.version).as_ref() == Some(&tag)
        {
            return Ok(StageOutcome::BundledUpToDate {
                version: bundled.version.clone(),
            });
        }
        let dir = self.dir(root);
        fs::create_dir_all(&dir).with_context(|| format!("无法创建 {} 内核目录", self.label))?;
        let expected_sha256 = match &release.asset_sha256 {
            Some(hex) => hex.clone(),
            None => {
                let url = release
                    .checksums_url
                    .as_deref()
                    .with_context(|| format!("{} 发布缺少校验文件", self.label))?;
                let text = download::fetch_text_via(self.label, routes, url).await?;
                download::parse_checksum_file(&text, &release.asset_name)?
            }
        };
        let archive = download::download_verified_archive(
            self.label,
            routes,
            &release,
            &expected_sha256,
            &dir,
        )
        .await?;
        let archive_path = archive.path().to_path_buf();
        let archive_name = release.asset_name.clone();
        let name = self.name;
        let os_owned = os.to_owned();
        let arch_owned = arch.to_owned();
        let (extracted, sha256, size) = tokio::task::spawn_blocking(move || -> Result<_> {
            let extracted = archive::extract(&archive_path, &archive_name, name, &dir)?;
            validate_binary_header(extracted.path(), &os_owned, &arch_owned)?;
            let (sha256, size) = crate::file_hash::hash_file(extracted.path())?;
            Ok((extracted, sha256, size))
        })
        .await??;
        let record = InstalledCore {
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
        Ok(StageOutcome::Staged(Box::new(StagedCore {
            family: self,
            extracted,
            record,
        })))
    }

    pub async fn stage_latest(
        &'static self,
        root: &Path,
        bundled: Option<&BundledCore>,
        routes: &[crate::network::Route],
    ) -> Result<StageOutcome> {
        let (os, arch) = self.target()?;
        let release = self.latest_release(routes).await?;
        self.stage_newer(root, bundled, routes, release, os, arch)
            .await
    }

    async fn stage_newer(
        &'static self,
        root: &Path,
        bundled: Option<&BundledCore>,
        routes: &[crate::network::Route],
        release: CoreRelease,
        os: &str,
        arch: &str,
    ) -> Result<StageOutcome> {
        if let Some(bundled) = bundled
            && at_least(&bundled.version, &release.tag)
        {
            return Ok(StageOutcome::BundledUpToDate {
                version: bundled.version.clone(),
            });
        }
        self.stage_release(root, bundled, routes, release, os, arch)
            .await
    }

    /// Download one release by version number.
    pub async fn stage_version(
        &'static self,
        root: &Path,
        bundled: Option<&BundledCore>,
        routes: &[crate::network::Route],
        tag: &str,
    ) -> Result<StageOutcome> {
        let (os, arch) = self.target()?;
        let tag = self.canonical_tag(tag).context("内核版本号无效")?;
        self.require_supported(&tag)?;
        if let Some(existing) = self.read_installed(root, &tag) {
            return Ok(StageOutcome::UpToDate(existing));
        }
        let endpoint = self.api(&format!("releases/tags/{tag}"));
        let release = self.fetch_release(routes, &endpoint, os, arch).await?;
        ensure!(release.tag == tag, "{} 发布版本与请求不一致", self.label);
        self.stage_release(root, bundled, routes, release, os, arch)
            .await
    }
}

pub struct StagedCore {
    pub family: &'static Family,
    pub extracted: tempfile::NamedTempFile,
    pub record: InstalledCore,
}

impl StagedCore {
    /// Add the verified version next to the existing ones. The manifest is
    /// written last, so an interrupted installation is never listed.
    pub fn commit(self, root: &Path) -> Result<InstalledCore> {
        let label = self.family.label;
        let dir = self.family.version_dir(root, &self.record.tag);
        fs::create_dir_all(&dir).with_context(|| format!("无法创建 {label} 内核目录"))?;
        persist_file(self.extracted, &dir.join(self.family.binary_name()))
            .with_context(|| format!("无法安装新版 {label} 内核"))?;
        atomic_write(
            &dir.join(MANIFEST_FILE),
            &serde_json::to_vec_pretty(&self.record)?,
        )
        .with_context(|| format!("无法保存 {label} 版本记录"))?;
        Ok(self.record)
    }
}

pub enum StageOutcome {
    UpToDate(InstalledCore),
    BundledUpToDate { version: String },
    Staged(Box<StagedCore>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, Crc, write::DeflateEncoder, write::GzEncoder};
    use sha2::{Digest, Sha256};
    use std::io::Write;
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
        let extracted = archive::extract(&zip_path, "mihomo.zip", "mihomo", dir.path()).unwrap();
        validate_binary_header(extracted.path(), "windows", "amd64").unwrap();
    }

    #[test]
    fn parses_checksum_file() {
        let hash = "a".repeat(64);
        assert_eq!(
            download::parse_checksum_file(
                &format!("{hash}  mihomo-linux-arm64-v1.19.36.gz\n"),
                "mihomo-linux-arm64-v1.19.36.gz"
            )
            .unwrap(),
            hash
        );
    }

    fn bundled(version: &str) -> BundledCore {
        BundledCore {
            version: version.into(),
            exe_sha256: "0".repeat(64),
        }
    }

    fn record(tag: &str) -> InstalledCore {
        InstalledCore {
            tag: tag.into(),
            version: tag.trim_start_matches('v').into(),
            asset: format!("mihomo-{tag}"),
            sha256: "a".repeat(64),
            published_at: None,
            installed_at: 1_700_000_000,
            size: 0,
        }
    }

    fn active(root: &Path, bundled: Option<&BundledCore>) -> Option<InstalledCore> {
        MIHOMO.resolve_selection(root, &MIHOMO.selection(root), bundled)
    }

    fn add_version(root: &Path, tag: &str) {
        let mut extracted = tempfile::NamedTempFile::new().unwrap();
        extracted.write_all(b"core").unwrap();
        StagedCore {
            family: &MIHOMO,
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
        assert_eq!(MIHOMO.selection(root), Selection::Auto);
        assert!(active(root, Some(&shipped)).is_none());

        for tag in ["v1.19.9", "v1.19.33", "v1.19.35"] {
            add_version(root, tag);
        }
        // Neither an older download nor the same version replaces the bundled core.
        assert!(active(root, Some(&shipped)).is_none());
        assert_eq!(
            MIHOMO
                .installed_versions(root)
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
            MIHOMO.remove_version(root, tag).unwrap();
        }
        assert!(active(root, None).is_none());
        assert!(MIHOMO.remove_version(root, "v1.19.36").is_err());
    }

    #[test]
    fn pinned_versions_persist_and_a_missing_one_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let shipped = bundled("v1.19.35");
        add_version(root, "v1.19.33");
        add_version(root, "v1.19.36");
        MIHOMO
            .save_selection(root, &Selection::parse("1.19.33").unwrap())
            .unwrap();
        let status = MIHOMO.status(root, Some(&shipped));
        assert_eq!(status.current_version(), Some("v1.19.33"));
        assert_eq!(
            status.display_status(Language::SimplifiedChinese),
            "v1.19.33 · 指定版本"
        );
        MIHOMO.save_selection(root, &Selection::Bundled).unwrap();
        let status = MIHOMO.status(root, Some(&shipped));
        assert_eq!(status.current_version(), Some("v1.19.35"));
        assert_eq!(
            status.display_status(Language::English),
            "v1.19.35 · bundled"
        );
        MIHOMO
            .save_selection(root, &Selection::parse("v1.19.34").unwrap())
            .unwrap();
        assert_eq!(active(root, Some(&shipped)).unwrap().tag, "v1.19.36");
        fs::write(MIHOMO.dir(root).join(SELECTION_FILE), b"{broken").unwrap();
        assert_eq!(MIHOMO.selection(root), Selection::Auto);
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
            assert!(MIHOMO.canonical_tag(value).is_none(), "{value}");
            if !value.ends_with("-alpha") {
                assert!(Selection::parse(value).is_err(), "{value}");
                assert!(OXIDEPATH.canonical_tag(value).is_none(), "{value}");
            }
        }
        assert_eq!(
            MIHOMO.canonical_tag(" 1.19.36 ").as_deref(),
            Some("v1.19.36")
        );
        assert_eq!(
            OXIDEPATH.canonical_tag("0.1.0-alpha.14").as_deref(),
            Some("v0.1.0-alpha.14")
        );
        assert!(!OXIDEPATH.supported("v0.1.0-alpha.9") && OXIDEPATH.supported("v0.1.0"));
        assert!(
            MIHOMO.supported("v1.19.31")
                && MIHOMO.supported("v1.20.0")
                && !MIHOMO.supported("v1.19.30")
        );
    }

    #[test]
    fn a_single_updated_core_moves_into_its_version_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        MIHOMO.migrate_single_core(root).unwrap();
        let cores = MIHOMO.dir(root);
        fs::create_dir_all(&cores).unwrap();
        fs::write(cores.join(MIHOMO.binary_name()), b"old core").unwrap();
        fs::write(cores.join(CORE_MANIFEST_FILE), b"{}").unwrap();
        // Records written before the size field must stay readable.
        let mut saved = serde_json::to_value(record("v1.19.36")).unwrap();
        saved.as_object_mut().unwrap().remove("size");
        fs::write(cores.join(MANIFEST_FILE), saved.to_string()).unwrap();
        MIHOMO.migrate_single_core(root).unwrap();
        assert_eq!(active(root, Some(&bundled("v1.19.35"))).unwrap().size, 8);
        assert_eq!(fs::read_dir(&cores).unwrap().count(), 1);

        // An interruption after moving the binary resumes with the manifest.
        fs::rename(
            MIHOMO.version_dir(root, "v1.19.36").join(MANIFEST_FILE),
            cores.join(MANIFEST_FILE),
        )
        .unwrap();
        assert!(MIHOMO.installed_versions(root).is_empty());
        MIHOMO.migrate_single_core(root).unwrap();
        assert_eq!(MIHOMO.installed_versions(root).len(), 1);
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
            MIHOMO
                .usable_releases(&releases, "linux", arch)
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
        let fetch = || MIHOMO.fetch_release(&routes, &endpoint, "linux", "arm64");
        let check = async || MIHOMO.compare(root.path(), Some(&shipped), fetch().await.unwrap());
        let stage = async || {
            let release = fetch().await.unwrap();
            MIHOMO
                .stage_newer(
                    root.path(),
                    Some(&shipped),
                    &routes,
                    release,
                    "linux",
                    "arm64",
                )
                .await
                .unwrap()
        };
        assert!(matches!(
            check().await,
            CheckOutcome::Available { current, latest }
                if current == "v1.19.35" && latest.tag == "v1.19.36"
        ));
        let StageOutcome::Staged(staged) = stage().await else {
            panic!("expected a staged core");
        };
        // Downloading alone changes nothing that is listed or run.
        assert!(MIHOMO.installed_versions(root.path()).is_empty());
        let installed = staged.commit(root.path()).unwrap();
        assert_eq!(installed.tag, "v1.19.36");
        assert_eq!(installed.sha256, exe_sha);
        assert_eq!(
            fs::read(MIHOMO.binary_path(root.path(), "v1.19.36")).unwrap(),
            payload
        );
        assert_eq!(active(root.path(), Some(&shipped)).unwrap().tag, "v1.19.36");

        // Pinning the bundled core does not offer the same download again.
        MIHOMO
            .save_selection(root.path(), &Selection::Bundled)
            .unwrap();
        assert!(matches!(
            check().await,
            CheckOutcome::UpToDate { current } if current == "v1.19.36"
        ));
        assert!(matches!(
            stage().await,
            StageOutcome::UpToDate(item) if item.tag == "v1.19.36"
        ));
        MIHOMO.remove_version(root.path(), "v1.19.36").unwrap();
        assert!(MIHOMO.installed_versions(root.path()).is_empty());
        server.abort();
    }

    fn build_tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, content) in entries {
            let mut header = [0u8; 512];
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[124..136].copy_from_slice(format!("{:011o}\0", content.len()).as_bytes());
            header[156] = b'0';
            header[257..263].copy_from_slice(b"ustar\0");
            tar.extend_from_slice(&header);
            tar.extend_from_slice(content);
            tar.resize(tar.len().next_multiple_of(512), 0);
        }
        tar.resize(tar.len() + 1024, 0);
        build_gz(&tar)
    }

    #[test]
    fn archives_yield_only_the_named_executable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("package");
        let extract = |name: &str, bytes: &[u8]| {
            fs::write(&path, bytes).unwrap();
            archive::extract(&path, name, "oxidepath", dir.path())
        };
        let packed = build_tar_gz(&[
            ("oxidepath-1/README.md", b"text"),
            ("oxidepath-1/oxidepath", b"core"),
        ]);
        let extracted = extract("a.tar.gz", &packed).unwrap();
        assert_eq!(fs::read(extracted.path()).unwrap(), b"core");
        let packed = build_tar_gz(&[("../oxidepath", b"core")]);
        assert!(extract("a.tar.gz", &packed).is_err());
        let packed = build_zip("oxidepath-1/oxidepath.exe", b"core");
        let extracted = extract("a.zip", &packed).unwrap();
        assert_eq!(fs::read(extracted.path()).unwrap(), b"core");
        assert!(extract("a.zip", &build_zip("mihomo.exe", b"core")).is_err());
    }

    #[test]
    fn package_names_follow_each_platform() {
        let version = parse_version("v0.1.0-alpha.14").unwrap();
        for (os, arch, expected) in [
            ("darwin", "arm64", "macos-aarch64.tar.gz"),
            ("darwin", "amd64", "macos-x86_64.tar.gz"),
            ("windows", "amd64", "windows-x86_64.zip"),
            ("windows", "arm64", "windows-aarch64.zip"),
            ("android", "arm64", "android-aarch64.tar.gz"),
            ("android", "armv7", "android-armv7.tar.gz"),
            ("android", "amd64", "android-x86_64.tar.gz"),
        ] {
            assert_eq!(
                oxidepath_asset(&version, os, arch).unwrap(),
                format!("oxidepath-0.1.0-alpha.14-{expected}")
            );
        }
        let linux = oxidepath_asset(&version, "linux", "amd64").unwrap();
        assert!(linux.contains("-linux-x86_64"), "{linux}");
    }

    /// Projects without formal releases use the newest listed prerelease and
    /// the checksum file next to each package.
    #[tokio::test]
    async fn prereleases_are_listed_and_verified_with_their_checksum_file() {
        let name =
            |tag: &str| oxidepath_asset(&parse_version(tag).unwrap(), "linux", "arm64").unwrap();
        let packed = build_tar_gz(&[("oxidepath-1/oxidepath", &fake_elf("arm64"))]);
        let digest = crate::file_hash::hex(Sha256::digest(&packed));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let release = |tag: &str| {
            let name = name(tag);
            serde_json::json!({
                "tag_name": tag,
                "prerelease": true,
                "assets": [
                    {"name": name, "browser_download_url": format!("http://{address}/{tag}"), "size": packed.len()},
                    {"name": format!("{name}.sha256"), "browser_download_url": format!("http://{address}/{tag}.sha256"), "size": 1},
                ],
            })
        };
        let list = serde_json::json!([
            release("v0.1.0-alpha.9"),
            release("v0.1.0-alpha.14"),
            release("v0.1.0-alpha.15"),
        ])
        .to_string()
        .into_bytes();
        let good = format!("{digest}  {}\n", name("v0.1.0-alpha.15"));
        let bad = format!("{}  {}\n", "0".repeat(64), name("v0.1.0-alpha.14"));
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0u8; 2048];
                let count = stream.read(&mut request).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..count]).into_owned();
                let body = match request.split_whitespace().nth(1) {
                    Some("/list") => list.clone(),
                    Some("/v0.1.0-alpha.15.sha256") => good.clone().into_bytes(),
                    Some("/v0.1.0-alpha.14.sha256") => bad.clone().into_bytes(),
                    _ => packed.clone(),
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let routes = [crate::network::Route {
            label: "直连",
            proxy: None,
        }];
        let mut releases = OXIDEPATH
            .list_releases_from(&routes, &format!("http://{address}/list"), "linux", "arm64")
            .await
            .unwrap();
        assert_eq!(
            releases.iter().map(|item| &item.tag).collect::<Vec<_>>(),
            ["v0.1.0-alpha.15", "v0.1.0-alpha.14"]
        );
        let (older, newest) = (releases.pop().unwrap(), releases.pop().unwrap());
        let stage =
            |release| OXIDEPATH.stage_release(root, None, &routes, release, "linux", "arm64");
        assert!(stage(older).await.is_err());
        let StageOutcome::Staged(staged) = stage(newest.clone()).await.unwrap() else {
            panic!("expected a staged core");
        };
        staged.commit(root).unwrap();
        let status = OXIDEPATH.status(root, None);
        assert_eq!(status.current_version(), Some("v0.1.0-alpha.15"));
        assert!(matches!(
            OXIDEPATH.compare(root, None, newest),
            CheckOutcome::UpToDate { .. }
        ));
        // The two projects never see each other's versions.
        assert!(MIHOMO.installed_versions(root).is_empty());

        // The single copy kept by earlier clients recorded the archive's digest.
        let old = tempfile::tempdir().unwrap();
        let cores = OXIDEPATH.dir(old.path());
        fs::create_dir_all(&cores).unwrap();
        fs::write(cores.join(OXIDEPATH.binary_name()), b"old core").unwrap();
        let mut saved = record("v0.1.0-alpha.14");
        saved.sha256 = digest;
        fs::write(
            cores.join(MANIFEST_FILE),
            serde_json::to_vec(&saved).unwrap(),
        )
        .unwrap();
        OXIDEPATH.migrate_single_core(old.path()).unwrap();
        assert_eq!(
            OXIDEPATH.installed_versions(old.path())[0].sha256,
            crate::file_hash::hex(Sha256::digest(b"old core"))
        );
        server.abort();
    }
}
