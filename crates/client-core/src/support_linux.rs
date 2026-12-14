//! Read-only Linux installation path and security diagnostics.
use serde_json::{Map, Value, json};
use std::{
    ffi::CString,
    fs::File,
    io::Read,
    os::unix::{ffi::OsStrExt, fs::MetadataExt, io::FromRawFd},
    path::Path,
    time::UNIX_EPOCH,
};

const EXPECTED_NETWORK_CAP_V2: [u8; 20] =
    [1, 0, 0, 2, 0, 48, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

const FIXED_PATHS: [(&str, bool, bool); 8] = [
    ("/opt", true, false),
    ("/opt/clash-of-rust", true, false),
    ("/opt/clash-of-rust/clash-of-rust", false, false),
    ("/opt/clash-of-rust/clash-tun-launcher", false, true),
    ("/opt/clash-of-rust/libexec", true, false),
    ("/opt/clash-of-rust/libexec/resolvectl", false, false),
    ("/opt/clash-of-rust/resources", true, false),
    ("/opt/clash-of-rust/resources/mihomo", false, true),
];

pub(super) fn collect() -> Value {
    let paths: Vec<Value> = FIXED_PATHS
        .iter()
        .map(|(path, directory, check_caps)| inspect_path(Path::new(path), *directory, *check_caps))
        .collect();
    let mut snapshot = json!({
        "state": "collected",
        "paths": paths,
        "process_security": process_security(),
    });
    if let Some(os_release) = read_key_value_file(
        Path::new("/etc/os-release"),
        8 * 1024,
        &["ID", "VERSION_ID", "VERSION_CODENAME", "PRETTY_NAME"],
    ) {
        snapshot["os_release"] = os_release;
    }
    if let Some(mint_info) = read_key_value_file(
        Path::new("/etc/linuxmint/info"),
        4 * 1024,
        &["RELEASE", "CODENAME", "EDITION", "DESCRIPTION"],
    ) {
        snapshot["mint_info"] = mint_info;
    }
    if let Some(mount) = opt_mount() {
        snapshot["opt_mount"] = mount;
    }
    snapshot
}

fn probe_open(path: &Path, flags: libc::c_int) -> String {
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return "invalid_path".into();
    };
    // SAFETY: cpath is a valid NUL-terminated path string and flags only request
    // read-only or O_PATH opening without creating files.
    let fd = unsafe { libc::open(cpath.as_ptr(), flags) };
    if fd >= 0 {
        // SAFETY: fd is a newly opened descriptor owned exclusively by this File
        // and is closed immediately when dropped.
        let _file = unsafe { File::from_raw_fd(fd) };
        return "ok".into();
    }
    classify_errno(std::io::Error::last_os_error().raw_os_error())
}

fn classify_errno(code: Option<i32>) -> String {
    match code {
        Some(libc::EACCES | libc::EPERM) => "permission_denied".into(),
        Some(libc::ENOENT) => "not_found".into(),
        Some(libc::ELOOP) => "symlink".into(),
        Some(libc::ENOTDIR) => "not_directory".into(),
        Some(other) => format!("os_error_{other}"),
        None => "unknown".into(),
    }
}

fn has_posix_acl(path: &Path) -> Option<bool> {
    let cpath = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: cpath and attribute name are valid NUL-terminated C strings; passing
    // a null buffer with size zero only queries the attribute length.
    let size = unsafe {
        libc::lgetxattr(
            cpath.as_ptr(),
            c"system.posix_acl_access".as_ptr(),
            std::ptr::null_mut(),
            0,
        )
    };
    if size >= 0 {
        return Some(true);
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ENODATA | libc::EOPNOTSUPP | libc::ENOSYS) => Some(false),
        _ => None,
    }
}

