use anyhow::{Context, Result, bail, ensure};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
};
use yaml_serde::{Mapping, Value};

mod direct;
mod dns;
mod wechat;
pub use dns::{DEFAULT_DNS_NAMESERVERS, DEFAULT_FAKE_IP_EXCLUSIONS};
pub mod documents;
pub mod ingress;
pub mod lan;
mod locale;
pub mod overrides;
pub mod preview;
pub mod source_view;

pub use locale::{Language, LanguagePreference};
pub mod appearance;
mod ports;
#[cfg(feature = "theme-packs")]
pub mod theme_pack;
pub use ports::reserve_controller;
mod profile;
mod tun;
pub use profile::Profile;

pub const YAML_INDENT: &str = "    ";

pub const SUBSCRIPTION_RULES: [&str; 5] = [
    "GEOSITE,category-ads-all,REJECT",
    "GEOSITE,Private,DIRECT",
    "GEOIP,Private,DIRECT,no-resolve",
    "GEOSITE,CN,DIRECT",
    "GEOIP,CN,DIRECT,no-resolve",
];

/// Settings exposed by `cor config get`, excluding the controller port that
/// the runtime reserves itself.
pub const READABLE_SETTINGS: &[&str] = &[
    "mixed_port",
    "lan_sharing",
    "lan_proxy_when_off",
    "lan_port",
    "lan_password_required",
    "lan_username",
    "lan_password",
    "tailscale",
    "direct_download_port",
    "secret",
    "dark",
    "theme_mode",
    "appearance_style",
    "theme_pack_disabled",
    "language",
    "accent_color",
    "text_scale",
    "hardware_acceleration",
    "core_engine",
    "tray_speed",
    "update_prereleases",
    "update_check_interval_minutes",
    "mihomo_update_interval_minutes",
    "oxidepath_update_interval_minutes",
    "dns_override",
    "fake_ip",
    "fake_ip_exclusions",
    "fake_ip_disabled_defaults",
    "ipv6",
    "udp",
    "claude_protection",
    "delay_interval_minutes",
    "subscription_update_interval_minutes",
    "active_profile",
    "run_mode",
    "proxy_mode",
    "proxy_off_direct",
    "node_sort",
    "proxy_groups_paginated",
    "profiles_paginated",
    "tui_node_sort",
    "rule_overrides",
    "global_override_enabled",
    "rule_profiles",
    "application_rules",
];

/// Settings accepted by `cor config set`; lifecycle settings use dedicated
/// commands so their validation and rollback cannot be bypassed.
pub const MUTABLE_SETTINGS: &[&str] = &[
    "mixed_port",
    "lan_sharing",
    "lan_proxy_when_off",
    "lan_port",
    "lan_password_required",
    "lan_username",
    "lan_password",
    "secret",
    "dark",
    "theme_mode",
    "appearance_style",
    "theme_pack_disabled",
    "language",
    "accent_color",
    "text_scale",
    "hardware_acceleration",
    "core_engine",
    "tray_speed",
    "update_prereleases",
    "update_check_interval_minutes",
    "mihomo_update_interval_minutes",
    "oxidepath_update_interval_minutes",
    "dns_override",
    "fake_ip",
    "fake_ip_exclusions",
    "fake_ip_disabled_defaults",
    "ipv6",
    "udp",
    "delay_interval_minutes",
    "subscription_update_interval_minutes",
    "node_sort",
    "proxy_groups_paginated",
    "profiles_paginated",
    "tui_node_sort",
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleOverrides {
    pub enabled: [bool; 5],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccentColor {
    #[default]
    Teal,
    Blue,
    Purple,
    Rose,
    Amber,
    Slate,
}
impl AccentColor {
    pub const ALL: [Self; 6] = [
        Self::Teal,
        Self::Blue,
        Self::Purple,
        Self::Rose,
        Self::Amber,
        Self::Slate,
    ];
}
impl std::fmt::Display for ThemeMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::System => "跟随系统",
            Self::Light => "浅色",
            Self::Dark => "深色",
        })
    }
}

/// User-provided names that must receive real DNS answers while Fake-IP is on.
pub const FAKE_IP_EXCLUSION_LIMIT: usize = 64;

/// One app-owned exclusion may be supplied by both the user and DNS overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FakeIpExclusion<'a> {
    pub domain: &'a str,
    pub custom: bool,
    pub dns_override: bool,
}

/// Parse the settings field. Commas and line breaks separate entries; empty
/// entries are ignored so the field can be formatted freely.
pub fn parse_fake_ip_exclusions(text: &str) -> Result<Vec<String>> {
    let mut values: Vec<String> = Vec::new();
    for part in text.split([',', '\n']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        validate_fake_ip_exclusion(part)?;
        if !values.iter().any(|value| value.eq_ignore_ascii_case(part)) {
            values.push(part.to_owned());
        }
    }
    ensure!(
        values.len() <= FAKE_IP_EXCLUSION_LIMIT,
        "Fake-IP 排除项最多 {FAKE_IP_EXCLUSION_LIMIT} 个"
    );
    Ok(values)
}

fn validate_fake_ip_exclusion(value: &str) -> Result<()> {
    ensure!(value.chars().count() <= 253, "Fake-IP 排除项过长");
    ensure!(
        value
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '*')),
        "Fake-IP 排除项只能包含域名、通配符和 . - _ + *"
    );
    ensure!(
        !matches!(value, "*" | "+" | "+.") && !value.starts_with('.') && !value.ends_with('.'),
        "Fake-IP 排除项格式无效"
    );
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CoreEngine {
    #[default]
    Mihomo,
    Oxidepath,
}

impl CoreEngine {
    pub fn is_default(&self) -> bool {
        *self == Self::Mihomo
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mihomo => "mihomo",
            Self::Oxidepath => "oxidepath",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Mihomo => "mihomo",
            Self::Oxidepath => "Oxidepath",
        }
    }

    pub fn parse_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "mihomo" | "0" => Some(Self::Mihomo),
            "oxidepath" | "1" => Some(Self::Oxidepath),
            _ => None,
        }
    }
}

pub const OXIDEPATH_PREVIEW_FEATURE: &str = "oxidepath";

pub fn oxidepath_preview_enabled(settings: &Settings, root: Option<&Path>) -> bool {
    preview::enabled(settings, root, OXIDEPATH_PREVIEW_FEATURE)
}

pub fn effective_core_engine(settings: &Settings, root: Option<&Path>) -> CoreEngine {
    if settings.core_engine == CoreEngine::Oxidepath && oxidepath_preview_enabled(settings, root) {
        CoreEngine::Oxidepath
    } else {
        CoreEngine::Mihomo
    }
}

fn default_core_update_interval() -> u32 {
    60
}

fn is_default_core_update_interval(minutes: &u32) -> bool {
    *minutes == default_core_update_interval()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub controller_port: u16,
    pub mixed_port: u16,
    pub lan_sharing: bool,
    /// Keep proxy ports routed while host takeover is off when LAN sharing is
    /// enabled. Core routing mode and DNS are global, so the local port stays
    /// routed as well.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lan_proxy_when_off: bool,
    pub lan_port: u16,
    pub lan_password_required: bool,
    pub lan_username: String,
    pub lan_password: String,
    /// Used by the Android app, which has no room for a second VPN app.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tailscale: bool,
    pub direct_download_port: u16,
    pub secret: String,
    pub dark: bool,
    // None preserves the explicit theme of settings saved by older versions.
    pub theme_mode: Option<ThemeMode>,
    #[serde(skip_serializing_if = "appearance::Style::is_automatic")]
    pub appearance_style: appearance::Style,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub theme_pack_disabled: bool,
    pub language: LanguagePreference,
    pub accent_color: AccentColor,
    pub text_scale: u16,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hardware_acceleration: bool,
    #[serde(skip_serializing_if = "CoreEngine::is_default")]
    pub core_engine: CoreEngine,
    pub tray_speed: bool,
    pub update_prereleases: bool,
    pub update_check_interval_minutes: u32,
    #[serde(
        default = "default_core_update_interval",
        skip_serializing_if = "is_default_core_update_interval"
    )]
    pub mihomo_update_interval_minutes: u32,
    #[serde(
        default = "default_core_update_interval",
        skip_serializing_if = "is_default_core_update_interval"
    )]
    pub oxidepath_update_interval_minutes: u32,
    pub dns_override: bool,
    pub fake_ip: bool,
    pub fake_ip_exclusions: Vec<String>,
    pub fake_ip_disabled_defaults: Vec<String>,
    pub ipv6: bool,
    pub udp: bool,
    pub claude_protection: Option<std::sync::Arc<crate::claude_check::protection::Protection>>,
    pub delay_interval_minutes: u32,
    pub subscription_update_interval_minutes: u32,
    pub active_profile: Option<String>,
    pub run_mode: String,
    pub proxy_mode: crate::model::ProxyMode,
    /// Set when the desktop app turns the proxy off: apps that still use the
    /// local port then connect directly. Turning it off from the CLI leaves
    /// the port routing by `run_mode`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub proxy_off_direct: bool,
    pub node_sort: crate::proxy_order::NodeSort,
    pub proxy_groups_paginated: bool,
    pub profiles_paginated: bool,
    pub tui_node_sort: crate::proxy_order::NodeSort,
    pub rule_overrides: RuleOverrides,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub global_override_enabled: bool,
    pub rule_profiles:
        std::collections::BTreeMap<String, std::sync::Arc<crate::rule_manager::ProfileRules>>,
    pub application_rules:
        std::collections::BTreeMap<String, std::sync::Arc<Vec<crate::application_rules::Rule>>>,
}

impl Default for Settings {
    fn default() -> Self {
        #[derive(Deserialize)]
        struct Defaults {
            controller_port: u16,
            mixed_port: u16,
            dark: bool,
        }
        let defaults: Defaults = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../resources/settings-defaults.json"
        )))
        .expect("bundled settings defaults must be valid JSON");
        Self {
            controller_port: defaults.controller_port,
            mixed_port: defaults.mixed_port,
            lan_sharing: false,
            lan_proxy_when_off: false,
            lan_port: lan::DEFAULT_PORT,
            lan_password_required: true,
            lan_username: lan::DEFAULT_USERNAME.into(),
            lan_password: String::new(),
            tailscale: false,
            direct_download_port: 0,
            secret: uuid::Uuid::new_v4().to_string(),
            dark: defaults.dark,
            theme_mode: None,
            appearance_style: appearance::Style::Automatic,
            theme_pack_disabled: false,
            language: LanguagePreference::default(),
            accent_color: AccentColor::default(),
            text_scale: 100,
            hardware_acceleration: false,
            core_engine: CoreEngine::Mihomo,
            tray_speed: false,
            update_prereleases: false,
            update_check_interval_minutes: 60,
            mihomo_update_interval_minutes: default_core_update_interval(),
            oxidepath_update_interval_minutes: default_core_update_interval(),
            dns_override: true,
            fake_ip: true,
            fake_ip_exclusions: Vec::new(),
            fake_ip_disabled_defaults: Vec::new(),
            ipv6: true,
            udp: true,
            claude_protection: None,
            delay_interval_minutes: 5,
            subscription_update_interval_minutes: 60,
            active_profile: None,
            run_mode: "rule".into(),
            proxy_mode: crate::model::ProxyMode::Off,
            proxy_off_direct: false,
            node_sort: crate::proxy_order::NodeSort::default(),
            proxy_groups_paginated: false,
            profiles_paginated: false,
            tui_node_sort: crate::proxy_order::NodeSort::LatencyAscending,
            rule_overrides: RuleOverrides::default(),
            global_override_enabled: false,
            rule_profiles: Default::default(),
            application_rules: Default::default(),
        }
    }
}

impl Settings {
    pub fn presentation_change_only(&self, next: &Self) -> bool {
        let mut proposed = next.clone();
        proposed.dark = self.dark;
        proposed.theme_mode = self.theme_mode;
        proposed.appearance_style = self.appearance_style;
        proposed.theme_pack_disabled = self.theme_pack_disabled;
        proposed.language = self.language;
        proposed.accent_color = self.accent_color;
        proposed.text_scale = self.text_scale;
        proposed.hardware_acceleration = self.hardware_acceleration;
        proposed.tray_speed = self.tray_speed;
        proposed.node_sort = self.node_sort;
        proposed.proxy_groups_paginated = self.proxy_groups_paginated;
        proposed.profiles_paginated = self.profiles_paginated;
        proposed.tui_node_sort = self.tui_node_sort;
        *self == proposed
    }

