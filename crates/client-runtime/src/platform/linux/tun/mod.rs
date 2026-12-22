//! A fixed-target polkit helper grants persistent network capabilities to the launcher.
//! It never reads user configuration or starts a privileged desktop process.
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    os::unix::{fs::OpenOptionsExt, io::AsRawFd},
    path::Path,
    process::Command,
};

mod terminal_agent;
mod trusted;
use std::os::unix::fs::MetadataExt;
use trusted::{CORE, LAUNCHER, NETWORK_CAPABILITIES, installed_resources, open_at};
const EXECUTABLE: &str = "/opt/clash-of-rust/clash-of-rust";
const HELPER_ARGUMENT: &str = "--authorize-tun";
const SYNC_CORE_ARGUMENT: &str = "--sync-mihomo-core";
const RESET_CORE_ARGUMENT: &str = "--reset-mihomo-core";

fn status_number(status: &str, key: &str, radix: u32) -> Result<u64> {
    let value = status
        .lines()
        .find_map(|line| line.strip_prefix(key))
        .context("无法读取进程网络权限")?;
    u64::from_str_radix(value.trim(), radix).context("进程权限信息无效")
}

pub fn core_has_tun_permissions(pid: u32) -> Result<bool> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status"))
        .context("无法读取 mihomo 进程权限")?;
    // A core explicitly started by root retains its effective capabilities and
    // can call the system resolver directly. It does not use the ordinary-user
    // launcher's ambient capabilities or its setuid DNS bridge.
    if root_has_tun_permissions(&status)? {
        return Ok(true);
    }
    Ok(status_has_tun_permissions(&status)?
        && trusted::installed_dns_helper()?.metadata()?.mode() & 0o7777 == 0o4755)
}

fn root_has_tun_permissions(status: &str) -> Result<bool> {
    let effective_uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|uids| uids.split_whitespace().nth(1))
        .context("无法读取进程用户身份")?
        .parse::<u32>()
        .context("进程用户身份无效")?;
    Ok(effective_uid == 0
        && status_number(status, "CapEff:", 16)? & NETWORK_CAPABILITIES == NETWORK_CAPABILITIES)
}

fn status_has_tun_permissions(status: &str) -> Result<bool> {
    ["CapEff:", "CapAmb:"]
        .into_iter()
        .try_fold(true, |ready, key| {
            Ok::<_, anyhow::Error>(
                ready
                    && status_number(status, key, 16)? & NETWORK_CAPABILITIES
                        == NETWORK_CAPABILITIES,
            )
        })
}

pub fn check_tun_environment() -> Result<()> {
    let metadata = std::fs::metadata("/dev/net/tun")
        .context("系统没有 /dev/net/tun，请检查 TUN 驱动；容器或 WSL 需要提供 TUN 设备")?;
    use std::os::unix::fs::FileTypeExt;
    ensure!(
        metadata.file_type().is_char_device(),
        "TUN 设备不是字符设备"
    );
    File::options()
        .read(true)
        .write(true)
        .open("/dev/net/tun")
        .context("无法访问 /dev/net/tun，请检查设备访问权限")?;
    check_tun_privileges(&std::fs::read_to_string("/proc/self/status")?)
}

fn check_tun_privileges(status: &str) -> Result<()> {
    ensure!(
        status_number(status, "NoNewPrivs:", 10)? == 0 || root_has_tun_permissions(status)?,
        "启动环境禁止获取网络权限，请从系统应用菜单启动客户端"
    );
    ensure!(
        status_number(status, "CapBnd:", 16)? & NETWORK_CAPABILITIES == NETWORK_CAPABILITIES,
        "启动环境限制了 TUN 网络权限，请检查容器或沙箱设置"
    );
    Ok(())
}

fn capability_attribute() -> [u8; 20] {
    // Linux vfs_cap_data revision 2: little-endian magic, then two
    // permitted/inheritable pairs. No ambient or inheritable capabilities.
    let mut attribute = [0; 20];
    attribute[..4].copy_from_slice(&0x0200_0001_u32.to_le_bytes());
    attribute[4..8].copy_from_slice(&(NETWORK_CAPABILITIES as u32).to_le_bytes());
    attribute
}

