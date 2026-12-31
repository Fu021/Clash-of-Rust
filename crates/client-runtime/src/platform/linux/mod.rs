use super::*;
pub fn configured_proxy(scheme: &str) -> Result<Option<String>> {
    if super::kde::active() {
        return super::kde::configured_proxy(scheme);
    }
    let state = read()?;
    if !matches!(state.get("org.gnome.system.proxy|mode"), Some(Some(ProxyValue::Text(mode))) if mode.trim_matches('\'') == "manual")
    {
        return Ok(None);
    }
    let kind = if scheme == "https" { "https" } else { "http" };
    for kind in [kind, "http"] {
        if let (Some(Some(ProxyValue::Text(host))), Some(Some(ProxyValue::Text(port)))) = (
            state.get(&format!("org.gnome.system.proxy.{kind}|host")),
            state.get(&format!("org.gnome.system.proxy.{kind}|port")),
        ) && !host.trim_matches('\'').is_empty()
            && let Ok(port) = port.parse::<u16>()
            && port > 0
        {
            let host = host.trim_matches('\'');
            let host = if host.contains(':') {
                format!("[{host}]")
            } else {
                host.to_owned()
            };
            return Ok(Some(format!("http://{host}:{port}")));
        }
    }
    Ok(None)
}

pub(super) fn startup_path() -> Result<std::path::PathBuf> {
    let base = if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        std::path::PathBuf::from(path)
    } else {
        std::path::PathBuf::from(std::env::var_os("HOME").context("无法确定用户配置目录")?)
            .join(".config")
    };
    Ok(base.join("autostart/clash-of-rust.desktop"))
}
pub fn autostart_enabled() -> Result<bool> {
    Ok(startup_path()?.exists())
}
pub fn show_requested() -> bool {
    crate::config::Store::discover()
        .ok()
        .is_some_and(|store| std::fs::remove_file(store.root.join("show-window")).is_ok())
}
pub fn set_autostart(enabled: bool) -> Result<()> {
    let path = startup_path()?;
    let failed = "无法修改登录启动项";
    if enabled {
        std::fs::create_dir_all(path.parent().context("自启路径无效")?).context(failed)?;
        atomic_write(
            &path,
            super::linux_startup::entry(&crate::platform::autostart_executable()?).as_bytes(),
        )
        .context(failed)?;
    } else if path.exists() {
        std::fs::remove_file(&path).context(failed)?;
    }
    Ok(())
}
pub fn open_directory(path: &Path) -> Result<()> {
    super::gio::open_path(path)
}
pub fn open_text_editor(path: &Path) -> Result<()> {
    super::gio::open_path(path).or_else(|_| super::gio::open_plain_text(path))
}
pub fn open_url(url: &str) -> Result<()> {
    super::gio::open_uri(url)
}

pub fn description() -> &'static str {
    "Linux GNOME / KDE 原生系统代理"
}

fn cosmic_desktop(value: &str) -> bool {
    value
        .split(':')
        .any(|desktop| desktop.eq_ignore_ascii_case("cosmic"))
}

pub(super) fn ensure_system_proxy_supported() -> Result<()> {
    if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|value| cosmic_desktop(&value)) {
        bail!("COSMIC 桌面暂不支持系统代理，请使用 TUN 或在应用中配置代理");
    }
    Ok(())
}

fn keys() -> [&'static str; 9] {
    [
        "org.gnome.system.proxy|mode",
        "org.gnome.system.proxy.http|host",
        "org.gnome.system.proxy.http|port",
        "org.gnome.system.proxy.https|host",
        "org.gnome.system.proxy.https|port",
        "org.gnome.system.proxy.socks|host",
        "org.gnome.system.proxy.socks|port",
        "org.gnome.system.proxy|ignore-hosts",
        "org.gnome.system.proxy|use-same-proxy",
    ]
}

