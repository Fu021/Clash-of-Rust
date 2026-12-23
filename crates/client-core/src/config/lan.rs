//! Sharing the proxy with devices on the same Wi-Fi, hotspot or wired network.
//!
//! mihomo's `allow-lan` also opens a SOCKS UDP socket that checks neither the
//! credentials nor the source address. Sharing therefore uses its own TCP-only
//! listener and leaves the local mixed port bound to loopback.
use super::{Mapping, Settings, Value};
use anyhow::{Context, Result, ensure};
use std::net::{IpAddr, Ipv4Addr, TcpListener};

pub const LISTENER: &str = "cor-lan";
pub const DEFAULT_PORT: u16 = 7898;
pub const DEFAULT_USERNAME: &str = "cor";
const PORT_RANGE: &str = "局域网共享端口应为 1024–65535";
/// Applies to listeners without their own users: the loopback ones and
/// sharing with the password turned off.
const ALLOWED_SOURCES: [&str; 6] = [
    "127.0.0.0/8",
    "::1/128",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "169.254.0.0/16",
];
// 32 characters, without the easily confused l, o, 0 and 1.
const PASSWORD_ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

pub(super) fn random_password() -> String {
    let id = uuid::Uuid::new_v4();
    let bytes = id.as_bytes();
    // Bytes 6 and 8 carry the fixed UUID version and variant bits.
    bytes[..6]
        .iter()
        .chain(&bytes[10..])
        .map(|byte| char::from(PASSWORD_ALPHABET[usize::from(byte % 32)]))
        .collect()
}

pub fn validate_credentials(username: &str, password: &str) -> Result<()> {
    let printable = |text: &str| text.bytes().all(|byte| byte.is_ascii_graphic());
    ensure!(
        (1..=64).contains(&username.len()) && printable(username) && !username.contains(':'),
        "局域网共享用户名应为 1–64 个英文字母、数字或符号，不能包含冒号和空格"
    );
    ensure!(
        (6..=64).contains(&password.len()) && printable(password),
        "局域网共享密码应为 6–64 个英文字母、数字或符号，不能包含空格"
    );
    Ok(())
}

fn listener(port: u16, user: Option<(&str, &str)>) -> Result<Value> {
    let mut listener = serde_json::json!({
        "name": LISTENER,
        "type": "mixed",
        "listen": "0.0.0.0",
        "port": port,
        "udp": false,
    });
    if let Some((username, password)) = user {
        listener["users"] = serde_json::json!([{"username": username, "password": password}]);
    }
    Ok(yaml_serde::to_value(listener)?)
}

pub(super) fn restrict_sources(map: &mut Mapping) -> Result<()> {
    map.insert(
        "lan-allowed-ips".into(),
        yaml_serde::to_value(ALLOWED_SOURCES)?,
    );
    Ok(())
}

pub(super) fn apply(map: &mut Mapping, settings: &Settings) -> Result<()> {
    restrict_sources(map)?;
    if !settings.lan_sharing_active() {
        return Ok(());
    }
    let user = settings.lan_password_required.then_some((
        settings.lan_username.as_str(),
        settings.lan_password.as_str(),
    ));
    let listener = listener(settings.lan_port, user)?;
    map.entry("listeners".into())
        .or_insert(Value::Sequence(Vec::new()))
        .as_sequence_mut()
        .context("监听器必须是列表")?
        .push(listener);
    Ok(())
}

/// Rebuild the sharing listener from checked fields so that a privileged core
/// never receives other options supplied by its unprivileged client.
pub(super) fn privileged(value: &Value) -> Option<Value> {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    if text("name") != Some(LISTENER)
        || text("type") != Some("mixed")
        || text("listen") != Some("0.0.0.0")
        || value.get("udp").and_then(Value::as_bool) != Some(false)
    {
        return None;
    }
    let port = u16::try_from(value.get("port")?.as_u64()?)
        .ok()
        .filter(|port| *port >= 1024)?;
    let user = match value.get("users") {
        None => None,
        Some(users) => {
            let [user] = users.as_sequence()?.as_slice() else {
                return None;
            };
            let username = user.get("username")?.as_str()?;
            let password = user.get("password")?.as_str()?;
            validate_credentials(username, password).ok()?;
            Some((username, password))
        }
    };
    listener(port, user).ok()
}