fn grant_installed_core() -> Result<()> {
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "TUN 授权助手需要管理员权限"
    );
    ensure!(
        std::env::current_exe()? == Path::new(EXECUTABLE),
        "请使用 DEB 安装的授权助手"
    );
    let resources = installed_resources()?;
    let mut core = open_at(&resources, c"mihomo", CORE, false)?;
    let manifest: serde_json::Value = serde_json::from_reader(open_at(
        &resources,
        c"core.json",
        "/opt/clash-of-rust/resources/core.json",
        false,
    )?)?;
    let expected = manifest["exe_sha256"]
        .as_str()
        .context("内核校验记录缺失")?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = core.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    ensure!(
        clash_client_core::file_hash::hex(hash.finalize()) == expected,
        "内核文件校验失败，请重新安装"
    );
    let launcher = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(LAUNCHER)?;
    trusted::trusted_metadata(&launcher.metadata()?, LAUNCHER, false)?;
    // File capabilities on mihomo would clear ambient capabilities at exec.
    // Migrate the old grant to the fixed launcher before starting a new core.
    if unsafe { libc::fremovexattr(core.as_raw_fd(), c"security.capability".as_ptr()) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ENODATA) {
            return Err(error).context("无法迁移旧内核网络权限");
        }
    }
    let attribute = capability_attribute();
    let result = unsafe {
        libc::fsetxattr(
            launcher.as_raw_fd(),
            c"security.capability".as_ptr(),
            attribute.as_ptr().cast(),
            attribute.len(),
            0,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error())
            .context("无法设置内核启动器网络权限，请检查文件系统是否支持 capabilities");
    }
    // Classic D-Bus does not authenticate an ordinary user's capabilities.
    // Enable the fixed-operation DNS helper in the same one-time grant.
    let dns = trusted::installed_dns_helper()?;
    if unsafe { libc::fchmod(dns.as_raw_fd(), 0o4755) } != 0 {
        return Err(std::io::Error::last_os_error()).context("无法启用专用 TUN DNS 助手");
    }
    Ok(())
}

pub fn core_launcher(core: &Path) -> &Path {
    // The capability launcher intentionally rejects root. A root CLI already
    // has its caller's privileges and must execute mihomo directly.
    if (core == Path::new(CORE) || core == Path::new(trusted::UPDATED_CORE))
        && unsafe { libc::geteuid() } != 0
    {
        Path::new(LAUNCHER)
    } else {
        core
    }
}

pub fn tun_service_installed() -> bool {
    installed_authorized().unwrap_or(false)
}

pub fn privileged_mihomo_info() -> Option<clash_client_core::mihomo_core::BundledMihomo> {
    let core = Path::new(trusted::UPDATED_CORE);
    let info = std::fs::symlink_metadata(core).ok()?;
    if !info.is_file() || info.uid() != 0 || info.mode() & 0o022 != 0 {
        return None;
    }
    clash_client_core::mihomo_core::read_bundled_info(Path::new(trusted::VAR_CORE_DIR))
}