pub fn read() -> Result<ProxyState> {
    if super::kde::active() {
        return super::kde::read();
    }
    let mut state = ProxyState::new();
    for entry in keys() {
        let (schema, key) = entry.split_once('|').unwrap();
        if super::gio::setting(&["writable", schema, key])? != "true" {
            bail!("GNOME 系统代理设置不可写");
        }
        state.insert(
            entry.into(),
            Some(ProxyValue::Text(super::gio::setting(&[
                "get", schema, key,
            ])?)),
        );
    }
    Ok(state)
}

pub fn desired(port: u16) -> ProxyState {
    if super::kde::active() {
        return super::kde::desired(port);
    }
    let values = [
        "'manual'".into(),
        "'127.0.0.1'".into(),
        port.to_string(),
        "'127.0.0.1'".into(),
        port.to_string(),
        "'127.0.0.1'".into(),
        port.to_string(),
        "['localhost', '127.0.0.0/8', '::1']".into(),
        "false".into(),
    ];
    keys()
        .into_iter()
        .zip(values)
        .map(|(key, value)| (key.into(), Some(ProxyValue::Text(value))))
        .collect()
}

// Older GNOME journals did not own SOCKS. Restore exactly their seven keys,
// leaving the previously unmanaged SOCKS settings alone.
pub(super) fn owns_legacy(current: &ProxyState, owned: &ProxyState) -> bool {
    current.len() == keys().len()
        && owned.len() == keys().len() - 2
        && keys().iter().all(|key| current.contains_key(*key))
        && keys()
            .into_iter()
            .filter(|key| !key.starts_with("org.gnome.system.proxy.socks|"))
            .all(|key| {
                owned.contains_key(key)
                    && (super::auxiliary_key(key) || current.get(key) == owned.get(key))
            })
}

pub fn write(state: &ProxyState) -> Result<()> {
    if state.keys().any(|k| k.starts_with("kde|")) {
        return super::kde::write(state);
    }
    // Apply the mode last, after host/port are configured.
    for (entry, value) in state
        .iter()
        .filter(|(key, _)| !key.ends_with("|mode"))
        .chain(state.iter().filter(|(key, _)| key.ends_with("|mode")))
    {
        let (schema, key) = entry.split_once('|').context("无效代理恢复记录")?;
        let Some(ProxyValue::Text(value)) = value else {
            bail!("无效 GNOME 代理值");
        };
        super::gio::setting(&["set", schema, key, value])?;
    }
    super::gio::sync();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosmic_desktop_is_distinct_from_pop_gnome() {
        assert!(cosmic_desktop("COSMIC"));
        assert!(cosmic_desktop("pop:cosmic"));
        assert!(!cosmic_desktop("pop:GNOME"));
        assert!(!cosmic_desktop(""));
    }

    #[test]
    fn legacy_gnome_ownership_ignores_only_previously_unmanaged_socks() {
        let current: ProxyState = keys()
            .into_iter()
            .map(|key| (key.into(), Some(ProxyValue::Text("original".into()))))
            .collect();
        let mut legacy = current.clone();
        legacy.retain(|key, _| !key.starts_with("org.gnome.system.proxy.socks|"));
        assert!(owns_legacy(&current, &legacy));
        let mut changed_socks = current.clone();
        changed_socks.insert(
            "org.gnome.system.proxy.socks|port".into(),
            Some(ProxyValue::Text("7896".into())),
        );
        assert!(owns_legacy(&changed_socks, &legacy));
        changed_socks.insert(
            "org.gnome.system.proxy|ignore-hosts".into(),
            Some(ProxyValue::Text("['later.example']".into())),
        );
        assert!(owns_legacy(&changed_socks, &legacy));
        legacy.insert(
            "org.gnome.system.proxy.http|port".into(),
            Some(ProxyValue::Text("external-change".into())),
        );
        assert!(!owns_legacy(&current, &legacy));
        legacy.remove("org.gnome.system.proxy|mode");
        assert!(!owns_legacy(&current, &legacy));
        assert!(!owns_legacy(&current, &ProxyState::new()));
    }
}