fn inspect_capability(path: &Path) -> Value {
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return json!("invalid_path");
    };
    let mut buffer = [0u8; 64];
    // SAFETY: cpath and attribute name are valid NUL-terminated C strings; buffer is
    // writable for buffer.len() bytes for the duration of this synchronous call.
    let size = unsafe {
        libc::lgetxattr(
            cpath.as_ptr(),
            c"security.capability".as_ptr(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    if size >= 0 {
        let len = size as usize;
        if len == EXPECTED_NETWORK_CAP_V2.len() && buffer[..len] == EXPECTED_NETWORK_CAP_V2 {
            return json!("network_caps");
        }
        return json!(format!("present_len_{len}"));
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ENODATA) => json!("absent"),
        Some(libc::EOPNOTSUPP | libc::ENOSYS) => json!("unsupported"),
        Some(libc::ERANGE) => json!("present_large"),
        code => json!(classify_errno(code)),
    }
}

pub(super) fn inspect_path(path: &Path, expect_directory: bool, check_caps: bool) -> Value {
    let display = path.to_string_lossy();
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            let state = match error.kind() {
                std::io::ErrorKind::NotFound => "missing",
                std::io::ErrorKind::PermissionDenied => "permission_denied",
                _ => "inspect_failed",
            };
            let mut row = json!({
                "path": display,
                "state": state,
            });
            if let Some(code) = error.raw_os_error() {
                row["os_error"] = json!(code);
            }
            return row;
        }
    };
    let file_type = metadata.file_type();
    let kind = if file_type.is_dir() {
        "directory"
    } else if file_type.is_file() {
        "file"
    } else if file_type.is_symlink() {
        "symlink"
    } else {
        "other"
    };
    let mode = metadata.mode() & 0o7777;
    let open_read = probe_open(
        path,
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
    );
    let mut row = json!({
        "path": display,
        "state": "present",
        "kind": kind,
        "mode": format!("{mode:04o}"),
        "uid": metadata.uid(),
        "gid": metadata.gid(),
        "nlink": metadata.nlink(),
        "size": metadata.len(),
        "modified_unix": metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|time| time.as_secs()),
        "changed_unix": metadata.ctime(),
        "open_read": open_read,
    });
    if expect_directory {
        row["open_path"] = json!(probe_open(
            path,
            libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_DIRECTORY,
        ));
    }
    if let Some(acl) = has_posix_acl(path) {
        row["posix_acl"] = json!(acl);
    }
    if check_caps {
        row["capability"] = inspect_capability(path);
    }
    row
}

fn read_bounded(path: &Path, limit: u64) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_key_value_file(path: &Path, limit: u64, allowed: &[&str]) -> Option<Value> {
    let text = read_bounded(path, limit)?;
    let mut map = Map::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !allowed.contains(&key) {
            continue;
        }
        let value = value.trim().trim_matches('"').trim_matches('\'');
        let bounded: String = value.chars().take(128).collect();
        map.insert(key.to_owned(), Value::String(bounded));
    }
    (!map.is_empty()).then_some(Value::Object(map))
}

fn opt_mount() -> Option<Value> {
    let mounts = read_bounded(Path::new("/proc/self/mounts"), 64 * 1024)?;
    parse_mount_for_path(&mounts, "/opt")
}

pub(super) fn parse_mount_for_path(mounts: &str, target: &str) -> Option<Value> {
    let mut best: Option<(&str, &str, Vec<&str>)> = None;
    for line in mounts.lines() {
        let mut fields = line.split_whitespace();
        let Some(_source) = fields.next() else {
            continue;
        };
        let (Some(mount_point), Some(fs_type), Some(options)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let matches = if mount_point == "/" {
            true
        } else {
            target == mount_point
                || target
                    .strip_prefix(mount_point)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        if !matches {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(prev, _, _)| mount_point.len() >= prev.len())
        {
            let flags = options
                .split(',')
                .filter(|option| {
                    matches!(
                        *option,
                        "ro" | "rw"
                            | "nosuid"
                            | "nodev"
                            | "noexec"
                            | "relatime"
                            | "noatime"
                            | "acl"
                            | "noacl"
                            | "user_xattr"
                            | "nouser_xattr"
                    )
                })
                .collect();
            best = Some((mount_point, fs_type, flags));
        }
    }
    best.map(|(mount_point, fs_type, flags)| {
        json!({
            "mount_point": mount_point,
            "fs_type": fs_type,
            "flags": flags,
        })
    })
}

fn process_security() -> Value {
    let mut info = Map::new();
    if let Some(status) = read_bounded(Path::new("/proc/self/status"), 16 * 1024) {
        for (prefix, key) in [
            ("Uid:", "uid"),
            ("Gid:", "gid"),
            ("NoNewPrivs:", "no_new_privs"),
            ("CapEff:", "cap_eff"),
            ("CapBnd:", "cap_bnd"),
        ] {
            if let Some(value) = status
                .lines()
                .find_map(|line| line.strip_prefix(prefix))
                .map(str::trim)
            {
                let bounded: String = value.chars().take(64).collect();
                info.insert(key.into(), Value::String(bounded));
            }
        }
    }
    if let Some(attr) = read_bounded(Path::new("/proc/self/attr/current"), 256) {
        let context: String = attr
            .trim_matches(|ch: char| ch.is_whitespace() || ch == '\0')
            .chars()
            .filter(|ch| !ch.is_control())
            .take(128)
            .collect();
        if !context.is_empty() {
            info.insert("lsm_context".into(), Value::String(context));
        }
    }
    Value::Object(info)
}
