//! Fixed installation paths and descriptor-based validation shared with the launcher.
use anyhow::{Result, ensure};
use std::{
    ffi::CStr,
    fs::File,
    os::unix::{
        fs::MetadataExt,
        io::{AsRawFd, FromRawFd},
    },
};

pub(crate) const OPT: &str = "/opt";
pub(crate) const APP: &str = "/opt/clash-of-rust";
pub(crate) const EXECUTABLE: &str = "/opt/clash-of-rust/clash-of-rust";
pub(crate) const CORE: &str = "/opt/clash-of-rust/resources/mihomo";
pub(crate) const LAUNCHER: &str = "/opt/clash-of-rust/clash-tun-launcher";
pub(crate) const LIBEXEC: &str = "/opt/clash-of-rust/libexec";
pub(crate) const DNS_HELPER: &str = "/opt/clash-of-rust/libexec/resolvectl";
pub(crate) const RESOURCES: &str = "/opt/clash-of-rust/resources";
pub(crate) const NETWORK_CAPABILITIES: u64 = (1 << 12) | (1 << 13);

fn open_error(path: &str, directory: bool, error: std::io::Error) -> anyhow::Error {
    if let Ok(metadata) = std::fs::symlink_metadata(path) {
        let mode = metadata.mode() & 0o7777;
        let owner = format!("{}:{}", metadata.uid(), metadata.gid());
        return if directory {
            anyhow::anyhow!(
                "无法安全打开安装目录 {path}（当前权限 {mode:04o}，属主 {owner}）：{error}；请检查目录权限（正常应为 root:root 0755）或重新安装 DEB"
            )
        } else {
            anyhow::anyhow!(
                "无法安全打开安装文件 {path}（当前权限 {mode:04o}，属主 {owner}）：{error}；请检查文件权限或重新安装 DEB"
            )
        };
    }
    anyhow::anyhow!("无法安全打开安装路径 {path}：{error}；请检查路径权限或重新安装 DEB")
}

pub(crate) fn trusted_metadata(
    metadata: &std::fs::Metadata,
    path: &str,
    directory: bool,
) -> Result<()> {
    let mode = metadata.mode() & 0o7777;
    let owner = format!("{}:{}", metadata.uid(), metadata.gid());
    ensure!(
        metadata.uid() == 0 && metadata.mode() & 0o022 == 0,
        "安装路径 {path} 必须由 root 所有且其他用户不可写（当前权限 {mode:04o}，属主 {owner}），请重新安装 DEB"
    );
    ensure!(
        if directory {
            metadata.is_dir()
        } else {
            metadata.is_file() && metadata.nlink() == 1
        },
        "安装路径 {path} 的文件类型或硬链接数量无效，请重新安装 DEB"
    );
    Ok(())
}

fn open_root() -> Result<File> {
    let flags = libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_DIRECTORY;
    // SAFETY: c"/" is a valid static NUL-terminated path; O_PATH opens the root directory
    // without following symlinks and without requiring directory read permission.
    let fd = unsafe { libc::open(c"/".as_ptr(), flags) };
    if fd < 0 {
        let error = std::io::Error::last_os_error();
        return Err(open_error("/", true, error));
    }
    // SAFETY: fd is a freshly opened valid descriptor owned exclusively by this File.
    let file = unsafe { File::from_raw_fd(fd) };
    trusted_metadata(&file.metadata()?, "/", true)?;
    Ok(file)
}

pub(crate) fn open_at(parent: &File, name: &CStr, path: &str, directory: bool) -> Result<File> {
    let flags = if directory {
        libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_DIRECTORY
    } else {
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC
    };
    // SAFETY: parent holds a live directory descriptor and name is a valid NUL-terminated
    // C string; Linux O_PATH directory descriptors support fstat and openat without read bits.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        let error = std::io::Error::last_os_error();
        return Err(open_error(path, directory, error));
    }
    // SAFETY: fd is a freshly opened valid descriptor owned exclusively by this File.
    let file = unsafe { File::from_raw_fd(fd) };
    trusted_metadata(&file.metadata()?, path, directory)?;
    Ok(file)
}

fn installed_app() -> Result<File> {
    let root = open_root()?;
    let opt = open_at(&root, c"opt", OPT, true)?;
    let app = open_at(&opt, c"clash-of-rust", APP, true)?;
    // Validate the fixed executable as well as the target, without following links.
    let _executable = open_at(&app, c"clash-of-rust", EXECUTABLE, false)?;
    let _launcher = open_at(&app, c"clash-tun-launcher", LAUNCHER, false)?;
    Ok(app)
}

pub(crate) fn installed_dns_helper() -> Result<File> {
    let app = installed_app()?;
    let helpers = open_at(&app, c"libexec", LIBEXEC, true)?;
    let name = std::ffi::CString::new(
        std::path::Path::new(DNS_HELPER)
            .file_name()
            .unwrap()
            .as_encoded_bytes(),
    )?;
    open_at(&helpers, &name, DNS_HELPER, false)
}

pub(crate) fn installed_resources() -> Result<File> {
    let app = installed_app()?;
    let _dns = installed_dns_helper()?;
    open_at(&app, c"resources", RESOURCES, true)
}