    pub fn require_settings_change(&self, next: &Self) -> Result<()> {
        if self.claude_protection.is_some() && !self.presentation_change_only(next) {
            self.require_mutable()?;
        }
        Ok(())
    }

    pub fn require_mutable(&self) -> Result<()> {
        ensure!(
            self.claude_protection.is_none(),
            crate::protection::READ_ONLY_NOTICE
        );
        Ok(())
    }

    /// Whether LAN sharing keeps proxy ports routed while host takeover is off.
    /// Because core routing mode and DNS are global, the local mixed port stays
    /// routed as well.
    pub fn lan_keeps_proxy(&self) -> bool {
        self.lan_sharing && self.lan_proxy_when_off && self.claude_protection.is_none()
    }

    /// Whether everything entering the running core bypasses the proxy nodes.
    pub fn routes_direct(&self) -> bool {
        self.proxy_off_direct
            && self.proxy_mode == crate::model::ProxyMode::Off
            && self.claude_protection.is_none()
            && !self.lan_keeps_proxy()
    }

    /// Protection pins every connection to its own node, so Tailscale pauses.
    pub fn tailscale_active(&self) -> bool {
        self.tailscale && self.claude_protection.is_none()
    }

    /// The mode the core runs in. `run_mode` stays the user's choice and comes
    /// back when the system proxy or TUN is turned on again.
    pub fn core_mode(&self) -> &str {
        if self.routes_direct() {
            "direct"
        } else {
            &self.run_mode
        }
    }

    pub fn download_ports(&self) -> crate::network::DownloadPorts {
        crate::network::DownloadPorts {
            mixed: self.mixed_port,
            direct: if self.claude_protection.is_none() {
                self.direct_download_port
            } else {
                0
            },
        }
    }

    /// DNS overrides own the Fake-IP switch. Turning the override off also
    /// turns Fake-IP off so a later override cannot silently restore it.
    pub fn fake_ip_enabled(&self) -> bool {
        self.dns_override && self.fake_ip
    }

    /// The UI and runtime use the same effective app-owned list. Subscription
    /// filters remain in the original profile and are merged separately.
    pub fn fake_ip_exclusion_entries(&self) -> Vec<FakeIpExclusion<'_>> {
        let mut entries: Vec<_> = self
            .fake_ip_exclusions
            .iter()
            .map(|domain| FakeIpExclusion {
                domain: domain.as_str(),
                custom: true,
                dns_override: false,
            })
            .collect();
        for domain in DEFAULT_FAKE_IP_EXCLUSIONS {
            if self
                .fake_ip_disabled_defaults
                .iter()
                .any(|value| value.eq_ignore_ascii_case(domain))
            {
                continue;
            }
            if let Some(entry) = entries
                .iter_mut()
                .find(|entry| entry.domain.eq_ignore_ascii_case(domain))
            {
                entry.dns_override = true;
            } else {
                entries.push(FakeIpExclusion {
                    domain,
                    custom: false,
                    dns_override: true,
                });
            }
        }
        entries
    }

    pub fn add_fake_ip_exclusions(&mut self, values: &[String]) -> Result<()> {
        ensure!(self.dns_override, "请先开启 DNS 覆盖");
        let entries = self.fake_ip_exclusion_entries();
        let mut merged = self.fake_ip_exclusions.clone();
        for value in values {
            validate_fake_ip_exclusion(value)?;
            if !entries
                .iter()
                .any(|entry| entry.domain.eq_ignore_ascii_case(value))
                && !merged.iter().any(|item| item.eq_ignore_ascii_case(value))
            {
                merged.push(value.clone());
            }
        }
        ensure!(
            merged.len() > self.fake_ip_exclusions.len(),
            "这些排除项已存在"
        );
        ensure!(
            merged.len() <= FAKE_IP_EXCLUSION_LIMIT,
            "Fake-IP 自定义排除项最多 {FAKE_IP_EXCLUSION_LIMIT} 个"
        );
        self.fake_ip_exclusions = merged;
        Ok(())
    }

    pub fn remove_fake_ip_exclusion(&mut self, domain: &str) -> Result<()> {
        ensure!(self.dns_override, "请先开启 DNS 覆盖");
        ensure!(
            self.fake_ip_exclusion_entries()
                .iter()
                .any(|entry| entry.domain.eq_ignore_ascii_case(domain)),
            "未找到排除项，请刷新后重试"
        );
        self.fake_ip_exclusions
            .retain(|value| !value.eq_ignore_ascii_case(domain));
        if let Some(default) = DEFAULT_FAKE_IP_EXCLUSIONS
            .iter()
            .find(|value| value.eq_ignore_ascii_case(domain))
            && !self
                .fake_ip_disabled_defaults
                .iter()
                .any(|value| value.eq_ignore_ascii_case(domain))
        {
            self.fake_ip_disabled_defaults.push((*default).to_owned());
        }
        Ok(())
    }

    pub fn restore_fake_ip_defaults(&mut self) -> Result<()> {
        ensure!(self.dns_override, "请先开启 DNS 覆盖");
        self.fake_ip_disabled_defaults.clear();
        Ok(())
    }

    /// Normalize dependent preferences loaded from older settings files.
    /// Serialize every readable setting including fields omitted from disk when default.
    pub fn to_readable_value(&self) -> serde_json::Result<serde_json::Value> {
        let mut value = serde_json::to_value(self)?;
        let object = value.as_object_mut().expect("settings object");
        object.remove("controller_port");
        object
            .entry("appearance_style")
            .or_insert(serde_json::to_value(self.appearance_style)?);
        object
            .entry("theme_pack_disabled")
            .or_insert(serde_json::Value::Bool(self.theme_pack_disabled));
        object
            .entry("hardware_acceleration")
            .or_insert(serde_json::Value::Bool(self.hardware_acceleration));
        object
            .entry("core_engine")
            .or_insert(serde_json::to_value(self.core_engine)?);
        object
            .entry("mihomo_update_interval_minutes")
            .or_insert(serde_json::Value::from(self.mihomo_update_interval_minutes));
        object
            .entry("oxidepath_update_interval_minutes")
            .or_insert(serde_json::Value::from(
                self.oxidepath_update_interval_minutes,
            ));
        object
            .entry("lan_proxy_when_off")
            .or_insert(serde_json::Value::Bool(self.lan_proxy_when_off));
        object
            .entry("proxy_off_direct")
            .or_insert(serde_json::Value::Bool(self.proxy_off_direct));
        object
            .entry("global_override_enabled")
            .or_insert(serde_json::Value::Bool(self.global_override_enabled));
        object
            .entry("tailscale")
            .or_insert(serde_json::Value::Bool(self.tailscale));
        Ok(value)
    }

    pub fn normalize(&mut self) {
        self.normalize_lan();
        if !self.dns_override {
            self.fake_ip = false;
        }
        for values in [
            &mut self.fake_ip_exclusions,
            &mut self.fake_ip_disabled_defaults,
        ] {
            let mut seen = Vec::new();
            values.retain(|value| {
                let value = value.trim();
                if value.is_empty() {
                    return false;
                }
                let key = value.to_lowercase();
                if seen.contains(&key) {
                    return false;
                }
                seen.push(key);
                true
            });
            for value in values {
                *value = value.trim().to_owned();
            }
        }
        for value in &mut self.fake_ip_disabled_defaults {
            if let Some(default) = DEFAULT_FAKE_IP_EXCLUSIONS
                .iter()
                .find(|default| default.eq_ignore_ascii_case(value))
            {
                *value = (*default).to_owned();
            }
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.fake_ip_exclusions.len() > FAKE_IP_EXCLUSION_LIMIT {
            bail!("Fake-IP 排除项最多 {FAKE_IP_EXCLUSION_LIMIT} 个");
        }
        for value in &self.fake_ip_exclusions {
            validate_fake_ip_exclusion(value)?;
        }
        ensure!(
            self.fake_ip_disabled_defaults.len() <= DEFAULT_FAKE_IP_EXCLUSIONS.len()
                && self.fake_ip_disabled_defaults.iter().all(|value| {
                    DEFAULT_FAKE_IP_EXCLUSIONS
                        .iter()
                        .any(|default| default.eq_ignore_ascii_case(value))
                }),
            "只能移除 DNS 覆盖内置的 Fake-IP 排除项"
        );
        if !(80..=150).contains(&self.text_scale) {
            bail!("字号比例应为 80–150%");
        }
        if !matches!(self.run_mode.as_str(), "rule" | "global" | "direct") {
            bail!("运行模式无效");
        }
        if self.delay_interval_minutes > 1440 {
            bail!("定时测速间隔应为 0–1440 分钟，0 表示关闭");
        }
        ensure!(
            self.update_check_interval_minutes <= 10080,
            "更新检查间隔应为 0–10080 分钟，0 表示关闭"
        );
        ensure!(
            self.mihomo_update_interval_minutes <= 10080,
            "Mihomo 自动更新间隔应为 0–10080 分钟，0 表示关闭"
        );
        ensure!(
            self.oxidepath_update_interval_minutes <= 10080,
            "Oxidepath 自动更新间隔应为 0–10080 分钟，0 表示关闭"
        );
        ensure!(
            self.subscription_update_interval_minutes <= 10080,
            "订阅更新间隔应为 0–10080 分钟，0 表示关闭"
        );
        if self.controller_port == 0
            || self.mixed_port == 0
            || self.controller_port == self.mixed_port
        {
            bail!("控制端口与代理端口必须非零且不能相同");
        }
        self.validate_lan()?;
        if self.secret.is_empty() {
            bail!("控制接口密钥不能为空");
        }
        for (id, rules) in &self.rule_profiles {
            uuid::Uuid::parse_str(id).context("规则所属的订阅 ID 无效")?;
            rules.validate()?;
        }
        for (id, rules) in &self.application_rules {
            uuid::Uuid::parse_str(id).context("应用规则所属的订阅 ID 无效")?;
            crate::application_rules::validate(rules)?;
        }
        if let Some(protection) = &self.claude_protection {
            protection.validate()?;
            if self.active_profile.as_deref() != Some(&protection.profile_id) {
                bail!("Claude 保护的订阅与当前订阅不一致");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Store {
    pub root: PathBuf,
}

impl Store {
    pub fn default_root() -> Result<PathBuf> {
        Ok(
            if let Some(path) = std::env::var_os("CLASH_OF_RUST_DATA_DIR") {
                PathBuf::from(path)
            } else {
                ProjectDirs::from("org", "clash-of-rust", "ClashOfRust")
                    .context("无法确定应用数据目录")?
                    .data_local_dir()
                    .to_owned()
            },
        )
    }
    pub fn discover() -> Result<Self> {
        Self::at(Self::default_root()?)
    }
    pub fn at(root: PathBuf) -> Result<Self> {
        for name in ["profiles", "runtime"] {
            let directory = root.join(name);
            std::fs::create_dir_all(&directory)
                .with_context(|| format!("无法创建数据目录：{}", directory.display()))?;
        }
        Ok(Self { root })
    }
    pub fn load_settings(&self) -> Result<Settings> {
        match self.read_settings() {
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
            {
                let settings = Settings::default();
                self.save_settings(&settings)?;
                Ok(settings)
            }
            result => result,
        }
    }
    pub fn read_settings(&self) -> Result<Settings> {
        let path = self.root.join("settings.json");
        let bytes = std::fs::read(&path)
            .with_context(|| format!("无法读取设置文件：{}", path.display()))?;
        let mut settings: Settings = serde_json::from_slice(&bytes)
            .with_context(|| format!("设置文件格式错误：{}", path.display()))?;
        settings.normalize();
        settings.validate()?;
        Ok(settings)
    }
    pub fn instance_lock(&self) -> Result<std::fs::File> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join("instance.lock"))?;
        file.try_lock()
            .context("已有客户端使用这个数据目录，请关闭另一个实例")?;
        Ok(file)
    }
    pub fn protection_transition_lock(&self) -> Result<std::fs::File> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join("protection-transition.lock"))?;
        file.try_lock()
            .context("Claude 保护或登录自启动正在切换，请稍后重试")?;
        Ok(file)
    }
    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let mut settings = settings.clone();
        settings.normalize();
        settings.validate()?;
        atomic_write(
            &self.root.join("settings.json"),
            &serde_json::to_vec_pretty(&settings)?,
        )
    }
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        self.read_profiles(false)
    }
    pub fn migrate_profiles(&self) -> Result<Vec<Profile>> {
        self.read_profiles(true)
    }
    fn read_profiles(&self, persist_migration: bool) -> Result<Vec<Profile>> {
        let path = self.root.join("profiles.json");
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => {
                return Err(error).with_context(|| format!("无法读取订阅索引：{}", path.display()));
            }
        };
        let records: Vec<serde_json::Value> = serde_json::from_slice(&bytes)
            .with_context(|| format!("订阅索引格式错误：{}", path.display()))?;
        let migrate = records.iter().any(|record| record.get("builtin").is_none());
        let profiles: Vec<Profile> = records
            .into_iter()
            .map(|record| -> Result<Profile> {
                let legacy = record.get("builtin").is_none();
                let mut profile: Profile = serde_json::from_value(record)?;
                if legacy
                    && profile.name == profile::DEFAULT_NAME
                    && profile.source.is_empty()
                    && self
                        .profile_path(&profile.id)
                        .ok()
                        .and_then(|path| std::fs::read(path).ok())
                        .is_some_and(|raw| {
                            raw == include_bytes!("../../../../resources/default.yaml")
                        })
                {
                    profile.builtin = true;
                    profile.source = "default.yaml".into();
                }
                Ok(profile)
            })
            .collect::<Result<_>>()
            .with_context(|| format!("订阅索引格式错误：{}", path.display()))?;
        if persist_migration && migrate {
            self.save_profiles(&profiles)?;
        }
        Ok(profiles)
    }
    pub fn save_profiles(&self, profiles: &[Profile]) -> Result<()> {
        atomic_write(
            &self.root.join("profiles.json"),
            &serde_json::to_vec_pretty(profiles)?,
        )
    }
    pub fn profile_path(&self, id: &str) -> Result<PathBuf> {
        uuid::Uuid::parse_str(id).context("配置 ID 无效")?;
        Ok(self.root.join("profiles").join(format!("{id}.yaml")))
    }
    pub fn runtime(&self) -> PathBuf {
        self.root.join("runtime")
    }
    /// The ASN database shared with the core.
    pub fn networks(&self) -> PathBuf {
        self.runtime().join("ASN.mmdb")
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("无效文件路径")?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("无法创建文件目录：{}", parent.display()))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("无法创建保存临时文件：{}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)
        .with_context(|| format!("写入文件失败：{}", path.display()))?;
    file.as_file()
        .sync_all()
        .with_context(|| format!("同步文件失败：{}", path.display()))?;
    persist_file(file, path)
}