impl Settings {
    /// Protection pins the route for this device only, so sharing pauses.
    pub fn lan_sharing_active(&self) -> bool {
        self.lan_sharing && self.claude_protection.is_none()
    }

    /// Turning sharing on must not fail because another setting took its port.
    pub fn set_lan_sharing(&mut self, enabled: bool) {
        self.lan_sharing = enabled;
        while enabled && (self.lan_port_conflicts() || self.lan_port == self.direct_download_port) {
            self.lan_port = if self.lan_port < 1024 || self.lan_port == u16::MAX {
                DEFAULT_PORT
            } else {
                self.lan_port + 1
            };
        }
        self.normalize();
    }

    fn lan_port_conflicts(&self) -> bool {
        self.lan_port < 1024 || [self.mixed_port, self.controller_port].contains(&self.lan_port)
    }

    pub(super) fn normalize_lan(&mut self) {
        if self.lan_username.trim().is_empty() {
            self.lan_username = DEFAULT_USERNAME.into();
        }
        if self.lan_sharing && self.lan_password_required && self.lan_password.is_empty() {
            self.lan_password = random_password();
        }
    }

    pub(super) fn validate_lan(&self) -> Result<()> {
        if !self.lan_sharing {
            return Ok(());
        }
        ensure!(self.lan_port >= 1024, PORT_RANGE);
        ensure!(
            !self.lan_port_conflicts(),
            "局域网共享端口不能与混合端口或内部端口相同"
        );
        if self.lan_password_required {
            validate_credentials(&self.lan_username, &self.lan_password)?;
        }
        Ok(())
    }

    /// Settings with the port and credentials typed by the user. Unlike turning
    /// sharing on, this never replaces an empty password with a random one.
    pub fn with_lan_details(&self, port: &str, username: &str, password: &str) -> Result<Self> {
        let mut next = self.clone();
        next.lan_port = port
            .trim()
            .parse()
            .ok()
            .filter(|port| *port >= 1024)
            .context(PORT_RANGE)?;
        if next.lan_password_required {
            validate_credentials(username, password)?;
            next.lan_username = username.into();
            next.lan_password = password.into();
        }
        next.validate()?;
        Ok(next)
    }

    pub fn lan_details_changed(&self, port: &str, username: &str, password: &str) -> bool {
        port.trim().parse() != Ok(self.lan_port)
            || self.lan_password_required
                && (username != self.lan_username || password != self.lan_password)
    }

    /// The core only logs a named listener that cannot bind, so check a newly
    /// chosen port before saving it.
    pub fn check_lan_port(&self, next: &Self) -> Result<()> {
        if next.lan_sharing && !(self.lan_sharing && self.lan_port == next.lan_port) {
            TcpListener::bind((Ipv4Addr::UNSPECIFIED, next.lan_port))
                .with_context(|| format!("端口 {} 已被占用，设置未改变", next.lan_port))?;
        }
        Ok(())
    }
}

/// Whether other devices can reach this interface address. Skips VPN, container
/// and cellular interfaces, whose private addresses are useless to them.
pub fn reachable(interface: &str, address: IpAddr) -> bool {
    const SKIPPED: &[&str] = &[
        "tun",
        "tap",
        "utun",
        "wg",
        "ppp",
        "ipsec",
        "docker",
        "br-",
        "veth",
        "virbr",
        "vmnet",
        "vboxnet",
        "rmnet",
        "ccmni",
        "pdp",
        "v4-",
        "clat",
        "dummy",
        "meta",
        "vethernet",
        "tailscale",
        "vmware",
        "virtualbox",
        "mihomo",
        "clash",
        "wintun",
        "wireguard",
    ];
    let interface = interface.to_ascii_lowercase();
    matches!(address, IpAddr::V4(ip) if ip.is_private())
        && !SKIPPED.iter().any(|prefix| interface.starts_with(prefix))
}

pub fn sort_addresses(mut addresses: Vec<IpAddr>) -> Vec<IpAddr> {
    // Home routers and hotspots mostly use 192.168.0.0/16.
    addresses.sort_by_key(|ip| (!ip.to_string().starts_with("192.168."), *ip));
    addresses.dedup();
    addresses
}

