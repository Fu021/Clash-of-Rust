use anyhow::{Context, Result, ensure};
use clash_client_core::config::atomic_write;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const NAME: &str = "clash-of-rust-cli.service";

pub fn path() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    let base = base.filter(|path| path.is_absolute());
    Ok(base
        .ok_or_else(|| anyhow::anyhow!("无法确定用户配置目录"))?
        .join("systemd/user")
        .join(NAME))
}

pub fn definition(executable: &Path, data: &Path, resources: Option<&Path>) -> Result<String> {
    let mut arguments = vec![
        executable.as_os_str(),
        "run".as_ref(),
        "--data-dir".as_ref(),
        data.as_os_str(),
    ];
    if let Some(resources) = resources {
        arguments.extend(["--resources".as_ref(), resources.as_os_str()]);
    }
    let arguments = arguments
        .into_iter()
        .map(|argument| {
            let argument = argument
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("服务路径必须是 UTF-8"))?;
            ensure!(
                !argument.contains(['\0', '\n', '\r']),
                "服务路径不能包含控制字符"
            );
            Ok(format!(
                "\"{}\"",
                argument
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('%', "%%")
                    .replace('$', "$$")
            ))
        })
        .collect::<Result<Vec<_>>>()?
        .join(" ");
    Ok(format!(
        "[Unit]\nDescription=Clash of Rust CLI\nAfter=network-online.target\n\n[Service]\nType=simple\nExecStart={arguments}\nTimeoutStopSec=45\n\n[Install]\nWantedBy=default.target\n"
    ))
}

/// The definition apart from the program's location, which moves with updates.
fn profile(definition: &str) -> Option<&str> {
    definition
        .split_once("\nExecStart=")?
        .1
        .split_once("\" \"run\" ")
        .map(|(_, rest)| rest)
}

fn enabled(path: &Path) -> bool {
    path.with_file_name("default.target.wants")
        .join(NAME)
        .symlink_metadata()
        .is_ok()
}

/// The installed definition, unless it belongs to another data directory.
fn installed(path: &Path, definition: &str) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok((profile(&text) == profile(definition)).then_some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("无法读取 CLI 登录自启配置"),
    }
}

/// Whether the login service runs this data directory.
pub(super) fn active(executable: &Path, data: &Path) -> Result<bool> {
    let path = path()?;
    Ok(enabled(&path) && installed(&path, &definition(executable, data, None)?)?.is_some())
}

pub(super) fn install(executable: &Path, data: &Path) -> Result<()> {
    ensure!(executable.is_file(), "缺少命令行程序，无法设置开机即启动");
    let path = path()?;
    let text = definition(executable, data, None)?;
    let previous = installed(&path, &text)?;
    ensure!(
        previous.is_some() || !path.try_exists()?,
        "已有不同配置的 CLI 登录服务，请先从原数据目录移除它"
    );
    let result = (|| {
        if previous.as_ref() != Some(&text) {
            atomic_write(&path, text.as_bytes())?;
        }
        systemctl(&["daemon-reload"])?;
        systemctl(&["enable", NAME])
    })();
    if result.is_err() {
        // A unit that systemd refused must not appear as a working setting.
        let _ = match previous {
            Some(previous) => atomic_write(&path, previous.as_bytes()),
            None => std::fs::remove_file(&path).map_err(Into::into),
        };
    }
    result
}

/// Leaves a running background and services of other data directories alone.
pub(super) fn remove(executable: &Path, data: &Path) -> Result<()> {
    let path = path()?;
    if installed(&path, &definition(executable, data, None)?)?.is_none() {
        return Ok(());
    }
    systemctl(&["disable", NAME])?;
    std::fs::remove_file(&path)?;
    systemctl(&["daemon-reload"])
}

pub fn systemctl(arguments: &[&str]) -> Result<()> {
    run(
        Command::new("systemctl").arg("--user").args(arguments),
        "无法调用 systemctl --user；请在有用户会话的终端配置后台自启",
    )
}

/// Collects the output: the terminal interface may be drawing on the screen.
pub(super) fn run(command: &mut Command, missing: &'static str) -> Result<()> {
    let output = command.stdin(Stdio::null()).output().context(missing)?;
    ensure!(
        output.status.success(),
        "{} {} ({}) {}",
        command.get_program().to_string_lossy(),
        command
            .get_args()
            .map(|argument| argument.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" "),
        output.status,
        String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(500)
            .collect::<String>()
            .trim()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition_preserves_installed_units_and_quotes_paths() {
        let text = definition(
            Path::new("/opt/clash-of-rust/cor"),
            Path::new("/home/example/profile \"$x%\\"),
            Some(Path::new("/opt/clash-of-rust/resources")),
        )
        .unwrap();
        assert!(text.contains(
            "ExecStart=\"/opt/clash-of-rust/cor\" \"run\" \"--data-dir\" \"/home/example/profile \\\"$$x%%\\\\\" \"--resources\" \"/opt/clash-of-rust/resources\"\n"
        ));
        assert!(text.contains("Type=simple\n"));
        assert!(text.contains("WantedBy=default.target\n"));
        for bad in ["/profile\nother", "/profile\r", "/profile\0"] {
            assert!(definition(Path::new("/cor"), Path::new(bad), None).is_err());
        }
    }

    #[test]
    fn a_moved_program_keeps_its_service_but_other_profiles_do_not_match() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join(NAME);
        let ours = |executable: &str| {
            definition(Path::new(executable), Path::new("/home/example/cor"), None).unwrap()
        };
        assert_eq!(installed(&path, &ours("/opt/cor")).unwrap(), None);
        std::fs::write(&path, ours("/old/cor")).unwrap();
        assert_eq!(
            installed(&path, &ours("/opt/cor")).unwrap(),
            Some(ours("/old/cor"))
        );
        for other in [
            definition(Path::new("/opt/cor"), Path::new("/other"), None).unwrap(),
            "[Service]\nExecStart=/usr/bin/true\n".into(),
        ] {
            std::fs::write(&path, other).unwrap();
            assert_eq!(installed(&path, &ours("/opt/cor")).unwrap(), None);
        }
    }
}