fn ensure_root_dir(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            trusted::trusted_metadata(&meta, &path.to_string_lossy(), true)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn install_synced_core(source: &Path, expected_sha256: &str, version: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    ensure!(
        unsafe { libc::geteuid() } == 0,
        "同步 TUN 内核需要管理员权限"
    );
    ensure!(
        std::env::current_exe()? == Path::new(EXECUTABLE),
        "请使用已安装的客户端同步 TUN 内核"
    );
    ensure!(
        clash_client_core::mihomo_core::valid_sha256_hex(expected_sha256),
        "待同步内核的 SHA256 格式无效"
    );
    ensure!(
        !version.trim().is_empty() && version.len() <= 64 && !version.chars().any(char::is_control),
        "待同步内核的版本号无效"
    );
    let _resources = installed_resources()?;
    let meta = std::fs::symlink_metadata(source).context("找不到待同步的 Mihomo 内核")?;
    ensure!(meta.is_file(), "待同步的 Mihomo 内核不是普通文件");
    let (os, arch) = clash_client_core::mihomo_core::platform_target()
        .context("当前平台不支持同步 Mihomo 内核")?;
    clash_client_core::mihomo_core::validate_binary_header(source, os, arch)?;
    let (actual_sha256, _) = clash_client_core::file_hash::hash_file(source)?;
    ensure!(
        actual_sha256.eq_ignore_ascii_case(expected_sha256),
        "待同步的 Mihomo 内核 SHA256 校验失败"
    );

    ensure_root_dir(Path::new(trusted::VAR))?;
    ensure_root_dir(Path::new(trusted::VAR_LIB))?;
    ensure_root_dir(Path::new(trusted::VAR_APP))?;
    ensure_root_dir(Path::new(trusted::VAR_CORE_DIR))?;

    let dir = Path::new(trusted::VAR_CORE_DIR);
    let mut staged_bin = tempfile::NamedTempFile::new_in(dir)?;
    let mut src = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(source)?;
    std::io::copy(&mut src, staged_bin.as_file_mut())?;
    staged_bin.as_file_mut().flush()?;
    staged_bin.as_file_mut().sync_all()?;
    std::fs::set_permissions(staged_bin.path(), std::fs::Permissions::from_mode(0o755))?;
    let (copied_sha256, _) = clash_client_core::file_hash::hash_file(staged_bin.path())?;
    ensure!(
        copied_sha256.eq_ignore_ascii_case(expected_sha256),
        "复制期间内核文件发生变化"
    );

    let manifest_bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "system": "linux",
        "arch": clash_client_core::mihomo_core::arch_label(arch),
        "version": version,
        "exe_sha256": copied_sha256,
    }))?;
    let mut staged_manifest = tempfile::NamedTempFile::new_in(dir)?;
    staged_manifest.as_file_mut().write_all(&manifest_bytes)?;
    staged_manifest.as_file_mut().flush()?;
    staged_manifest.as_file_mut().sync_all()?;
    std::fs::set_permissions(
        staged_manifest.path(),
        std::fs::Permissions::from_mode(0o644),
    )?;

    staged_bin
        .persist(trusted::UPDATED_CORE)
        .map_err(|error| error.error)
        .context("无法落盘 TUN 内核")?;
    staged_manifest
        .persist(trusted::UPDATED_CORE_MANIFEST)
        .map_err(|error| error.error)
        .context("无法落盘 TUN 内核校验清单")?;
    Ok(())
}

fn remove_synced_core() -> Result<()> {
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "恢复内置 TUN 内核需要管理员权限"
    );
    ensure!(
        std::env::current_exe()? == Path::new(EXECUTABLE),
        "请使用已安装的客户端恢复内置 TUN 内核"
    );
    let _resources = installed_resources()?;
    if Path::new(trusted::VAR_CORE_DIR).exists() {
        trusted::trusted_metadata(
            &std::fs::symlink_metadata(trusted::VAR_CORE_DIR)?,
            trusted::VAR_CORE_DIR,
            true,
        )?;
        for path in [trusted::UPDATED_CORE, trusted::UPDATED_CORE_MANIFEST] {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(())
}

pub fn sync_privileged_mihomo(
    _resources: &Path,
    staged: &Path,
    expected_sha256: &str,
    version: &str,
) -> Result<()> {
    if unsafe { libc::geteuid() } == 0 {
        return install_synced_core(staged, expected_sha256, version);
    }
    ensure!(
        matches!(std::env::current_exe()?.as_path(), path if path == Path::new(EXECUTABLE) || path == Path::new("/opt/clash-of-rust/cor")),
        "同步 TUN 内核仅支持系统安装的客户端"
    );
    ensure!(
        Path::new("/usr/bin/pkexec").is_file(),
        "缺少 pkexec，无法获取管理员授权同步 TUN 内核"
    );
    let output = Command::new("/usr/bin/pkexec")
        .arg("--disable-internal-agent")
        .arg(EXECUTABLE)
        .arg(SYNC_CORE_ARGUMENT)
        .arg(staged)
        .arg(expected_sha256)
        .arg(version)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .context("无法启动 TUN 内核同步授权")?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(126) => bail!("已取消内核同步管理员授权，原 TUN 内核保持不变"),
        Some(127) => bail!("无法获得管理员授权，请检查 polkit 与桌面认证代理"),
        _ => {
            let detail = String::from_utf8_lossy(&output.stderr);
            bail!(
                "同步 TUN 内核失败：{}",
                detail.chars().take(500).collect::<String>().trim()
            );
        }
    }
}