#[cfg(unix)]
pub fn addresses() -> Vec<IpAddr> {
    use std::{ffi::CStr, ptr};
    let mut head = ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Vec::new();
    }
    let mut addresses = Vec::new();
    let mut cursor = head;
    while !cursor.is_null() {
        let entry = unsafe { &*cursor };
        cursor = entry.ifa_next;
        if entry.ifa_addr.is_null()
            || entry.ifa_flags & libc::IFF_UP as libc::c_uint == 0
            // Only the union arm selected by the reported family is read.
            || i32::from(unsafe { (*entry.ifa_addr).sa_family }) != libc::AF_INET
        {
            continue;
        }
        let socket: libc::sockaddr_in = unsafe { ptr::read_unaligned(entry.ifa_addr.cast()) };
        let address = IpAddr::from(socket.sin_addr.s_addr.to_ne_bytes());
        let name = unsafe { CStr::from_ptr(entry.ifa_name) }.to_string_lossy();
        if reachable(&name, address) {
            addresses.push(address);
        }
    }
    unsafe { libc::freeifaddrs(head) };
    sort_addresses(addresses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::runtime_config;

    fn runtime(settings: &Settings) -> Value {
        let raw = "proxies: []\nallow-lan: true\nauthentication: ['a:b']\n\
                   skip-auth-prefixes: [0.0.0.0/0]\nlan-allowed-ips: [0.0.0.0/0]\n\
                   lan-disallowed-ips: [127.0.0.1/32]\n\
                   listeners: [{name: cor-lan, type: mixed, listen: 0.0.0.0, port: 9999}]\n";
        yaml_serde::from_str(&runtime_config(raw, settings).unwrap()).unwrap()
    }

    fn shared() -> Settings {
        let mut settings = Settings::default();
        settings.set_lan_sharing(true);
        settings
    }

    #[test]
    fn sharing_is_off_by_default_and_never_enabled_by_a_subscription() {
        let settings = Settings::default();
        assert!(!settings.lan_sharing && settings.lan_password_required);
        assert!(settings.lan_password.is_empty());
        let config = runtime(&settings);
        assert!(config["listeners"].is_null());
        for sharing in [false, true] {
            let mut settings = settings.clone();
            settings.set_lan_sharing(sharing);
            let config = runtime(&settings);
            assert_eq!(config["allow-lan"], false);
            assert_eq!(config["bind-address"], "127.0.0.1");
            for key in ["authentication", "skip-auth-prefixes", "lan-disallowed-ips"] {
                assert!(config[key].is_null(), "{key}");
            }
            assert_eq!(
                config["lan-allowed-ips"],
                yaml_serde::to_value(ALLOWED_SOURCES).unwrap()
            );
        }
    }

    #[test]
    fn sharing_adds_one_password_protected_tcp_listener() {
        let mut settings = shared();
        assert_eq!(settings.lan_password.len(), 12);
        assert_ne!(settings.lan_password, shared().lan_password);
        settings.direct_download_port = 42131;
        settings.validate().unwrap();
        let config = runtime(&settings);
        let listeners = config["listeners"].as_sequence().unwrap();
        assert_eq!(listeners.len(), 2);
        let lan = &listeners[1];
        assert_eq!(lan["name"], LISTENER);
        assert_eq!(lan["listen"], "0.0.0.0");
        assert_eq!(lan["port"].as_u64(), Some(u64::from(DEFAULT_PORT)));
        assert_eq!(lan["udp"], false);
        assert_eq!(lan["users"][0]["username"], DEFAULT_USERNAME);
        assert_eq!(lan["users"][0]["password"], settings.lan_password.as_str());

        settings.lan_password_required = false;
        assert!(runtime(&settings)["listeners"][1]["users"].is_null());
    }

    #[test]
    fn enabling_sharing_moves_off_ports_already_used_by_the_client() {
        let mut settings = Settings {
            mixed_port: DEFAULT_PORT,
            direct_download_port: DEFAULT_PORT + 1,
            ..Settings::default()
        };
        settings.set_lan_sharing(true);
        assert_eq!(settings.lan_port, DEFAULT_PORT + 2);
        settings.validate().unwrap();
        settings.lan_port = settings.mixed_port;
        assert!(settings.validate().is_err());
        settings.lan_port = 80;
        assert!(settings.validate().is_err());
        settings.lan_sharing = false;
        settings.validate().unwrap();
    }

    #[test]
    fn credentials_reject_values_that_proxy_clients_cannot_send() {
        for (username, password) in [
            ("", "secret1"),
            ("a:b", "secret1"),
            ("a b", "secret1"),
            ("cor", "short"),
            ("cor", "with space"),
            ("cor", "中文密码密码"),
        ] {
            assert!(validate_credentials(username, password).is_err());
        }
        validate_credentials("cor", "p:a#s'w\"d").unwrap();
    }

    #[test]
    fn occupied_ports_are_reported_unless_the_running_core_owns_them() {
        let occupied = TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let mut current = shared();
        current.lan_port = occupied.local_addr().unwrap().port();
        assert!(Settings::default().check_lan_port(&current).is_err());
        assert!(shared().check_lan_port(&current).is_err());
        current.check_lan_port(&current).unwrap();
        current.check_lan_port(&Settings::default()).unwrap();
    }

    #[test]
    fn typed_details_are_checked_without_being_replaced() {
        let settings = shared();
        let password = settings.lan_password.clone();
        assert!(!settings.lan_details_changed(" 7898 ", "cor", &password));
        assert!(settings.lan_details_changed("", "cor", &password));
        let next = settings.with_lan_details("8000", "me", "secret1").unwrap();
        assert_eq!(
            (next.lan_port, &*next.lan_username, &*next.lan_password),
            (8000, "me", "secret1")
        );
        for (port, username, password) in [
            ("", "me", "secret1"),
            ("80", "me", "secret1"),
            ("7897", "me", "secret1"),
            ("8000", "", "secret1"),
            ("8000", "me", ""),
        ] {
            assert!(settings.with_lan_details(port, username, password).is_err());
        }
        let mut open = settings;
        open.lan_password_required = false;
        // Hidden credential fields neither block nor change an open share.
        let next = open.with_lan_details("8000", "", "").unwrap();
        assert_eq!(next.lan_password, password);
        assert!(!open.lan_details_changed("7898", "", ""));
    }

    #[test]
    fn privileged_core_rebuilds_only_the_sharing_listener() {
        let settings = shared();
        let mut value = runtime(&settings)["listeners"][0].clone();
        let expected = value.clone();
        value["proxy"] = "DIRECT".into();
        value["certificate"] = "/etc/shadow".into();
        assert_eq!(privileged(&value), Some(expected.clone()));
        for (key, bad) in [
            ("name", "other"),
            ("type", "tun"),
            ("listen", "::"),
            ("udp", "false"),
            ("port", "7898"),
            ("users", "[]"),
        ] {
            let mut value = expected.clone();
            value[key] = bad.into();
            assert_eq!(privileged(&value), None, "{key}");
        }
        for (key, bad) in [
            ("port", "80"),
            ("port", "70000"),
            ("udp", "true"),
            ("users", "[]"),
        ] {
            let mut value = expected.clone();
            value[key] = yaml_serde::from_str(bad).unwrap();
            assert_eq!(privileged(&value), None, "{key}: {bad}");
        }
        let mut open = expected;
        open.as_mapping_mut().unwrap().remove("users");
        assert_eq!(privileged(&open), Some(open.clone()));
    }

    #[test]
    fn only_addresses_that_other_devices_can_use_are_offered() {
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        for (name, address) in [
            ("wlan0", "192.168.1.5"),
            ("ap0", "192.168.43.1"),
            ("swlan0", "10.42.0.1"),
            ("bridge100", "192.168.2.1"),
        ] {
            assert!(reachable(name, ip(address)), "{name}");
        }
        for (name, address) in [
            ("tun0", "172.19.0.1"),
            ("rmnet_data0", "10.11.12.13"),
            ("docker0", "172.17.0.1"),
            ("wlan0", "203.0.113.4"),
            ("wlan0", "169.254.3.4"),
            ("lo", "127.0.0.1"),
            ("wlan0", "2001:db8::1"),
        ] {
            assert!(!reachable(name, ip(address)), "{name} {address}");
        }
        assert_eq!(
            sort_addresses(vec![ip("10.0.0.2"), ip("192.168.43.1"), ip("10.0.0.2")]),
            vec![ip("192.168.43.1"), ip("10.0.0.2")]
        );
    }
}