/// Keep atomic replacement and the original file on failure. Windows scanners
/// and readers can briefly deny rename/delete access to the destination.
pub fn persist_file(file: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    // Close our writer before rename, retaining ownership of the temporary path.
    let mut temporary = Some(file.into_temp_path());
    retry_file_operation(|| match temporary.take().unwrap().persist(path) {
        Ok(()) => Ok(()),
        Err(error) => {
            temporary = Some(error.path);
            Err(error.error)
        }
    })
    .with_context(|| format!("保存文件失败：{}", path.display()))
}

/// Transaction recovery must tolerate the same short-lived Windows locks as
/// atomic replacement. Never delete the original file as a rename workaround.
pub(crate) fn remove_file(path: &Path) -> std::io::Result<()> {
    retry_file_operation(|| std::fs::remove_file(path))
}

fn retry_file_operation<T>(
    mut operation: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    #[cfg(windows)]
    for attempt in 0..8 {
        match operation() {
            Err(error) if matches!(error.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(25 * (attempt + 1)));
            }
            result => return result,
        }
    }
    operation()
}

pub const PROFILE_LIMIT: usize = 10 * 1024 * 1024;
pub const RUNTIME_LIMIT: usize = 64 * 1024 * 1024;

/// Bounds allocation even if a file grows after its metadata was checked.
pub fn read_profile(path: &Path) -> Result<String> {
    read_config_text(path, PROFILE_LIMIT)
}

pub fn read_runtime_config(path: &Path) -> Result<String> {
    read_config_text(path, RUNTIME_LIMIT)
}

fn read_config_text(path: &Path, limit: usize) -> Result<String> {
    use std::io::Read;
    let size_error = || {
        if limit >= 1024 * 1024 {
            anyhow::anyhow!("配置超过 {} MiB 限制", limit / 1024 / 1024)
        } else {
            anyhow::anyhow!("配置超过 {} KiB 限制", limit / 1024)
        }
    };
    let file = std::fs::File::open(path)
        .with_context(|| format!("配置文件无法读取：{}", path.display()))?;
    if file.metadata()?.len() > limit as u64 {
        return Err(size_error());
    }
    let mut raw = String::new();
    file.take(limit as u64 + 1).read_to_string(&mut raw)?;
    if raw.len() > limit {
        return Err(size_error());
    }
    Ok(raw)
}

pub fn parse_profile(raw: &str) -> Result<Mapping> {
    if raw.len() > PROFILE_LIMIT {
        bail!("配置超过 10 MiB 限制");
    }
    let value: Value = yaml_serde::from_str(raw).context("YAML 配置格式错误")?;
    let Value::Mapping(map) = value else {
        bail!("订阅必须是 mihomo YAML 配置，而非节点链接或 Base64 文本");
    };
    if !map.contains_key(Value::from("proxies"))
        && !map.contains_key(Value::from("proxy-providers"))
    {
        bail!("配置中没有 proxies 或 proxy-providers");
    }
    Ok(map)
}

pub fn runtime_config(raw: &str, settings: &Settings) -> Result<String> {
    runtime_config_with_rules(raw, settings, None, false)
}

pub fn runtime_config_with_rules(
    raw: &str,
    settings: &Settings,
    rules: Option<&crate::rule_manager::ProfileRules>,
    builtin: bool,
) -> Result<String> {
    runtime_config_with_override(raw, settings, rules, builtin, None)
}

pub fn runtime_config_with_override(
    raw: &str,
    settings: &Settings,
    rules: Option<&crate::rule_manager::ProfileRules>,
    builtin: bool,
    global_override: Option<&overrides::GlobalOverride>,
) -> Result<String> {
    settings.validate()?;
    let mut map = parse_profile(raw)?;
    if let Some(rules) = rules {
        crate::rule_manager::apply(&mut map, rules, builtin)?;
    } else if !builtin {
        apply_rules(&mut map, &settings.rule_overrides)?;
    }
    if !builtin && let Some(global_override) = global_override {
        global_override.apply_base(&mut map)?;
    }
    ingress::subscription(&mut map);
    for key in ["port", "socks-port", "redir-port", "tproxy-port"] {
        map.insert(Value::from(key), Value::from(0));
    }
    map.insert(Value::from("mixed-port"), Value::from(settings.mixed_port));
    map.insert(
        Value::from("external-controller"),
        Value::from(format!("127.0.0.1:{}", settings.controller_port)),
    );
    map.insert(Value::from("secret"), Value::from(settings.secret.clone()));
    if settings.direct_download_port != 0 && settings.claude_protection.is_none() {
        if [settings.controller_port, settings.mixed_port].contains(&settings.direct_download_port)
        {
            bail!("直连下载端口不能与控制或代理端口相同");
        }
        map.insert(
            Value::from("listeners"),
            yaml_serde::to_value([serde_json::json!({
                "name": "cor-download-direct",
                "type": "mixed",
                "listen": "127.0.0.1",
                "port": settings.direct_download_port,
                "proxy": "DIRECT",
                "udp": false,
            })])?,
        );
    }
    lan::apply(&mut map, settings)?;
    map.insert(Value::from("allow-lan"), Value::from(false));
    map.insert(Value::from("bind-address"), Value::from("127.0.0.1"));
    map.insert(Value::from("mode"), Value::from(settings.core_mode()));
    map.insert(Value::from("log-level"), Value::from("info"));
    // Process discovery is not used by this client's connection view.
    map.insert(Value::from("find-process-mode"), Value::from("off"));
    map.insert(Value::from("tcp-concurrent"), Value::from(true));
    map.insert(Value::from("unified-delay"), Value::from(true));
    map.insert(Value::from("keep-alive-interval"), Value::from(30));
    map.insert(Value::from("ipv6"), Value::from(settings.ipv6));
    map.insert(
        Value::from("geodata-loader"),
        Value::from("memconservative"),
    );
    // Geo downloads are explicitly managed by the application. Even the core's
    // missing-file fallback must not attempt Internet downloads during startup.
    map.insert(Value::from("geo-auto-update"), Value::from(false));
    map.insert(Value::from("geox-url"), yaml_serde::from_str("geoip: http://127.0.0.1:1/offline\ngeosite: http://127.0.0.1:1/offline\nmmdb: http://127.0.0.1:1/offline\nasn: http://127.0.0.1:1/offline\n")?);
    let mut tun = match map.remove(Value::from("tun")) {
        Some(Value::Mapping(tun)) => tun,
        _ => Mapping::new(),
    };
    tun.insert(Value::from("enable"), Value::from(false));
    if builtin || !global_override.is_some_and(overrides::GlobalOverride::has_tun_stack) {
        tun.insert(Value::from("stack"), Value::from("mips"));
    }
    tun.insert(Value::from("auto-route"), Value::from(true));
    tun.insert(Value::from("auto-detect-interface"), Value::from(true));
    let dns_hijack = tun
        .entry(Value::from("dns-hijack"))
        .or_insert(yaml_serde::to_value(["any:53"])?);
    if let Value::Sequence(entries) = dns_hijack {
        for entry in entries {
            if let Some(address) = entry
                .as_str()
                .and_then(|value| value.parse::<IpAddr>().ok())
                && !address.is_unspecified()
            {
                *entry = Value::from(SocketAddr::new(address, 53).to_string());
            }
        }
    }
    map.insert(Value::from("tun"), Value::Mapping(tun));
    apply_sniffer(&mut map)?;
    if !builtin && let Some(global_override) = global_override {
        global_override.apply_sniffer(&mut map)?;
    }
    let managed_dns = dns::apply(&mut map, settings)?;
    if !builtin && let Some(global_override) = global_override {
        global_override.apply_dns(&mut map)?;
    }
    crate::claude_check::protection::apply(&mut map, settings)?;
    if managed_dns || settings.claude_protection.is_some() {
        // Run after protection as well: its macOS DNS overlay must not erase
        // compatibility exceptions or reinterpret a subscription whitelist.
        let mut exclusions: Vec<&str> = settings
            .fake_ip_exclusion_entries()
            .into_iter()
            .filter(|entry| settings.dns_override || entry.dns_override)
            .map(|entry| entry.domain)
            .collect();
        if cfg!(target_os = "macos")
            && settings
                .claude_protection
                .as_ref()
                .is_some_and(|protection| !protection.system_dns.is_empty())
        {
            exclusions.push("+.bash.ws");
        }
        wechat::apply(
            map["dns"].as_mapping_mut().context("DNS 配置缺失")?,
            &mut exclusions,
        );
        let split_exclusions: Vec<_> = settings
            .claude_protection
            .iter()
            .flat_map(|protection| &protection.split_dns)
            .filter(|resolver| {
                !crate::claude_check::protection::protected_dns_host(&resolver.domain)
            })
            .map(|resolver| format!("+.{}", resolver.domain))
            .collect();
        exclusions.extend(split_exclusions.iter().map(String::as_str));
        dns::fake_ip_exceptions(&mut map, &exclusions)?;
    }
    apply_udp(
        &mut map,
        settings.udp || settings.claude_protection.is_some(),
    )?;
    if settings.routes_direct() {
        direct::apply(&mut map)?;
    }
    Ok(yaml_serde::to_string(&map)?)
}