pub fn reset_privileged_mihomo(_resources: &Path) -> Result<()> {
    if privileged_mihomo_info().is_none() {
        return Ok(());
    }
    if unsafe { libc::geteuid() } == 0 {
        return remove_synced_core();
    }
    ensure!(
        matches!(std::env::current_exe()?.as_path(), path if path == Path::new(EXECUTABLE) || path == Path::new("/opt/clash-of-rust/cor")),
        "恢复内置 TUN 内核仅支持系统安装的客户端"
    );
    ensure!(
        Path::new("/usr/bin/pkexec").is_file(),
        "缺少 pkexec，无法获取管理员授权恢复内置 TUN 内核"
    );
    let output = Command::new("/usr/bin/pkexec")
        .arg("--disable-internal-agent")
        .arg(EXECUTABLE)
        .arg(RESET_CORE_ARGUMENT)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .context("无法启动恢复内置内核授权")?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(126) => bail!("已取消内核同步管理员授权，原 TUN 内核保持不变"),
        Some(127) => bail!("无法获得管理员授权，请检查 polkit 与桌面认证代理"),
        _ => {
            let detail = String::from_utf8_lossy(&output.stderr);
            bail!(
                "恢复内置 TUN 内核失败：{}",
                detail.chars().take(500).collect::<String>().trim()
            );
        }
    }
}

pub fn authorize_tun(core: &Path) -> Result<()> {
    authorize(core, false)
}

pub fn authorize_tun_terminal(core: &Path) -> Result<()> {
    authorize(core, true)
}

/// Grant only the installed, fixed-target helper before a sudo CLI drops root.
pub fn authorize_tun_for_user() -> Result<()> {
    ensure!(unsafe { libc::geteuid() } == 0, "授权需要管理员身份");
    let _resources = installed_resources()?;
    if !installed_authorized()? {
        let status = Command::new(EXECUTABLE)
            .arg(HELPER_ARGUMENT)
            .status()
            .context("无法运行固定 TUN 授权助手")?;
        ensure!(status.success(), "固定 TUN 授权助手执行失败");
    }
    Ok(())
}

fn installed_authorized() -> Result<bool> {
    let launcher = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(LAUNCHER)?;
    trusted::trusted_metadata(&launcher.metadata()?, LAUNCHER, false)?;
    let mut attribute = [0u8; 20];
    let size = unsafe {
        libc::fgetxattr(
            launcher.as_raw_fd(),
            c"security.capability".as_ptr(),
            attribute.as_mut_ptr().cast(),
            attribute.len(),
        )
    };
    Ok(size == 20
        && attribute == capability_attribute()
        && trusted::installed_dns_helper()?.metadata()?.mode() & 0o7777 == 0o4755)
}

fn authorize(core: &Path, terminal: bool) -> Result<()> {
    if unsafe { libc::geteuid() } == 0 {
        check_tun_environment()?;
        ensure!(
            root_has_tun_permissions(&std::fs::read_to_string("/proc/self/status")?)?,
            "当前 root 进程缺少 TUN 网络权限，请检查容器或服务的 capability 限制"
        );
        return Ok(());
    }
    ensure!(
        core == Path::new(CORE),
        "自动 TUN 授权仅支持 DEB 安装的内核，请先安装客户端"
    );
    ensure!(
        matches!(std::env::current_exe()?.as_path(), path if path == Path::new(EXECUTABLE) || path == Path::new("/opt/clash-of-rust/cor")),
        "请从已安装的客户端请求 TUN 授权"
    );
    // Also validate before showing the authorization prompt.
    let _resources = installed_resources()?;
    if installed_authorized()? {
        return Ok(());
    }
    ensure!(
        Path::new("/usr/bin/pkexec").is_file(),
        "缺少 pkexec，请安装 pkexec 后重新开启 TUN"
    );
    let _agent = if terminal {
        terminal_agent::TerminalAgent::start()?
    } else {
        None
    };
    let mut command = Command::new("/usr/bin/pkexec");
    command.arg("--disable-internal-agent");
    let status = command
        .args([EXECUTABLE, HELPER_ARGUMENT])
        .stdin(if terminal {
            std::process::Stdio::inherit()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::null())
        .stderr(if terminal {
            std::process::Stdio::inherit()
        } else {
            std::process::Stdio::piped()
        })
        .output()
        .context("无法启动 TUN 授权助手")?;
    match status.status.code() {
        Some(0) => {
            ensure!(
                installed_authorized()?,
                "TUN 授权未生效，请检查安装助手的网络权限与 DNS 助手"
            );
            Ok(())
        }
        Some(126) => bail!("TUN 授权已取消，当前代理模式保持不变"),
        Some(127) if terminal => bail!("无法获得 TUN 管理员授权，请检查 polkit 服务及终端认证"),
        Some(127) => bail!("无法获得 TUN 授权，请检查 polkit 与桌面认证代理"),
        _ => {
            // This fixed helper emits only local installation diagnostics.
            let detail = String::from_utf8_lossy(&status.stderr);
            bail!(
                "TUN 授权失败：{}",
                detail.chars().take(500).collect::<String>().trim()
            );
        }
    }
}

pub fn tun_helper_main() -> bool {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.iter().any(|arg| arg == HELPER_ARGUMENT) {
        let result = if arguments.len() == 1 && arguments[0] == HELPER_ARGUMENT {
            grant_installed_core()
        } else {
            Err(anyhow::anyhow!("TUN 授权助手不接受其他参数"))
        };
        return finish_helper(result);
    }
    if arguments
        .first()
        .is_some_and(|arg| arg == SYNC_CORE_ARGUMENT)
    {
        let result = match arguments.as_slice() {
            [_, source, sha, version] => match (sha.to_str(), version.to_str()) {
                (Some(sha), Some(version)) => install_synced_core(Path::new(source), sha, version),
                _ => Err(anyhow::anyhow!("同步 TUN 内核参数编码无效")),
            },
            _ => Err(anyhow::anyhow!("同步 TUN 内核参数无效")),
        };
        return finish_helper(result);
    }
    if arguments
        .first()
        .is_some_and(|arg| arg == RESET_CORE_ARGUMENT)
    {
        let result = if arguments.len() == 1 {
            remove_synced_core()
        } else {
            Err(anyhow::anyhow!("恢复内置 TUN 内核不接受其他参数"))
        };
        return finish_helper(result);
    }
    false
}

fn finish_helper(result: Result<()>) -> bool {
    match result {
        Ok(()) => true,
        Err(error) => {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_require_both_bits_and_use_kernel_file_format() {
        for (bits, ready) in [
            (0, false),
            (1 << 12, false),
            (1 << 13, false),
            (0x3000, true),
            (u64::MAX, true),
        ] {
            let value = status_number(
                &format!("Name:\tmihomo\nCapEff:\t{bits:016x}\n"),
                "CapEff:",
                16,
            )
            .unwrap();
            assert_eq!(value & NETWORK_CAPABILITIES == NETWORK_CAPABILITIES, ready);
        }
        assert!(status_number("Name: mihomo", "CapEff:", 16).is_err());
        assert_eq!(
            capability_attribute(),
            [1, 0, 0, 2, 0, 48, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn tun_requires_effective_and_inherited_dns_permissions() {
        for (effective, ambient, ready) in [
            (0, 0, false),
            (0x3000, 0, false), // Previous file-only grant loses DNS permissions.
            (0, 0x3000, false),
            (0x3000, 0x1000, false),
            (0x3000, 0x3000, true),
        ] {
            let status = format!("CapEff:\t{effective:x}\nCapAmb:\t{ambient:x}\n");
            assert_eq!(status_has_tun_permissions(&status).unwrap(), ready);
        }
        assert!(status_has_tun_permissions("CapEff: 3000\n").is_err());
    }

    #[test]
    fn root_tun_requires_effective_root_and_both_network_capabilities() {
        for (uids, effective, ready) in [
            ("0 0 0 0", 0x3000, true),
            ("0 0 0 0", 0x1000, false),
            ("0 0 0 0", 0, false),
            ("1000 1000 1000 1000", 0x3000, false),
            ("0 1000 0 1000", 0x3000, false),
        ] {
            let status = format!("Uid:\t{uids}\nCapEff:\t{effective:x}\nCapAmb:\t0\n");
            assert_eq!(root_has_tun_permissions(&status).unwrap(), ready);
        }
        assert!(root_has_tun_permissions("Uid: 0\nCapEff: 3000\n").is_err());
        assert!(root_has_tun_permissions("CapEff: 3000\n").is_err());
    }

    #[test]
    fn no_new_privileges_allows_existing_root_capabilities_but_never_grants_them() {
        for (uid, effective, bounding, no_new_privs, allowed) in [
            (0, 0x3000, 0x3000, 1, true),
            (0, 0x1000, 0x3000, 1, false),
            (0, 0x3000, 0x1000, 1, false),
            (1000, 0x3000, 0x3000, 1, false),
            (1000, 0, 0x3000, 0, true),
        ] {
            let status = format!(
                "Uid:\t{uid} {uid} {uid} {uid}\nCapEff:\t{effective:x}\nCapBnd:\t{bounding:x}\nNoNewPrivs:\t{no_new_privs}\n"
            );
            assert_eq!(check_tun_privileges(&status).is_ok(), allowed);
        }
    }

    #[test]
    fn helper_refuses_writable_and_symlink_targets_without_changing_them() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("core");
        std::fs::write(&path, b"untrusted").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        let parent = File::open(tmp.path()).unwrap();
        assert!(open_at(&parent, c"core", &path.display().to_string(), false).is_err());
        std::os::unix::fs::symlink(&path, tmp.path().join("link")).unwrap();
        assert!(
            open_at(
                &parent,
                c"link",
                &tmp.path().join("link").display().to_string(),
                false
            )
            .is_err()
        );
        assert_eq!(std::fs::read(path).unwrap(), b"untrusted");
    }

    #[test]
    fn open_at_uses_opath_for_execute_only_directories_and_reports_unreadable_file_details() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let parent = File::open(tmp.path()).unwrap();

        let dir = tmp.path().join("exec-only");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o111)).unwrap();
        let dir_display = dir.display().to_string();
        let dir_result = open_at(&parent, c"exec-only", &dir_display, true);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            let message = dir_result.unwrap_err().to_string();
            assert!(
                message.contains("必须由 root 所有") && message.contains(&dir_display),
                "execute-only directory should pass O_PATH openat and reach metadata validation: {message}"
            );
        } else {
            assert!(dir_result.is_ok());
        }

        let file = tmp.path().join("mihomo");
        std::fs::write(&file, b"core").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o111)).unwrap();
        let file_display = file.display().to_string();
        let file_result = open_at(&parent, c"mihomo", &file_display, false);
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            let message = file_result.unwrap_err().to_string();
            assert!(
                message.contains(&file_display)
                    && message.contains("0111")
                    && message.contains("Permission denied"),
                "{message}"
            );
        }
    }
}