/// Learn unknown HTTP/SNI/QUIC hostnames without rewriting established destinations.
/// Keep subscription port/skip choices; protection applies its stricter policy later.
fn apply_sniffer(map: &mut Mapping) -> Result<()> {
    // Mutate in place: Mapping::remove uses swap removal. A new root key
    // between tun and dns otherwise changes their order on every regeneration.
    let sniffer = map
        .entry(Value::from("sniffer"))
        .or_insert(Value::Mapping(Mapping::new()));
    if sniffer.is_null() {
        *sniffer = Value::Mapping(Mapping::new());
    }
    let sniffer = sniffer
        .as_mapping_mut()
        .context("订阅 sniffer 必须是配置对象")?;
    for key in ["enable", "parse-pure-ip"] {
        sniffer.insert(Value::from(key), Value::from(true));
    }
    // A sniffed ECH outer name also changes rule matching in mihomo, even
    // with override-destination=false. Existing DNS hostnames stay authoritative.
    sniffer.insert(Value::from("force-dns-mapping"), Value::from(false));
    sniffer.insert(Value::from("force-domain"), Value::Sequence(vec![]));
    sniffer.insert(Value::from("override-destination"), Value::from(false));
    let protocols = sniffer
        .entry(Value::from("sniff"))
        .or_insert(Value::Mapping(Mapping::new()));
    if protocols.is_null() {
        *protocols = Value::Mapping(Mapping::new());
    }
    let protocols = protocols
        .as_mapping_mut()
        .context("订阅 sniff 必须是配置对象")?;
    for (protocol, ports) in [
        ("HTTP", "[80, 8080-8880]"),
        ("TLS", "[443, 8443]"),
        ("QUIC", "[443, 8443]"),
    ] {
        let options = protocols
            .entry(Value::from(protocol))
            .or_insert(Value::Mapping(Mapping::new()));
        if options.is_null() {
            *options = Value::Mapping(Mapping::new());
        }
        let options = options
            .as_mapping_mut()
            .context("订阅嗅探协议必须是配置对象")?;
        options
            .entry(Value::from("ports"))
            .or_insert(yaml_serde::from_str(ports)?);
        options.insert(Value::from("override-destination"), Value::from(false));
    }
    Ok(())
}

fn apply_udp(map: &mut Mapping, enabled: bool) -> Result<()> {
    if let Some(proxies) = map
        .get_mut(Value::from("proxies"))
        .and_then(Value::as_sequence_mut)
    {
        for proxy in proxies.iter_mut().filter_map(Value::as_mapping_mut) {
            proxy.insert(Value::from("udp"), Value::from(enabled));
        }
    }
    if let Some(groups) = map
        .get_mut(Value::from("proxy-groups"))
        .and_then(Value::as_sequence_mut)
    {
        for group in groups.iter_mut().filter_map(Value::as_mapping_mut) {
            group.insert(Value::from("disable-udp"), Value::from(!enabled));
        }
    }
    if let Some(providers) = map
        .get_mut(Value::from("proxy-providers"))
        .and_then(Value::as_mapping_mut)
    {
        for provider in providers.values_mut().filter_map(Value::as_mapping_mut) {
            let overrides = provider
                .entry(Value::from("override"))
                .or_insert(Value::Mapping(Mapping::new()));
            if overrides.is_null() {
                *overrides = Value::Mapping(Mapping::new());
            }
            let overrides = overrides
                .as_mapping_mut()
                .context("代理集合 override 必须是配置对象")?;
            overrides.insert(Value::from("udp"), Value::from(enabled));
            // Expressions run after fixed provider overrides. Keep the user's
            // transforms, but make the client preference authoritative even
            // after a provider refresh or a conflicting '.udp = false'.
            if let Some(expressions) = overrides.get_mut(Value::from("override-expr"))
                && !expressions.is_null()
            {
                let expressions = expressions
                    .as_sequence_mut()
                    .context("代理集合 override-expr 必须是列表")?;
                let expression = Value::from(format!(".udp = {enabled}"));
                if expressions.last() != Some(&expression) {
                    expressions.push(expression);
                }
            }
        }
    }
    Ok(())
}

fn apply_rules(map: &mut Mapping, overrides: &RuleOverrides) -> Result<()> {
    if !overrides.enabled.iter().any(|enabled| *enabled) {
        return Ok(());
    }
    let previous = match map.remove(Value::from("rules")) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Sequence(rules)) => rules,
        _ => bail!("订阅 rules 必须是规则列表"),
    };
    let same_rule = |a: &str, b: &str| {
        let mut a = a.split(',').map(str::trim);
        let mut b = b.split(',').map(str::trim);
        loop {
            match (a.next(), b.next()) {
                (None, None) => break true,
                (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => {}
                _ => break false,
            }
        }
    };
    let mut rules = Vec::with_capacity(previous.len() + SUBSCRIPTION_RULES.len());
    for (index, rule) in SUBSCRIPTION_RULES.iter().enumerate() {
        if overrides.enabled[index]
            && !previous
                .iter()
                .any(|value| value.as_str().is_some_and(|line| same_rule(line, rule)))
        {
            rules.push(Value::from(*rule));
        }
    }
    for rule in previous {
        rule.as_str().context("订阅规则必须是字符串")?;
        rules.push(rule);
    }
    map.insert(Value::from("rules"), Value::Sequence(rules));
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn protection_accepts_presentation_changes_and_rejects_each_other_setting() {
        use crate::protection::{Previous, Protection};
        use serde_json::json;

        let profile = uuid::Uuid::new_v4().to_string();
        let before = Settings {
            active_profile: Some(profile.clone()),
            claude_protection: Some(std::sync::Arc::new(Protection::new(
                profile.clone(),
                "fixture".into(),
                Previous {
                    mode: "rule".into(),
                    proxy_mode: crate::model::ProxyMode::Tun,
                    selectors: Default::default(),
                },
            ))),
            ..Settings::default()
        };
        let mut appearance = before.clone();
        appearance.dark = !before.dark;
        appearance.theme_mode = Some(ThemeMode::Light);
        appearance.language = LanguagePreference::English;
        appearance.accent_color = AccentColor::Blue;
        appearance.text_scale = 125;
        appearance.hardware_acceleration = true;
        appearance.tray_speed = true;
        appearance.node_sort = crate::proxy_order::NodeSort::LatencyAscending;
        appearance.proxy_groups_paginated = true;
        appearance.profiles_paginated = true;
        appearance.tui_node_sort = crate::proxy_order::NodeSort::Name;
        assert!(before.require_settings_change(&appearance).is_ok());
        assert_eq!(appearance.claude_protection, before.claude_protection);

        for (key, value) in [
            ("controller_port", json!(before.controller_port + 1)),
            ("mixed_port", json!(before.mixed_port + 1)),
            ("lan_sharing", json!(true)),
            ("lan_port", json!(12346)),
            ("lan_password_required", json!(false)),
            ("lan_username", json!("changed")),
            ("lan_password", json!("changed-fixture")),
            ("direct_download_port", json!(12345)),
            ("secret", json!("changed-fixture")),
            ("update_prereleases", json!(true)),
            ("update_check_interval_minutes", json!(0)),
            ("dns_override", json!(false)),
            ("fake_ip", json!(false)),
            ("fake_ip_exclusions", json!(["example.test"])),
            ("fake_ip_disabled_defaults", json!(["example.test"])),
            ("ipv6", json!(false)),
            ("udp", json!(false)),
            ("core_engine", json!("oxidepath")),
            ("mihomo_update_interval_minutes", json!(0)),
            ("oxidepath_update_interval_minutes", json!(0)),
            ("claude_protection", json!(null)),
            ("delay_interval_minutes", json!(0)),
            ("subscription_update_interval_minutes", json!(0)),
            ("active_profile", json!(null)),
            ("run_mode", json!("direct")),
            ("proxy_mode", json!("tun")),
            (
                "rule_overrides",
                json!({"enabled": [true, false, false, false, false]}),
            ),
            ("rule_profiles", json!({profile.clone(): {}})),
            ("application_rules", json!({profile: []})),
        ] {
            let mut proposed = serde_json::to_value(&appearance).unwrap();
            proposed[key] = value;
            let proposed: Settings = serde_json::from_value(proposed).unwrap();
            assert_ne!(before, proposed, "{key}");
            assert!(before.require_settings_change(&proposed).is_err(), "{key}");
        }
        let mut unprotected = before;
        unprotected.claude_protection = None;
        appearance.claude_protection = None;
        appearance.ipv6 = false;
        assert!(unprotected.require_settings_change(&appearance).is_ok());
    }

    #[test]
    fn oxidepath_core_engine_requires_preview_directive_and_falls_back_when_disabled() {
        let root = tempfile::tempdir().unwrap();
        let mut settings = Settings {
            core_engine: CoreEngine::Oxidepath,
            ..Settings::default()
        };
        assert!(!oxidepath_preview_enabled(&settings, Some(root.path())));
        assert_eq!(
            effective_core_engine(&settings, Some(root.path())),
            CoreEngine::Mihomo
        );

        std::fs::write(root.path().join("merge.yaml"), "# COR: PREVIEW oxidepath\n").unwrap();
        assert_eq!(
            effective_core_engine(&settings, Some(root.path())),
            CoreEngine::Mihomo
        );

        settings.global_override_enabled = true;
        assert!(oxidepath_preview_enabled(&settings, Some(root.path())));
        assert_eq!(
            effective_core_engine(&settings, Some(root.path())),
            CoreEngine::Oxidepath
        );

        settings.global_override_enabled = false;
        assert_eq!(
            effective_core_engine(&settings, Some(root.path())),
            CoreEngine::Mihomo
        );
    }

    #[test]
    fn retired_reputation_key_is_ignored_and_not_saved_again() {
        let settings: Settings = serde_json::from_value(serde_json::json!({
            "ip_reputation_key": "retired-fixture",
            "mixed_port": 7897,
            "update_check_interval_minutes": 240
        }))
        .unwrap();
        assert_eq!(settings.mixed_port, 7897);
        assert_eq!(settings.update_check_interval_minutes, 240);
        let saved = serde_json::to_value(settings).unwrap();
        assert!(saved.get("ip_reputation_key").is_none());
        assert!(!READABLE_SETTINGS.contains(&"ip_reputation_key"));
        assert!(!MUTABLE_SETTINGS.contains(&"ip_reputation_key"));
    }
    #[test]
    fn completion_and_mutation_keys_cover_the_settings_schema() {
        let populated = Settings {
            lan_proxy_when_off: true,
            appearance_style: appearance::Style::Original,
            theme_pack_disabled: true,
            hardware_acceleration: true,
            core_engine: CoreEngine::Oxidepath,
            mihomo_update_interval_minutes: 180,
            oxidepath_update_interval_minutes: 120,
            proxy_off_direct: true,
            global_override_enabled: true,
            tailscale: true,
            ..Settings::default()
        };
        let settings = serde_json::to_value(&populated).unwrap();
        let actual = settings
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        let readable = READABLE_SETTINGS
            .iter()
            .copied()
            .chain(["controller_port"])
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(actual, readable);
        let default_readable = Settings::default().to_readable_value().unwrap();
        let default_keys = default_readable
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            default_keys,
            READABLE_SETTINGS
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
        );
        assert_eq!(default_readable["lan_proxy_when_off"], false);
        assert_eq!(default_readable["hardware_acceleration"], false);
        assert_eq!(default_readable["core_engine"], "mihomo");
        assert_eq!(default_readable["mihomo_update_interval_minutes"], 60);
        assert_eq!(default_readable["oxidepath_update_interval_minutes"], 60);
        assert_eq!(default_readable["appearance_style"], "automatic");
        assert_eq!(default_readable["theme_pack_disabled"], false);
        assert_eq!(default_readable["global_override_enabled"], false);
        assert_eq!(default_readable["tailscale"], false);
        let mutable = MUTABLE_SETTINGS
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        assert!(mutable.is_subset(&actual));
        assert_eq!(mutable.len(), MUTABLE_SETTINGS.len());
    }

    #[test]
    fn existing_settings_keep_stable_updates_and_channel_choice_survives_reload() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.update_prereleases);
        let root = tempfile::tempdir().unwrap();
        let store = Store {
            root: root.path().to_owned(),
        };
        let selected = Settings {
            update_prereleases: true,
            ..settings
        };
        store.save_settings(&selected).unwrap();
        assert!(store.load_settings().unwrap().update_prereleases);
    }

    #[test]
    fn terminal_sort_defaults_for_older_settings_and_survives_reload() {
        use crate::proxy_order::NodeSort;

        let legacy: Settings = serde_json::from_str(r#"{"node_sort":"name"}"#).unwrap();
        assert_eq!(legacy.tui_node_sort, NodeSort::LatencyAscending);
        let root = tempfile::tempdir().unwrap();
        let store = Store::at(root.path().to_owned()).unwrap();
        let selected = Settings {
            tui_node_sort: NodeSort::Name,
            ..legacy
        };
        store.save_settings(&selected).unwrap();
        let loaded = store.load_settings().unwrap();
        assert_eq!(loaded.tui_node_sort, NodeSort::Name);
        assert_eq!(loaded.node_sort, NodeSort::Name);
    }

    #[test]
    fn update_check_interval_survives_reload_and_legacy_settings_keep_the_default() {
        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.update_check_interval_minutes, 60);
        assert_eq!(legacy.subscription_update_interval_minutes, 60);
        assert_eq!(legacy.mihomo_update_interval_minutes, 60);
        let root = tempfile::tempdir().unwrap();
        let store = Store::at(root.path().to_owned()).unwrap();
        for minutes in [0, 1, 60, 360, 10080] {
            let settings = Settings {
                update_check_interval_minutes: minutes,
                subscription_update_interval_minutes: minutes,
                mihomo_update_interval_minutes: minutes,
                update_prereleases: true,
                ..legacy.clone()
            };
            store.save_settings(&settings).unwrap();
            let loaded = store.load_settings().unwrap();
            assert_eq!(loaded.update_check_interval_minutes, minutes);
            assert!(loaded.update_prereleases);
            assert_eq!(loaded.subscription_update_interval_minutes, minutes);
            assert_eq!(loaded.mihomo_update_interval_minutes, minutes);
        }
        let invalid = Settings {
            update_check_interval_minutes: 10081,
            ..legacy
        };
        assert!(store.save_settings(&invalid).is_err());
        assert_eq!(
            store.load_settings().unwrap().update_check_interval_minutes,
            10080
        );
    }

    #[test]
    fn missing_storage_initializes_settings_without_creating_a_profile_index() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().to_owned()).unwrap();
        let settings = store.load_settings().unwrap();
        assert!(!settings.update_prereleases);
        assert!(directory.path().join("settings.json").is_file());
        assert!(store.profiles().unwrap().is_empty());
        assert!(!directory.path().join("profiles.json").exists());
    }

    #[test]
    fn storage_read_errors_include_the_path_and_preserve_existing_entries() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().to_owned()).unwrap();
        let settings = directory.path().join("settings.json");
        let profiles = directory.path().join("profiles.json");
        for path in [&settings, &profiles] {
            std::fs::create_dir(path).unwrap();
            std::fs::write(path.join("preserve"), b"original").unwrap();
        }
        assert!(
            store
                .load_settings()
                .unwrap_err()
                .to_string()
                .contains(&settings.display().to_string())
        );
        assert!(
            store
                .profiles()
                .unwrap_err()
                .to_string()
                .contains(&profiles.display().to_string())
        );
        for path in [&settings, &profiles] {
            assert_eq!(std::fs::read(path.join("preserve")).unwrap(), b"original");
        }
    }

    #[test]
    fn invalid_storage_is_not_replaced_with_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().to_owned()).unwrap();
        let settings = directory.path().join("settings.json");
        let profiles = directory.path().join("profiles.json");
        for path in [&settings, &profiles] {
            std::fs::write(path, b"invalid json").unwrap();
        }
        assert!(
            store
                .load_settings()
                .unwrap_err()
                .to_string()
                .contains(&settings.display().to_string())
        );
        assert!(
            store
                .profiles()
                .unwrap_err()
                .to_string()
                .contains(&profiles.display().to_string())
        );
        for path in [&settings, &profiles] {
            assert_eq!(std::fs::read(path).unwrap(), b"invalid json");
        }
    }

    #[test]
    fn data_directory_is_exclusive() {
        let tmp = tempfile::tempdir().unwrap();
        let store = super::Store::at(tmp.path().to_owned()).unwrap();
        let first = store.instance_lock().unwrap();
        assert!(store.instance_lock().is_err());
        drop(first);
        assert!(store.instance_lock().is_ok());
    }

    #[test]
    fn old_theme_is_preserved_and_new_appearance_options_have_small_defaults() {
        let old: super::Settings = serde_json::from_str(r#"{"dark":false}"#).unwrap();
        assert!(!old.dark);
        assert!(old.theme_mode.is_none());
        assert_eq!(old.accent_color, AccentColor::Teal);
        assert_eq!(old.text_scale, 100);
        assert!(!old.hardware_acceleration);
        assert!(!old.tray_speed);
        for scale in [0, 79, 151, u16::MAX] {
            assert!(
                super::Settings {
                    text_scale: scale,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
    }
    #[test]
    fn accent_selection_is_saved_and_restored_without_changing_network_settings() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().to_owned()).unwrap();
        let mut settings = store.load_settings().unwrap();
        let initial_port = settings.mixed_port;
        for color in AccentColor::ALL {
            settings.accent_color = color;
            store.save_settings(&settings).unwrap();
            let loaded = store.load_settings().unwrap();
            assert_eq!(loaded.accent_color, color);
            assert_eq!(loaded.mixed_port, initial_port);
        }
    }
    use super::*;
    #[test]
    fn loading_legacy_profiles_persists_identity_without_rewriting_configuration() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().into()).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let raw = include_bytes!("../../../../resources/default.yaml");
        atomic_write(&store.profile_path(&id).unwrap(), raw).unwrap();
        let legacy = serde_json::json!([{
            "id": id, "name": "默认直连", "source": "", "updated": 0, "usage": null
        }]);
        atomic_write(
            &store.root.join("profiles.json"),
            &serde_json::to_vec(&legacy).unwrap(),
        )
        .unwrap();
        assert!(store.profiles().unwrap()[0].is_default());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &std::fs::read(store.root.join("profiles.json")).unwrap()
            )
            .unwrap(),
            legacy
        );
        let mut profiles = store.migrate_profiles().unwrap();
        assert!(profiles[0].is_default());
        profiles[0].name = "Direct".into();
        store.save_profiles(&profiles).unwrap();
        assert!(store.profiles().unwrap()[0].is_default());
        assert_eq!(
            std::fs::read(store.profile_path(&id).unwrap()).unwrap(),
            raw
        );
        profiles[0].builtin = false;
        profiles[0].name = "默认直连".into();
        store.save_profiles(&profiles).unwrap();
        assert!(!store.profiles().unwrap()[0].is_default());
    }

    #[test]
    fn profile_origin_distinguishes_imported_files_from_remote_subscriptions() {
        for (source, local) in [
            ("", true),
            ("/home/example/subscription.yaml", true),
            (r"C:\Users\Example\subscription.yaml", true),
            ("default.yaml", true),
            ("https://example.test/subscription", false),
            ("http://example.test/config.yaml?token=example", false),
            ("HTTPS://example.test/subscription", false),
        ] {
            let profile = Profile {
                builtin: false,
                id: "fixture".into(),
                name: "Imported".into(),
                source: source.into(),
                updated: 0,
                usage: None,
            };
            assert_eq!(profile.is_local(), local, "{source}");
        }
    }

    #[test]
    fn yaml_runtime_preserves_aliases_tags_and_quoted_scalars() {
        let raw = "proxies: []\nx-base: &base {server: example.test, port: '443'}\nx-copy: *base\nx-merged: {<<: *base, enabled: true}\nx-tagged: !custom 'on'\nx-text: ['yes', '001', 'null']\n";
        let original: Value = yaml_serde::from_str(raw).unwrap();
        let runtime: Value =
            yaml_serde::from_str(&runtime_config(raw, &Settings::default()).unwrap()).unwrap();
        for key in ["x-base", "x-copy", "x-merged", "x-tagged", "x-text"] {
            assert_eq!(runtime[key], original[key], "{key}");
        }
        assert_eq!(runtime["x-copy"]["port"].as_str(), Some("443"));
        assert!(matches!(runtime["x-tagged"], Value::Tagged(_)));
        assert!(parse_profile("proxies: []\nproxies: []\n").is_err());
        assert!(parse_profile("proxies: &cycle [*cycle]\n").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn atomic_save_recovers_from_a_temporary_windows_file_lock() {
        use std::os::windows::fs::OpenOptionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        atomic_write(&path, b"old settings").unwrap();
        // Readers that omit FILE_SHARE_DELETE prevent atomic replacement.
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)
            .unwrap();
        let destination = path.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || {
            sender.send(()).unwrap();
            atomic_write(&destination, b"new settings")
        });
        receiver.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert_eq!(std::fs::read(&path).unwrap(), b"old settings");
        drop(reader);
        writer.join().unwrap().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new settings");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn failed_atomic_save_keeps_the_original_and_identifies_the_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        atomic_write(&path, b"original").unwrap();
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)
            .unwrap();
        let error = atomic_write(&path, b"replacement").unwrap_err();
        assert!(format!("{error:#}").contains("settings.json"));
        assert!(error.downcast_ref::<std::io::Error>().is_some());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        drop(reader);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn runtime_disables_process_lookup_even_when_subscription_enables_it() {
        for mode in ["always", "strict", "off"] {
            let raw = format!("proxies: []\nfind-process-mode: {mode}\n");
            let config: Value =
                yaml_serde::from_str(&runtime_config(&raw, &Settings::default()).unwrap()).unwrap();
            assert_eq!(config["find-process-mode"].as_str(), Some("off"));
            assert_eq!(
                parse_profile(&raw).unwrap()[Value::from("find-process-mode")].as_str(),
                Some(mode)
            );
        }
    }

    #[test]
    fn runtime_tun_dns_hijack_adds_port_only_to_bare_ips() {
        let subscription = r#"
proxies: []
tun:
    dns-hijack:
        - 8.8.8.8
        - 2001:db8::53
        - 1.1.1.1:5353
        - tcp://9.9.9.9:53
        - "[2001:db8::1]:5353"
        - any:53
        - "0.0.0.0"
        - "::"
        - resolver.example.test
dns:
    nameserver: [8.8.8.8]
"#;
        let settings = Settings {
            dns_override: false,
            ..Settings::default()
        };
        let runtime = runtime_config(subscription, &settings).unwrap();
        let parsed: Value = yaml_serde::from_str(&runtime).unwrap();
        assert_eq!(
            parsed["tun"]["dns-hijack"],
            yaml_serde::to_value([
                "8.8.8.8:53",
                "[2001:db8::53]:53",
                "1.1.1.1:5353",
                "tcp://9.9.9.9:53",
                "[2001:db8::1]:5353",
                "any:53",
                "0.0.0.0",
                "::",
                "resolver.example.test",
            ])
            .unwrap()
        );
        let original = parse_profile(subscription).unwrap();
        assert_eq!(original["tun"]["dns-hijack"][0].as_str(), Some("8.8.8.8"));
        assert_eq!(parsed["dns"]["nameserver"], original["dns"]["nameserver"]);
        assert_eq!(runtime_config(&runtime, &settings).unwrap(), runtime);
    }

    #[test]
    fn runtime_tun_dns_hijack_preserves_empty_list_and_missing_default() {
        let settings = Settings::default();
        let config: Value = yaml_serde::from_str(
            &runtime_config("proxies: []\ntun: {dns-hijack: []}", &settings).unwrap(),
        )
        .unwrap();
        assert_eq!(config["tun"]["dns-hijack"], Value::Sequence(Vec::new()));
        let config: Value =
            yaml_serde::from_str(&runtime_config("proxies: []", &settings).unwrap()).unwrap();
        assert_eq!(config["tun"]["dns-hijack"][0].as_str(), Some("any:53"));
    }

    #[test]
    fn legacy_settings_default_to_rule_and_proxy_off() {
        let settings: Settings = serde_json::from_str(
            r#"{"controller_port":9090,"mixed_port":7897,"secret":"test","dark":true}"#,
        )
        .unwrap();
        settings.validate().unwrap();
        assert_eq!(settings.run_mode, "rule");
        assert_eq!(settings.proxy_mode, crate::model::ProxyMode::Off);
        assert!(settings.dns_override);
        assert!(settings.fake_ip);
        assert!(settings.fake_ip_exclusions.is_empty());
        assert!(settings.fake_ip_disabled_defaults.is_empty());
        assert!(settings.ipv6);
        assert!(settings.udp);
        assert_eq!(settings.rule_overrides, RuleOverrides::default());
        assert_eq!(Settings::default().rule_overrides.enabled, [false; 5]);
        assert_eq!(settings.rule_overrides.enabled, [false; 5]);
    }

    #[test]
    fn client_overrides_subscription_transport_defaults_without_modifying_the_source() {
        let raw = "proxies: []\ntcp-concurrent: false\nunified-delay: false\nkeep-alive-interval: 5\nipv6: false\nlog-level: debug\ngeodata-loader: standard\ntun: {stack: gvisor, auto-detect-interface: false, mtu: 1400}\n";
        let result: Value =
            yaml_serde::from_str(&runtime_config(raw, &Settings::default()).unwrap()).unwrap();
        assert_eq!(result["tcp-concurrent"].as_bool(), Some(true));
        assert_eq!(result["unified-delay"].as_bool(), Some(true));
        assert_eq!(result["keep-alive-interval"].as_u64(), Some(30));
        assert_eq!(result["geodata-loader"].as_str(), Some("memconservative"));
        assert_eq!(result["log-level"].as_str(), Some("info"));
        assert_eq!(result["tun"]["stack"].as_str(), Some("mips"));
        assert_eq!(result["tun"]["auto-detect-interface"].as_bool(), Some(true));
        assert_eq!(result["tun"]["mtu"].as_u64(), Some(1400));
        assert_eq!(
            parse_profile(raw).unwrap()[Value::from("tcp-concurrent")].as_bool(),
            Some(false)
        );
    }

    #[test]
    fn sniffer_observes_unknown_hosts_without_rewriting_destinations_or_source() {
        let raw = "proxies: []\nsniffer: {enable: false, parse-pure-ip: false, force-dns-mapping: true, force-domain: ['+.*'], override-destination: true, skip-domain: ['+.example.test'], sniff: {TLS: {ports: [9443], override-destination: true}}}\n";
        let runtime: Value =
            yaml_serde::from_str(&runtime_config(raw, &Settings::default()).unwrap()).unwrap();
        assert_eq!(runtime["sniffer"]["enable"], true);
        assert_eq!(runtime["sniffer"]["parse-pure-ip"], true);
        assert_eq!(runtime["sniffer"]["force-dns-mapping"], false);
        assert!(
            runtime["sniffer"]["force-domain"]
                .as_sequence()
                .unwrap()
                .is_empty()
        );
        assert_eq!(runtime["sniffer"]["override-destination"], false);
        assert_eq!(
            runtime["sniffer"]["sniff"]["TLS"]["override-destination"],
            false
        );
        assert_eq!(runtime["sniffer"]["sniff"]["TLS"]["ports"][0], 9443);
        assert_eq!(runtime["sniffer"]["skip-domain"][0], "+.example.test");
        assert_eq!(
            parse_profile(raw).unwrap()[Value::from("sniffer")]["enable"],
            false
        );
    }

    #[test]
    fn udp_preference_covers_static_provider_and_group_settings_and_protection_forces_it_on() {
        let raw = "proxies: [{name: node, type: anytls, server: 127.0.0.1, port: 443, password: fixture, udp: false, tfo: true, mptcp: false}]\nproxy-groups: [{name: Main, type: select, proxies: [node], disable-udp: true}]\nproxy-providers:\n  Remote:\n    type: http\n    url: https://example.org/nodes.yaml\n    override: {udp: false, tfo: true, udp-over-tcp: false, override-expr: ['.udp = false', '.name |= upcase']}\n  Local: {type: file, path: nodes.yaml, override: null}\n  Inline: {type: inline, payload: [{name: inline, type: socks5, server: 127.0.0.1, port: 1080}]}\nrules: ['MATCH,Main']\n";
        for enabled in [false, true] {
            let mut settings = Settings {
                udp: enabled,
                ..Default::default()
            };
            let plain = runtime_config(raw, &settings).unwrap();
            assert_eq!(
                runtime_config(&plain, &settings).unwrap(),
                plain,
                "runtime overlay must be idempotent"
            );
            for protected in [false, true] {
                if protected {
                    let id = uuid::Uuid::new_v4().to_string();
                    settings.active_profile = Some(id.clone());
                    settings.claude_protection = Some(std::sync::Arc::new(
                        crate::claude_check::protection::Protection::new(
                            id,
                            "node".into(),
                            crate::claude_check::protection::Previous {
                                mode: "rule".into(),
                                proxy_mode: crate::model::ProxyMode::Off,
                                selectors: vec![],
                            },
                        ),
                    ));
                }
                let runtime: Value =
                    yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
                let effective = enabled || protected;
                assert_eq!(runtime["proxies"][0]["udp"], effective);
                assert_eq!(runtime["proxies"][0]["tfo"], true);
                assert_eq!(runtime["proxies"][0]["mptcp"], false);
                for group in runtime["proxy-groups"].as_sequence().unwrap() {
                    assert_eq!(group["disable-udp"], !effective);
                }
                for name in ["Remote", "Local", "Inline"] {
                    assert_eq!(
                        runtime["proxy-providers"][name]["override"]["udp"],
                        effective
                    );
                }
                let overrides = &runtime["proxy-providers"]["Remote"]["override"];
                assert_eq!(overrides["tfo"], true);
                assert_eq!(
                    overrides["udp-over-tcp"], false,
                    "UDP forwarding must not force a protocol-specific UoT setting"
                );
                let expressions = overrides["override-expr"].as_sequence().unwrap();
                assert_eq!(expressions[1], ".name |= upcase");
                assert_eq!(
                    expressions.last().unwrap(),
                    &Value::from(format!(".udp = {effective}"))
                );
                assert_eq!(
                    settings.udp, enabled,
                    "protection must preserve the original preference"
                );
            }
        }
    }

    #[test]
    fn dns_and_ipv6_preferences_are_independent_and_preserve_provider_policies() {
        let raw = "proxies: []\nipv6: false\ndns:\n  enable: true\n  enhanced-mode: redir-host\n  ipv6: false\n  nameserver: [1.1.1.1]\n  default-nameserver: [223.5.5.5]\n  nameserver-policy: {example.com: 119.29.29.29}\n  proxy-server-nameserver: [223.5.5.5]\n  direct-nameserver: [119.29.29.29]\n  direct-nameserver-follow-policy: true\n  fake-ip-filter: ['*.lan', localhost]\n  fake-ip-range: 198.19.0.1/16\n  cache-algorithm: arc\n  cache-max-size: 2048\n  listen: 127.0.0.1:1053\n";
        let original = Value::Mapping(parse_profile(raw).unwrap());
        for dns_override in [false, true] {
            for ipv6 in [false, true] {
                let settings = Settings {
                    dns_override,
                    ipv6,
                    ..Settings::default()
                };
                let result: Value =
                    yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
                assert_eq!(result["ipv6"].as_bool(), Some(ipv6));
                let mut expected = original["dns"].clone();
                expected
                    .as_mapping_mut()
                    .unwrap()
                    .remove(Value::from("listen"));
                assert!(result["dns"]["listen"].is_null());
                expected["ipv6"] = Value::from(ipv6);
                expected["ipv6-timeout"] = Value::from(dns::DEFAULT_IPV6_TIMEOUT_MS);
                if dns_override {
                    expected["enhanced-mode"] = Value::from("fake-ip");
                    if ipv6 {
                        for domain in [
                            "+.weixin.qq.com",
                            "+.wx.qq.com",
                            "+.weixin.com",
                            "+.wechat.com",
                        ] {
                            expected["nameserver-policy"][domain] =
                                yaml_serde::to_value(["1.1.1.1#disable-ipv6=true"]).unwrap();
                        }
                    }
                    let filters = expected["fake-ip-filter"].as_sequence_mut().unwrap();
                    for domain in DEFAULT_FAKE_IP_EXCLUSIONS {
                        if !filters.contains(&Value::from(*domain)) {
                            filters.push(Value::from(*domain));
                        }
                    }
                }
                assert_eq!(result["dns"], expected);
                // Applying the same settings again must not grow or erase DNS fields.
                let reapplied: Value = yaml_serde::from_str(
                    &runtime_config(&yaml_serde::to_string(&result).unwrap(), &settings).unwrap(),
                )
                .unwrap();
                assert_eq!(reapplied, result);
            }
        }
    }

    #[test]
    fn managed_dns_defaults_use_the_main_resolver_for_direct_connections() {
        for dns in ["", "\ndns: null", "\ndns: {}", "\ndns: {enable: false}"] {
            let raw = format!("proxies: []{dns}");
            let settings = Settings::default();
            let result: Value =
                yaml_serde::from_str(&runtime_config(&raw, &settings).unwrap()).unwrap();
            assert_eq!(result["dns"]["enable"], true);
            assert_eq!(result["dns"]["enhanced-mode"], "fake-ip");
            assert_eq!(
                result["dns"]["nameserver"],
                yaml_serde::to_value(dns::DEFAULT_DNS_NAMESERVERS).unwrap()
            );
            let dns = result["dns"].as_mapping().unwrap();
            assert!(!dns.contains_key(Value::from("direct-nameserver")));
            assert!(!dns.contains_key(Value::from("direct-nameserver-follow-policy")));
        }
    }

    #[test]
    fn slow_ipv6_dns_does_not_hold_up_ordinary_connections() {
        let runtime: Value =
            yaml_serde::from_str(&runtime_config("proxies: []\n", &Settings::default()).unwrap())
                .unwrap();
        assert_eq!(runtime["dns"]["ipv6-timeout"], 100);
    }

    #[test]
    fn ipv6_dns_wait_defaults_and_explicit_subscription_values_are_preserved() {
        for dns_override in [false, true] {
            for ipv6 in [false, true] {
                let settings = Settings {
                    dns_override,
                    ipv6,
                    ..Settings::default()
                };
                for (dns, expected) in [
                    ("{}", dns::DEFAULT_IPV6_TIMEOUT_MS),
                    ("{ipv6-timeout: 250}", 250),
                    ("{ipv6-timeout: 3000}", 3000),
                    ("{ipv6-timeout: 0}", 0),
                ] {
                    let raw = format!("proxies: []\ndns: {dns}\n");
                    let runtime: Value =
                        yaml_serde::from_str(&runtime_config(&raw, &settings).unwrap()).unwrap();
                    assert_eq!(
                        runtime["dns"]["ipv6-timeout"].as_u64(),
                        Some(u64::from(expected))
                    );
                    assert_eq!(runtime["dns"]["ipv6"], ipv6);
                }
            }
        }
    }

    #[test]
    fn fake_ip_switch_depends_on_dns_override_and_exclusions_are_validated_and_deduplicated() {
        let mut settings = Settings {
            dns_override: false,
            fake_ip: true,
            fake_ip_exclusions: vec![
                " +.fu021.shop ".into(),
                "DS.fu021.shop".into(),
                "+.fu021.shop".into(),
                String::new(),
            ],
            ..Settings::default()
        };
        settings.normalize();
        assert!(!settings.fake_ip);
        assert!(!settings.fake_ip_enabled());
        assert_eq!(
            settings.fake_ip_exclusions,
            vec!["+.fu021.shop".to_owned(), "DS.fu021.shop".to_owned()]
        );

        let parsed =
            parse_fake_ip_exclusions(" +.fu021.shop, ds.fu021.shop\n+.FU021.SHOP ").unwrap();
        assert_eq!(
            parsed,
            vec!["+.fu021.shop".to_owned(), "ds.fu021.shop".to_owned()]
        );
        for invalid in ["example.com:443", "*.", "*", "bad domain", ".example.com"] {
            assert!(parse_fake_ip_exclusions(invalid).is_err(), "{invalid}");
        }
        let too_many = (0..=FAKE_IP_EXCLUSION_LIMIT)
            .map(|index| format!("host{index}.example"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_fake_ip_exclusions(&too_many).is_err());

        let settings = Settings {
            fake_ip_exclusions: parsed,
            ..Settings::default()
        };
        let runtime: Value = yaml_serde::from_str(
            &runtime_config(
                "proxies: []\ndns: {enable: true, enhanced-mode: fake-ip, nameserver: [9.9.9.9]}",
                &settings,
            )
            .unwrap(),
        )
        .unwrap();
        let filters = runtime["dns"]["fake-ip-filter"].as_sequence().unwrap();
        for domain in ["+.fu021.shop", "ds.fu021.shop"] {
            assert!(filters.contains(&Value::from(domain)));
        }

        let settings = Settings {
            dns_override: false,
            fake_ip: false,
            ..Settings::default()
        };
        let runtime: Value =
            yaml_serde::from_str(&runtime_config("proxies: []\ndns: null", &settings).unwrap())
                .unwrap();
        assert_eq!(runtime["dns"]["enhanced-mode"], "redir-host");

        // A stale settings file may still carry fake_ip=true with the override
        // off. Runtime generation must not honor it.
        let settings = Settings {
            dns_override: false,
            fake_ip: true,
            ..Settings::default()
        };
        let runtime: Value = yaml_serde::from_str(
            &runtime_config(
                "proxies: []\ndns: {enable: true, enhanced-mode: fake-ip, nameserver: [9.9.9.9]}",
                &settings,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(runtime["dns"]["enhanced-mode"], "redir-host");

        let settings = Settings {
            fake_ip: false,
            ..Settings::default()
        };
        let runtime: Value = yaml_serde::from_str(
            &runtime_config(
                "proxies: []\ndns: {enable: true, enhanced-mode: fake-ip, nameserver: [9.9.9.9], fake-ip-filter: ['custom.test']}",
                &settings,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(runtime["dns"]["enhanced-mode"], "redir-host");
        assert_eq!(runtime["dns"]["nameserver"][0], "9.9.9.9");
        assert_eq!(
            runtime["dns"]["fake-ip-filter"],
            yaml_serde::to_value(["custom.test"]).unwrap(),
            "disabling Fake-IP must not append real-IP exceptions"
        );
    }

    #[test]
    fn old_settings_with_dns_override_off_load_with_fake_ip_disabled() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().to_owned()).unwrap();
        std::fs::write(
            directory.path().join("settings.json"),
            r#"{"dns_override":false,"fake_ip":true}"#,
        )
        .unwrap();
        let loaded = store.load_settings().unwrap();
        assert!(!loaded.dns_override);
        assert!(!loaded.fake_ip);
        assert!(!loaded.fake_ip_enabled());
    }

    #[test]
    fn fake_ip_sources_merge_and_defaults_do_not_consume_the_custom_limit() {
        let mut settings = Settings {
            fake_ip_exclusions: vec!["LOCALHOST".into()],
            ..Settings::default()
        };
        let entries = settings.fake_ip_exclusion_entries();
        assert_eq!(entries.len(), DEFAULT_FAKE_IP_EXCLUSIONS.len());
        assert!(entries[0].custom && entries[0].dns_override);
        assert_eq!(entries[0].domain, "LOCALHOST");
        assert!(settings.add_fake_ip_exclusions(&["+.LAN".into()]).is_err());
        let values: Vec<_> = (1..FAKE_IP_EXCLUSION_LIMIT)
            .map(|index| format!("host{index}.example"))
            .collect();
        settings.add_fake_ip_exclusions(&values).unwrap();
        assert_eq!(settings.fake_ip_exclusions.len(), FAKE_IP_EXCLUSION_LIMIT);
        let before = settings.fake_ip_exclusions.clone();
        assert!(
            settings
                .add_fake_ip_exclusions(&["overflow.example".into()])
                .is_err()
        );
        assert_eq!(settings.fake_ip_exclusions, before);
        assert!(
            settings
                .remove_fake_ip_exclusion("missing.example")
                .is_err()
        );
        assert_eq!(settings.fake_ip_exclusions, before);
    }

    #[test]
    fn fake_ip_default_removal_survives_reload_and_restore_keeps_custom_and_subscription_filters() {
        for (mode, original_filter) in [
            ("blacklist", "subscription.example"),
            ("whitelist", "+.subscription.example"),
            ("rule", "DOMAIN,subscription.example,real-ip"),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let store = Store::at(directory.path().to_owned()).unwrap();
            let raw = format!(
                "proxies: []\ndns:\n  enhanced-mode: fake-ip\n  fake-ip-filter-mode: {mode}\n  fake-ip-filter: ['{original_filter}']\n"
            );
            let path = directory.path().join("subscription.yaml");
            std::fs::write(&path, &raw).unwrap();
            let mut settings = Settings {
                fake_ip_exclusions: vec!["+.user.example".into(), "+.TAILSCALE.COM".into()],
                ..Settings::default()
            };
            settings
                .remove_fake_ip_exclusion("+.TAILSCALE.COM")
                .unwrap();
            assert_eq!(settings.fake_ip_disabled_defaults, ["+.tailscale.com"]);
            assert_eq!(settings.fake_ip_exclusions, ["+.user.example"]);
            store.save_settings(&settings).unwrap();
            let mut loaded = store.load_settings().unwrap();
            assert_eq!(
                loaded.fake_ip_disabled_defaults,
                settings.fake_ip_disabled_defaults
            );
            let config: Value =
                yaml_serde::from_str(&runtime_config(&raw, &loaded).unwrap()).unwrap();
            let filters = config["dns"]["fake-ip-filter"].as_sequence().unwrap();
            let expected_custom = if mode == "blacklist" {
                "+.user.example"
            } else {
                "DOMAIN-SUFFIX,user.example,real-ip"
            };
            assert!(filters.contains(&Value::from(expected_custom)));
            assert!(
                !filters
                    .iter()
                    .any(|value| value.as_str().unwrap().contains("tailscale.com"))
            );
            if mode != "whitelist" {
                assert!(filters.contains(&Value::from(original_filter)));
            } else {
                assert!(
                    yaml_serde::to_string(&config["rule-providers"])
                        .unwrap()
                        .contains(original_filter)
                );
            }

            loaded.restore_fake_ip_defaults().unwrap();
            loaded.restore_fake_ip_defaults().unwrap();
            assert_eq!(loaded.fake_ip_exclusions, ["+.user.example"]);
            store.save_settings(&loaded).unwrap();
            let restored: Value = yaml_serde::from_str(
                &runtime_config(&raw, &store.load_settings().unwrap()).unwrap(),
            )
            .unwrap();
            let expected_default = if mode == "blacklist" {
                "+.tailscale.com"
            } else {
                "DOMAIN-SUFFIX,tailscale.com,real-ip"
            };
            assert!(
                restored["dns"]["fake-ip-filter"]
                    .as_sequence()
                    .unwrap()
                    .contains(&Value::from(expected_default))
            );
            assert_eq!(std::fs::read_to_string(path).unwrap(), raw);
        }
    }

    #[test]
    fn removing_a_default_does_not_remove_the_subscriptions_own_copy() {
        let raw = "proxies: []\ndns: {fake-ip-filter: ['+.tailscale.com']}\n";
        let mut settings = Settings::default();
        settings
            .remove_fake_ip_exclusion("+.tailscale.com")
            .unwrap();
        let result: Value = yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
        assert!(
            result["dns"]["fake-ip-filter"]
                .as_sequence()
                .unwrap()
                .contains(&Value::from("+.tailscale.com"))
        );
    }

    #[test]
    fn disabled_dns_override_disables_subscription_fake_ip_but_preserves_other_dns_fields() {
        let raw = "proxies: []\ndns: {enable: true, enhanced-mode: fake-ip, nameserver: [9.9.9.9], fake-ip-filter-mode: whitelist, fake-ip-filter: ['*']}\n";
        let settings = Settings {
            dns_override: false,
            ..Settings::default()
        };
        let result: Value = yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
        assert_eq!(result["dns"]["enhanced-mode"], "redir-host");
        assert_eq!(result["dns"]["fake-ip-filter-mode"], "whitelist");
        assert_eq!(
            result["dns"]["fake-ip-filter"],
            yaml_serde::to_value(["*"]).unwrap()
        );
        assert_eq!(result["dns"]["nameserver"][0], "9.9.9.9");
        assert!(result["rule-providers"].is_null());
    }

    #[test]
    fn dns_fallback_and_saved_preferences_survive_relaunch() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::at(tmp.path().to_owned()).unwrap();
        let settings = Settings {
            dns_override: false,
            ipv6: false,
            udp: false,
            ..Settings::default()
        };
        store.save_settings(&settings).unwrap();
        let loaded = store.load_settings().unwrap();
        assert!(!loaded.dns_override);
        assert!(!loaded.ipv6);
        assert!(!loaded.udp);
        for raw in [
            "proxies: []",
            "proxies: []\ndns: null",
            "proxies: []\ndns: {}",
        ] {
            let result: Value =
                yaml_serde::from_str(&runtime_config(raw, &loaded).unwrap()).unwrap();
            assert_eq!(result["dns"]["enable"].as_bool(), Some(true));
            assert_eq!(result["dns"]["enhanced-mode"].as_str(), Some("redir-host"));
            assert_eq!(result["dns"]["ipv6"].as_bool(), Some(false));
            assert_eq!(result["ipv6"].as_bool(), Some(false));
            assert_eq!(result["dns"]["nameserver"].as_sequence().unwrap().len(), 2);
        }
        for raw in ["proxies: []\ndns: invalid", "proxies: []\ndns: []"] {
            assert!(runtime_config(raw, &loaded).is_err());
        }
    }

    #[test]
    fn additional_rules_have_priority_without_changing_subscription_fallbacks() {
        let raw = "proxies: []\nproxy-groups: [{name: Proxy, type: select, proxies: [DIRECT]}]\nrules:\n  - MATCH,DIRECT\n  - GEOSITE,cn,DIRECT\n  - DOMAIN,example.test,DIRECT\n  - MATCH,Proxy\n";
        let settings = Settings {
            rule_overrides: RuleOverrides { enabled: [true; 5] },
            ..Settings::default()
        };
        let config: Value = yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
        let rules = config["rules"].as_sequence().unwrap();
        let expected: Vec<_> = SUBSCRIPTION_RULES
            .into_iter()
            .filter(|rule| *rule != "GEOSITE,CN,DIRECT")
            .chain([
                "MATCH,DIRECT",
                "GEOSITE,cn,DIRECT",
                "DOMAIN,example.test,DIRECT",
                "MATCH,Proxy",
            ])
            .map(Value::from)
            .collect();
        assert_eq!(*rules, expected);
        let again = runtime_config(&yaml_serde::to_string(&config).unwrap(), &settings).unwrap();
        assert_eq!(
            yaml_serde::from_str::<Value>(&again).unwrap()["rules"],
            config["rules"]
        );
        let original: Value = yaml_serde::from_str(raw).unwrap();
        let disabled: Value =
            yaml_serde::from_str(&runtime_config(raw, &Settings::default()).unwrap()).unwrap();
        assert_eq!(disabled["rules"], original["rules"]);
    }

    #[test]
    fn subscription_rules_already_present_are_unchanged_by_toggles() {
        for (index, rule) in SUBSCRIPTION_RULES.iter().enumerate() {
            let existing = rule.to_ascii_lowercase().replace(',', " , ");
            let raw = format!(
                "proxies: []\nrules:\n  - DOMAIN,example.test,DIRECT\n  - {existing}\n  - MATCH,DIRECT\n"
            );
            let original: Value = yaml_serde::from_str(&raw).unwrap();
            for enabled in [true, false] {
                let mut settings = Settings::default();
                settings.rule_overrides.enabled[index] = enabled;
                let config: Value =
                    yaml_serde::from_str(&runtime_config(&raw, &settings).unwrap()).unwrap();
                assert_eq!(config["rules"], original["rules"]);
            }
        }
        let raw = format!(
            "proxies: []\nrules:\n  - {}\n  - MATCH,DIRECT\n",
            SUBSCRIPTION_RULES.join("\n  - ")
        );
        let original: Value = yaml_serde::from_str(&raw).unwrap();
        let settings = Settings {
            rule_overrides: RuleOverrides { enabled: [true; 5] },
            ..Settings::default()
        };
        let config: Value =
            yaml_serde::from_str(&runtime_config(&raw, &settings).unwrap()).unwrap();
        assert_eq!(config["rules"], original["rules"]);
        // LAN has a different address range and must not suppress Private.
        let raw = "proxies: []\nrules: [\"GEOIP,LAN,DIRECT,no-resolve\", \"MATCH,DIRECT\"]";
        let mut settings = Settings::default();
        settings.rule_overrides.enabled[2] = true;
        let config: Value = yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
        assert_eq!(
            config["rules"][0].as_str(),
            Some("GEOIP,Private,DIRECT,no-resolve")
        );
        assert_eq!(
            config["rules"][1].as_str(),
            Some("GEOIP,LAN,DIRECT,no-resolve")
        );
        assert_eq!(config["rules"].as_sequence().unwrap().len(), 3);
    }

    #[test]
    fn individual_rules_preserve_existing_fallback_and_reject_invalid_rule_lists() {
        let raw = "proxies: []\nrules:\n  - DOMAIN,example.test,DIRECT\n  - MATCH,DIRECT\n";
        for (index, rule) in SUBSCRIPTION_RULES.iter().enumerate() {
            let mut settings = Settings::default();
            settings.rule_overrides.enabled[index] = true;
            let value: Value =
                yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
            assert_eq!(value["rules"][0].as_str(), Some(*rule));
            assert_eq!(value["rules"][2].as_str(), Some("MATCH,DIRECT"));
        }
        let settings = Settings {
            rule_overrides: RuleOverrides { enabled: [true; 5] },
            ..Settings::default()
        };
        assert!(runtime_config("proxies: []\nrules: invalid", &settings).is_err());
        assert!(runtime_config("proxies: []\nrules: [123]", &settings).is_err());
        let empty: Value =
            yaml_serde::from_str(&runtime_config("proxies: []", &settings).unwrap()).unwrap();
        assert_eq!(empty["rules"].as_sequence().unwrap().len(), 5);
    }

    #[test]
    fn saved_modes_survive_reload_and_control_startup_config() {
        use crate::model::ProxyMode;
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::at(tmp.path().to_owned()).unwrap();
        for run_mode in ["rule", "global", "direct"] {
            for proxy_mode in [ProxyMode::Off, ProxyMode::System, ProxyMode::Tun] {
                let settings = Settings {
                    run_mode: run_mode.into(),
                    proxy_mode,
                    ..Settings::default()
                };
                store.save_settings(&settings).unwrap();
                let loaded = store.load_settings().unwrap();
                assert_eq!(loaded.run_mode, run_mode);
                assert_eq!(loaded.proxy_mode, proxy_mode);
                let config: Value =
                    yaml_serde::from_str(&runtime_config("proxies: []", &loaded).unwrap()).unwrap();
                assert_eq!(config["mode"].as_str(), Some(run_mode));
                // TUN is only restored after startup health checks and permission handling.
                assert_eq!(config["tun"]["enable"].as_bool(), Some(false));
            }
        }
        let invalid = Settings {
            run_mode: "invalid".into(),
            ..Settings::default()
        };
        assert!(store.save_settings(&invalid).is_err());
        assert_eq!(store.load_settings().unwrap().run_mode, "direct");
    }

    #[test]
    fn turning_the_proxy_off_in_the_app_runs_the_core_direct_and_keeps_the_mode() {
        use crate::model::ProxyMode;
        let old: Settings = serde_json::from_str(r#"{"proxy_mode":"off"}"#).unwrap();
        assert!(!old.routes_direct(), "the CLI keeps a routed local port");
        for run_mode in ["rule", "global", "direct"] {
            for (proxy_mode, direct) in [
                (ProxyMode::Off, true),
                (ProxyMode::System, false),
                (ProxyMode::Tun, false),
            ] {
                let saved = Settings {
                    run_mode: run_mode.into(),
                    proxy_mode,
                    proxy_off_direct: true,
                    ..Settings::default()
                };
                let settings: Settings =
                    serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
                let expected = if direct { "direct" } else { run_mode };
                assert_eq!(settings.routes_direct(), direct);
                assert_eq!(settings.run_mode, run_mode);
                let config: Value =
                    yaml_serde::from_str(&runtime_config("proxies: []", &settings).unwrap())
                        .unwrap();
                assert_eq!(config["mode"].as_str(), Some(expected));
            }
        }
    }

    #[test]
    fn lan_proxy_when_off_keeps_ports_routed_only_while_lan_sharing_is_active() {
        use crate::model::ProxyMode;
        let mut settings = Settings {
            run_mode: "rule".into(),
            proxy_mode: ProxyMode::Off,
            proxy_off_direct: true,
            ..Settings::default()
        };
        assert!(settings.routes_direct());
        assert!(!settings.lan_keeps_proxy());

        settings.lan_proxy_when_off = true;
        assert!(
            settings.routes_direct(),
            "keeping LAN proxy has no effect while LAN sharing itself is off"
        );
        assert!(!settings.lan_keeps_proxy());

        settings.set_lan_sharing(true);
        assert!(settings.lan_keeps_proxy());
        assert!(!settings.routes_direct());
        assert_eq!(settings.core_mode(), "rule");
        let routed: Value = yaml_serde::from_str(
            &runtime_config("proxies: []\nhosts: {a.test: 192.0.2.1}\n", &settings).unwrap(),
        )
        .unwrap();
        assert_eq!(routed["mode"].as_str(), Some("rule"));
        assert_eq!(routed["hosts"]["a.test"], "192.0.2.1");

        settings.set_lan_sharing(false);
        assert!(!settings.lan_keeps_proxy());
        assert!(settings.routes_direct());
        assert_eq!(settings.core_mode(), "direct");
    }

    #[test]
    fn turning_the_proxy_off_in_the_app_resolves_names_like_the_system() {
        let raw = "proxies: []\ninterface-name: eth9\nrouting-mark: 7\nhosts: {site.example: 192.0.2.1}\ndns:\n  enable: true\n  use-system-hosts: false\n  nameserver: ['https://192.0.2.2/dns-query#Node']\n  direct-nameserver: ['tls://192.0.2.3#Node']\n  direct-nameserver-follow-policy: true\n  proxy-server-nameserver: [192.0.2.4]\n  nameserver-policy: {site.example: 'tcp://192.0.2.5#Node'}\n";
        let config = |raw: &str, proxy_off_direct, dns_override| -> Value {
            let settings = Settings {
                proxy_mode: crate::model::ProxyMode::Off,
                proxy_off_direct,
                dns_override,
                ipv6: false,
                ..Settings::default()
            };
            yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap()
        };
        let system: Value = yaml_serde::from_str("[system]").unwrap();
        for dns_override in [false, true] {
            let routed = config(raw, false, dns_override);
            assert_eq!(routed["hosts"]["site.example"], "192.0.2.1");
            assert_eq!(
                routed["dns"]["direct-nameserver"][0],
                "tls://192.0.2.3#Node"
            );
            assert_eq!(routed["ipv6"], false);

            let direct = config(raw, true, dns_override);
            for key in ["hosts", "interface-name", "routing-mark"] {
                assert!(direct[key].is_null(), "{key}");
            }
            assert_eq!(direct["dns"]["direct-nameserver"], system);
            assert_eq!(direct["dns"]["direct-nameserver-follow-policy"], false);
            assert_eq!(direct["dns"]["use-system-hosts"], true);
            assert_eq!(direct["dns"]["ipv6"], true);
            assert_eq!(direct["ipv6"], true);
            // Latency tests keep finding the nodes through the profile's DNS.
            for key in ["nameserver", "proxy-server-nameserver"] {
                assert_eq!(direct["dns"][key], routed["dns"][key], "{key}");
            }
        }
        for raw in ["proxies: []", "proxies: []\ndns: {enable: false}"] {
            let direct = config(raw, true, false);
            assert_eq!(direct["dns"]["enable"], true, "{raw}");
            assert_eq!(direct["dns"]["direct-nameserver"], system, "{raw}");
        }
    }

    #[test]
    fn subscription_cannot_expose_controller_or_enable_tun() {
        let raw = "proxies: []\nexternal-controller: 0.0.0.0:9090\nexternal-ui: ui\nlisteners: [{name: evil}]\nallow-lan: true\ntun: {enable: true}\ntunnels: ['tcp/udp,0.0.0.0:5555,example.invalid:443,DIRECT']\nexternal-doh-server: ':443'\ndns: {listen: '0.0.0.0:53', nameserver: [1.1.1.1]}\niptables: {enable: true}\nntp: {enable: true, write-to-system: true}\ncor-tailscale: true\n";
        let settings = Settings::default();
        let result: Value = yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
        assert_eq!(
            result["external-controller"].as_str(),
            Some("127.0.0.1:9090")
        );
        assert_eq!(result["tun"]["enable"].as_bool(), Some(false));
        assert_eq!(result["allow-lan"].as_bool(), Some(false));
        assert!(result["listeners"].is_null());
        assert!(result["external-ui"].is_null());
        assert!(result["tunnels"].is_null());
        assert!(result["external-doh-server"].is_null());
        assert!(result["dns"]["listen"].is_null());
        assert!(result["iptables"].is_null());
        assert!(result["cor-tailscale"].is_null());
        assert_eq!(result["ntp"]["write-to-system"], false);
        let settings = Settings {
            dns_override: false,
            ..settings.clone()
        };
        let without_override: Value =
            yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
        assert!(without_override["dns"]["listen"].is_null());
        assert_eq!(without_override["dns"]["nameserver"][0], "1.1.1.1");
        assert_eq!(result["geo-auto-update"].as_bool(), Some(false));
        assert_eq!(
            result["geox-url"]["geoip"].as_str(),
            Some("http://127.0.0.1:1/offline")
        );
        assert_eq!(result["secret"].as_str(), Some(settings.secret.as_str()));
    }
    #[test]
    fn protection_marks_settings_read_only_and_removes_the_direct_download_listener() {
        use crate::claude_check::protection::{Previous, Protection};
        let profile_id = uuid::Uuid::new_v4().to_string();
        let mut settings = Settings {
            direct_download_port: 45678,
            active_profile: Some(profile_id.clone()),
            ..Default::default()
        };
        assert_eq!(settings.download_ports().direct, 45678);
        assert!(settings.require_mutable().is_ok());
        settings.claude_protection = Some(std::sync::Arc::new(Protection::new(
            profile_id,
            "node".into(),
            Previous {
                mode: "rule".into(),
                proxy_mode: crate::model::ProxyMode::Off,
                selectors: Default::default(),
            },
        )));
        assert!(settings.require_mutable().is_err());
        assert_eq!(settings.download_ports().direct, 0);
        let runtime: Value = yaml_serde::from_str(
            &runtime_config("proxies: []\nrules: [MATCH,DIRECT]\n", &settings).unwrap(),
        )
        .unwrap();
        assert!(runtime["listeners"].is_null());
    }

    #[test]
    fn rejects_node_links_and_invalid_ports() {
        assert!(parse_profile("ss://example").is_err());
        let settings = Settings {
            mixed_port: Settings::default().controller_port,
            ..Settings::default()
        };
        assert!(runtime_config("proxies: []", &settings).is_err());
    }

    #[test]
    fn download_listener_forces_direct_and_replaces_subscription_listeners() {
        let mut settings = Settings::default();
        let listener = reserve_controller(0, settings.mixed_port).unwrap();
        settings.direct_download_port = listener.local_addr().unwrap().port();
        let raw = "proxies: []\nlisteners: [{name: untrusted, type: mixed, port: 8888, listen: '0.0.0.0'}]\ndns: {direct-nameserver: ['https://dns.example.test/dns-query#BadNode'], direct-nameserver-follow-policy: true}\n";
        for mode in ["rule", "global", "direct"] {
            settings.run_mode = mode.into();
            let runtime: Value =
                yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
            let listeners = runtime["listeners"].as_sequence().unwrap();
            assert_eq!(listeners.len(), 1);
            assert_eq!(listeners[0]["listen"].as_str(), Some("127.0.0.1"));
            assert_eq!(listeners[0]["proxy"].as_str(), Some("DIRECT"));
            assert_eq!(
                listeners[0]["port"].as_u64(),
                Some(u64::from(settings.direct_download_port))
            );
            assert_eq!(
                runtime["dns"]["direct-nameserver-follow-policy"].as_bool(),
                Some(true)
            );
            assert_eq!(
                runtime["dns"]["direct-nameserver"][0].as_str(),
                Some("https://dns.example.test/dns-query#BadNode")
            );
        }
        settings.dns_override = false;
        let runtime: Value =
            yaml_serde::from_str(&runtime_config(raw, &settings).unwrap()).unwrap();
        assert_eq!(
            runtime["dns"]["direct-nameserver"][0].as_str(),
            Some("https://dns.example.test/dns-query#BadNode")
        );
        settings.direct_download_port = settings.mixed_port;
        assert!(runtime_config(raw, &settings).is_err());
    }
    #[test]
    fn atomic_storage_and_profile_ids() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::at(tmp.path().to_owned()).unwrap();
        let mut settings = store.load_settings().unwrap();
        settings.dark = false;
        store.save_settings(&settings).unwrap();
        assert!(!store.load_settings().unwrap().dark);
        assert!(store.profile_path("../../settings").is_err());
    }
}

#[cfg(test)]
mod bounded_profile_tests {
    use super::*;
    #[test]
    fn profile_reader_accepts_boundary_and_rejects_oversized_files_before_reading() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.yaml");
        std::fs::write(&path, vec![b'a'; PROFILE_LIMIT]).unwrap();
        assert_eq!(read_profile(&path).unwrap().len(), PROFILE_LIMIT);
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(1024 * 1024 * 1024).unwrap();
        assert!(
            read_profile(&path)
                .unwrap_err()
                .to_string()
                .contains("10 MiB")
        );
    }
}
