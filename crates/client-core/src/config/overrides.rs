use super::{Mapping, Store, Value, read_config_text};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::ErrorKind,
    net::IpAddr,
    path::{Component, Path},
};

pub const EDIT_LIMIT: usize = 128 * 1024;

const RESERVED_POLICIES: &[&str] = &[
    "DIRECT",
    "REJECT",
    "REJECT-DROP",
    "COMPATIBLE",
    "PASS",
    "PASS-RULE",
    "GLOBAL",
];

const PROXY_TYPES: &[&str] = &[
    "ss",
    "ssr",
    "vmess",
    "vless",
    "trojan",
    "hysteria",
    "hysteria2",
    "tuic",
    "wireguard",
    "socks5",
    "http",
    "snell",
    "mieru",
    "anytls",
    "ssh",
    "sudoku",
    "masque",
    "direct",
    "reject",
    "dns",
];

const PROXY_GROUP_TYPES: &[&str] = &[
    "select",
    "url-test",
    "fallback",
    "load-balance",
    "relay",
    "smart",
];

pub fn read_draft(path: &Path) -> Result<String> {
    ensure!(
        std::fs::symlink_metadata(path)?.is_file(),
        "覆写草稿不是普通文件"
    );
    read_config_text(path, EDIT_LIMIT)
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Document {
    pub text: String,
    pub enabled: bool,
    pub revision: String,
}

impl Document {
    pub fn read(store: &Store, enabled: bool) -> Result<Self> {
        let text = match read_draft(&store.root.join("merge.yaml")) {
            Ok(text) => text,
            Err(error) if missing(&error) => String::new(),
            Err(error) => return Err(error),
        };
        let revision = revision(&text);
        Ok(Self {
            text,
            enabled,
            revision,
        })
    }

    pub fn verify(&self, revision: &str, enabled: bool) -> Result<()> {
        ensure!(
            self.revision == revision && self.enabled == enabled,
            "全局覆写已被另一客户端修改，请刷新后重试"
        );
        Ok(())
    }
}

pub fn revision(text: &str) -> String {
    crate::file_hash::hex(Sha256::digest(text.as_bytes()))
}

pub fn template_snippet(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "route-exclude" => {
            "\
tun:
  route-exclude-address:
    - 192.0.2.10/32
    - 2001:db8:1::/64"
        }
        "rule-set" => {
            "\
rule-providers:
  examples:
    type: inline
    behavior: domain
    payload:
      - '+.example.invalid'
prepend-rules:
  - RULE-SET,examples,DIRECT"
        }
        "hosts" => {
            "\
hosts:
  app.example.invalid: 192.0.2.10
  '*.corp.example.invalid':
    - 192.0.2.20
    - 2001:db8::20"
        }
        "dns" => {
            "\
dns:
  nameserver-policy:
    '+.corp.example.invalid': 192.0.2.53
  fake-ip-filter:
    - '+.corp.example.invalid'
  proxy-server-nameserver:
    - https://doh.pub/dns-query
    - https://dns.alidns.com/dns-query"
        }
        "proxy" => {
            "\
prepend-proxies:
  - name: Custom-SOCKS
    type: socks5
    server: 192.0.2.30
    port: 1080
prepend-proxy-groups:
  - name: Custom-Group
    type: select
    proxies:
      - Custom-SOCKS
      - DIRECT"
        }
        "tun-sniffer" => {
            "\
tun:
  mtu: 1400
  stack: mixed
sniffer:
  skip-domain:
    - '+.example.invalid'"
        }
        _ => return None,
    })
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub text: String,
    pub enabled: bool,
    pub revision: String,
    pub expected_enabled: bool,
}

impl std::fmt::Debug for Change {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Change")
            .field("bytes", &self.text.len())
            .field("enabled", &self.enabled)
            .field("expected_enabled", &self.expected_enabled)
            .finish_non_exhaustive()
    }
}

impl Change {
    pub fn checked(&self, store: &Store, enabled: bool) -> Result<GlobalOverride> {
        let current = Document::read(store, enabled)?;
        current.verify(&self.revision, self.expected_enabled)?;
        GlobalOverride::parse(&self.text)
    }
}

fn missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == ErrorKind::NotFound)
}

fn valid_host_key(host: &str) -> bool {
    if host.is_empty()
        || host.len() > 253
        || host.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    if let Some((prefix, value)) = host.split_once(':') {
        return matches!(prefix, "geosite" | "rule-set")
            && !value.is_empty()
            && !value
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control());
    }
    let body = host
        .strip_prefix("+.")
        .or_else(|| host.strip_prefix("*."))
        .or_else(|| host.strip_prefix('.'))
        .unwrap_or(host);
    !body.is_empty()
        && body.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'*'))
        })
}

fn valid_sniffer_domain(entry: &str) -> bool {
    !entry.trim().is_empty()
        && !entry
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

fn valid_provider_path(path: &str) -> bool {
    !path.contains(['\\', ':', '\0'])
        && Path::new(path)
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
        && Path::new(path)
            .components()
            .filter(|component| matches!(component, Component::Normal(_)))
            .count()
            >= 2
}

fn validate_provider(
    name: &Value,
    provider: &Value,
    label: &str,
    require_behavior: bool,
) -> Result<()> {
    ensure!(
        name.as_str().is_some_and(|name| !name.trim().is_empty()),
        "{label}名称必须是非空字符串"
    );
    let provider = provider
        .as_mapping()
        .with_context(|| format!("{label}必须是配置对象"))?;
    ensure!(!provider.contains_key("<<"), "{label}不支持 YAML 合并键");
    let kind = provider.get("type").and_then(Value::as_str);
    ensure!(
        matches!(kind, Some("http" | "file" | "inline")),
        "{label}类型必须是 http、file 或 inline"
    );
    if require_behavior {
        ensure!(
            matches!(
                provider.get("behavior").and_then(Value::as_str),
                Some("domain" | "ipcidr" | "classical")
            ),
            "{label} behavior 必须是 domain、ipcidr 或 classical"
        );
    }
    if kind == Some("http") {
        let url = provider
            .get("url")
            .and_then(Value::as_str)
            .with_context(|| format!("HTTP {label}缺少地址"))?;
        ensure!(
            reqwest::Url::parse(url)
                .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host()),
            "HTTP {label}地址必须使用 http 或 https"
        );
    }
    if kind == Some("file") {
        ensure!(provider.contains_key("path"), "本地{label}缺少路径");
    }
    if !require_behavior && kind == Some("inline") {
        let payload = provider
            .get("payload")
            .and_then(Value::as_sequence)
            .with_context(|| format!("内联{label}缺少节点列表 payload"))?;
        for entry in payload {
            let entry = entry
                .as_mapping()
                .with_context(|| format!("内联{label} payload 条目必须是配置对象"))?;
            ensure!(
                !entry.contains_key("<<"),
                "内联{label} payload 条目不支持 YAML 合并键"
            );
            let proxy_name = entry
                .get("name")
                .and_then(Value::as_str)
                .with_context(|| format!("内联{label}节点缺少名称"))?;
            ensure!(
                !proxy_name.trim().is_empty() && !proxy_name.chars().any(char::is_control),
                "内联{label}节点名称无效"
            );
            let proxy_type = entry
                .get("type")
                .and_then(Value::as_str)
                .with_context(|| format!("内联{label}节点缺少类型"))?;
            ensure!(
                PROXY_TYPES.contains(&proxy_type),
                "内联{label}节点类型不受支持：{proxy_type}"
            );
        }
    }
    if let Some(path) = provider.get("path") {
        let path = path
            .as_str()
            .with_context(|| format!("{label}路径必须是字符串"))?;
        ensure!(
            valid_provider_path(path),
            "{label}路径必须指向运行目录下的子目录，例如 ruleset/local.yaml"
        );
    }
    Ok(())
}

fn validate_entity_name<'a>(
    mapping: &'a Mapping,
    seen: &mut BTreeSet<String>,
    label: &str,
) -> Result<&'a str> {
    ensure!(!mapping.contains_key("<<"), "{label}不支持 YAML 合并键");
    let name = mapping
        .get("name")
        .and_then(Value::as_str)
        .with_context(|| format!("{label}缺少名称"))?;
    ensure!(
        !name.trim().is_empty() && !name.chars().any(char::is_control),
        "{label}名称必须是非空字符串"
    );
    ensure!(
        !RESERVED_POLICIES.contains(&name),
        "{label}不能使用内置策略名称：{name}"
    );
    ensure!(
        seen.insert(name.to_owned()),
        "全局覆写中存在重复的节点或策略组名称：{name}"
    );
    Ok(name)
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct SnifferOverride {
    skip_domain: Vec<String>,
    force_domain: Vec<String>,
}

impl SnifferOverride {
    fn validate(&self) -> Result<()> {
        for (field, entries) in [
            ("sniffer.skip-domain", &self.skip_domain),
            ("sniffer.force-domain", &self.force_domain),
        ] {
            for entry in entries {
                ensure!(
                    valid_sniffer_domain(entry),
                    "{field} 条目必须是非空域名模式"
                );
            }
        }
        Ok(())
    }

    fn merge(&self, map: &mut Mapping) -> Result<()> {
        if self.skip_domain.is_empty() && self.force_domain.is_empty() {
            return Ok(());
        }
        let sniffer = map
            .entry(Value::from("sniffer"))
            .or_insert(Value::Mapping(Mapping::new()));
        if sniffer.is_null() {
            *sniffer = Value::Mapping(Mapping::new());
        }
        let sniffer = sniffer
            .as_mapping_mut()
            .context("订阅 sniffer 必须是配置对象")?;
        for (key, entries) in [
            ("skip-domain", &self.skip_domain),
            ("force-domain", &self.force_domain),
        ] {
            if entries.is_empty() {
                continue;
            }
            let list = sniffer
                .entry(Value::from(key))
                .or_insert(Value::Sequence(Vec::new()));
            if list.is_null() {
                *list = Value::Sequence(Vec::new());
            }
            let list = list
                .as_sequence_mut()
                .with_context(|| format!("sniffer.{key} 必须是列表"))?;
            for existing in list.iter() {
                existing
                    .as_str()
                    .with_context(|| format!("sniffer.{key} 条目必须是字符串"))?;
            }
            for entry in entries {
                if !list
                    .iter()
                    .any(|item| item.as_str().unwrap().eq_ignore_ascii_case(entry))
                {
                    list.push(Value::from(entry.clone()));
                }
            }
        }
        Ok(())
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct GlobalOverride {
    hosts: Mapping,
    dns: super::dns::Override,
    sniffer: SnifferOverride,
    tun: super::tun::Override,
    proxy_providers: Mapping,
    prepend_proxies: Vec<Value>,
    append_proxies: Vec<Value>,
    prepend_proxy_groups: Vec<Value>,
    append_proxy_groups: Vec<Value>,
    rule_providers: Mapping,
    prepend_rules: Vec<String>,
    append_rules: Vec<String>,
}

impl GlobalOverride {
    pub fn applied(store: &Store, enabled: bool, builtin: bool) -> Result<Option<Self>> {
        if !enabled || builtin {
            return Ok(None);
        }
        let text = read_draft(&store.root.join("merge.yaml"))?;
        Ok(Some(Self::parse(&text)?))
    }

    pub fn parse(text: &str) -> Result<Self> {
        ensure!(
            text.len() <= EDIT_LIMIT,
            "全局覆写不能超过 {EDIT_LIMIT} 字节"
        );
        let parsed = yaml_serde::from_str::<Option<Self>>(text)
            .map_err(|error| match error.location() {
                Some(location) => anyhow::Error::new(super::documents::SyntaxLocation {
                    line: location.line(),
                    column: location.column(),
                }),
                None => anyhow::anyhow!("全局覆写 YAML 格式错误"),
            })?
            .unwrap_or_default();
        ensure!(!parsed.hosts.contains_key("<<"), "hosts 不支持 YAML 合并键");
        for (key, value) in &parsed.hosts {
            let host = key.as_str().context("hosts 域名键必须是非空字符串")?;
            ensure!(valid_host_key(host), "hosts 域名格式无效：{host}");
            match value {
                Value::String(ip) => {
                    ensure!(ip.parse::<IpAddr>().is_ok(), "hosts 目标 IP 无效：{ip}");
                }
                Value::Sequence(ips) if !ips.is_empty() => {
                    for ip in ips {
                        let ip = ip.as_str().context("hosts 目标 IP 列表项必须是字符串")?;
                        ensure!(ip.parse::<IpAddr>().is_ok(), "hosts 目标 IP 无效：{ip}");
                    }
                }
                _ => bail!("hosts 值必须是合法 IP 或非空 IP 列表"),
            }
        }
        parsed.dns.validate()?;
        parsed.sniffer.validate()?;
        parsed.tun.validate()?;
        for (name, provider) in &parsed.proxy_providers {
            validate_provider(name, provider, "全局代理集合", false)?;
        }
        let mut entity_names = BTreeSet::new();
        for (field, proxies) in [
            ("prepend-proxies", &parsed.prepend_proxies),
            ("append-proxies", &parsed.append_proxies),
        ] {
            for (index, proxy) in proxies.iter().enumerate() {
                let mapping = proxy
                    .as_mapping()
                    .with_context(|| format!("{field}[{}] 必须是配置对象", index + 1))?;
                validate_entity_name(mapping, &mut entity_names, "全局节点")?;
                let kind = mapping
                    .get("type")
                    .and_then(Value::as_str)
                    .with_context(|| format!("{field}[{}] 缺少节点类型", index + 1))?;
                ensure!(
                    PROXY_TYPES.contains(&kind),
                    "{field}[{}] 节点类型不受支持：{kind}",
                    index + 1
                );
                if let Some(server) = mapping.get("server") {
                    ensure!(
                        server.as_str().is_some_and(
                            |s| !s.trim().is_empty() && !s.chars().any(char::is_control)
                        ),
                        "{field}[{}] 服务器地址必须是非空字符串",
                        index + 1
                    );
                }
            }
        }
        for (field, groups) in [
            ("prepend-proxy-groups", &parsed.prepend_proxy_groups),
            ("append-proxy-groups", &parsed.append_proxy_groups),
        ] {
            for (index, group) in groups.iter().enumerate() {
                let mapping = group
                    .as_mapping()
                    .with_context(|| format!("{field}[{}] 必须是配置对象", index + 1))?;
                let name = validate_entity_name(mapping, &mut entity_names, "全局策略组")?;
                let kind = mapping
                    .get("type")
                    .and_then(Value::as_str)
                    .with_context(|| format!("{field}[{}] 缺少策略组类型", index + 1))?;
                ensure!(
                    PROXY_GROUP_TYPES.contains(&kind),
                    "{field}[{}] 策略组类型不受支持：{kind}",
                    index + 1
                );
                let mut has_members = false;
                if let Some(proxies) = mapping.get("proxies")
                    && !proxies.is_null()
                {
                    let proxies = proxies
                        .as_sequence()
                        .with_context(|| format!("{field}[{}] proxies 必须是列表", index + 1))?;
                    for member in proxies {
                        let member = member.as_str().with_context(|| {
                            format!("{field}[{}] proxies 条目必须是字符串", index + 1)
                        })?;
                        ensure!(
                            !member.trim().is_empty() && !member.chars().any(char::is_control),
                            "{field}[{}] proxies 条目不能为空",
                            index + 1
                        );
                        ensure!(
                            member != name,
                            "{field}[{}] 策略组不能引用自身：{name}",
                            index + 1
                        );
                    }
                    has_members |= !proxies.is_empty();
                }
                if let Some(uses) = mapping.get("use")
                    && !uses.is_null()
                {
                    let uses = uses
                        .as_sequence()
                        .with_context(|| format!("{field}[{}] use 必须是列表", index + 1))?;
                    for provider in uses {
                        let provider = provider.as_str().with_context(|| {
                            format!("{field}[{}] use 条目必须是字符串", index + 1)
                        })?;
                        ensure!(
                            !provider.trim().is_empty() && !provider.chars().any(char::is_control),
                            "{field}[{}] use 条目不能为空",
                            index + 1
                        );
                    }
                    has_members |= !uses.is_empty();
                }
                let includes_all = [
                    "include-all",
                    "include-all-proxies",
                    "include-all-providers",
                ]
                .into_iter()
                .any(|flag| mapping.get(flag).and_then(Value::as_bool) == Some(true));
                ensure!(
                    has_members || includes_all,
                    "{field}[{}] 策略组至少需要配置 proxies、use 或 include-all",
                    index + 1
                );
            }
        }
        for (name, provider) in &parsed.rule_providers {
            validate_provider(name, provider, "全局规则集", true)?;
        }
        for (field, rules) in [
            ("prepend-rules", &parsed.prepend_rules),
            ("append-rules", &parsed.append_rules),
        ] {
            for (index, rule) in rules.iter().enumerate() {
                crate::rule_manager::parts(rule)
                    .with_context(|| format!("全局覆写 {field}[{}] 规则无效", index + 1))?;
            }
        }
        Ok(parsed)
    }

    pub fn route_exclusions(&self) -> &[String] {
        &self.tun.route_exclude_address
    }

    pub(super) fn has_tun_stack(&self) -> bool {
        self.tun.has_stack()
    }

    pub(super) fn apply_base(&self, map: &mut Mapping) -> Result<()> {
        self.tun.merge(map)?;
        if !self.hosts.is_empty() {
            let hosts = map
                .entry(Value::from("hosts"))
                .or_insert(Value::Mapping(Mapping::new()));
            if hosts.is_null() {
                *hosts = Value::Mapping(Mapping::new());
            }
            let hosts = hosts.as_mapping_mut().context("hosts 必须是配置对象")?;
            for (key, value) in &self.hosts {
                hosts.insert(key.clone(), value.clone());
            }
            map.insert(Value::from("use-hosts"), Value::from(true));
        }

        // Merge proxy-providers first so group `use` checks see them.
        if !self.proxy_providers.is_empty() {
            let mut providers = match map.remove("proxy-providers") {
                None | Some(Value::Null) => Mapping::new(),
                Some(Value::Mapping(providers)) => providers,
                _ => bail!("proxy-providers 必须是配置对象"),
            };
            for (name, provider) in &self.proxy_providers {
                ensure!(
                    !providers.contains_key(name),
                    "全局代理集合与订阅同名：{}",
                    name.as_str().unwrap_or_default()
                );
                providers.insert(name.clone(), provider.clone());
            }
            map.insert(Value::from("proxy-providers"), Value::Mapping(providers));
        }

        let has_proxy_edits = !self.prepend_proxies.is_empty()
            || !self.append_proxies.is_empty()
            || !self.prepend_proxy_groups.is_empty()
            || !self.append_proxy_groups.is_empty();
        if has_proxy_edits {
            let existing_names: BTreeSet<String> = ["proxies", "proxy-groups"]
                .into_iter()
                .filter_map(|key| map.get(key).and_then(Value::as_sequence))
                .flatten()
                .filter_map(|entry| entry.get("name").and_then(Value::as_str))
                .map(str::to_owned)
                .collect();
            for entry in self
                .prepend_proxies
                .iter()
                .chain(&self.append_proxies)
                .chain(&self.prepend_proxy_groups)
                .chain(&self.append_proxy_groups)
            {
                let name = entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                ensure!(
                    !existing_names.contains(name),
                    "全局节点或策略组与订阅同名：{name}"
                );
            }
            if !self.prepend_proxies.is_empty() || !self.append_proxies.is_empty() {
                let mut proxies = match map.remove("proxies") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Sequence(proxies)) => proxies,
                    _ => bail!("订阅 proxies 必须是节点列表"),
                };
                proxies.splice(..0, self.prepend_proxies.iter().cloned());
                proxies.extend(self.append_proxies.iter().cloned());
                map.insert(Value::from("proxies"), Value::Sequence(proxies));
            }
            if !self.prepend_proxy_groups.is_empty() || !self.append_proxy_groups.is_empty() {
                let mut groups = match map.remove("proxy-groups") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Sequence(groups)) => groups,
                    _ => bail!("订阅 proxy-groups 必须是策略组列表"),
                };
                groups.splice(..0, self.prepend_proxy_groups.iter().cloned());
                groups.extend(self.append_proxy_groups.iter().cloned());
                map.insert(Value::from("proxy-groups"), Value::Sequence(groups));
            }
            let targets: BTreeSet<_> = ["proxies", "proxy-groups"]
                .into_iter()
                .filter_map(|key| map.get(key).and_then(Value::as_sequence))
                .flatten()
                .filter_map(|entry| entry.get("name").and_then(Value::as_str))
                .chain(RESERVED_POLICIES.iter().copied())
                .collect();
            let provider_names: BTreeSet<_> = map
                .get("proxy-providers")
                .and_then(Value::as_mapping)
                .into_iter()
                .flatten()
                .filter_map(|(name, _)| name.as_str())
                .collect();
            for (field, groups) in [
                ("prepend-proxy-groups", &self.prepend_proxy_groups),
                ("append-proxy-groups", &self.append_proxy_groups),
            ] {
                for (index, group) in groups.iter().enumerate() {
                    let reference = || format!("{field}[{}]", index + 1);
                    if let Some(members) = group.get("proxies").and_then(Value::as_sequence) {
                        for member in members.iter().filter_map(Value::as_str) {
                            ensure!(
                                targets.contains(member),
                                "{} 引用的节点或策略组不存在：{member}",
                                reference()
                            );
                        }
                    }
                    if let Some(uses) = group.get("use").and_then(Value::as_sequence) {
                        for provider in uses.iter().filter_map(Value::as_str) {
                            ensure!(
                                provider_names.contains(provider),
                                "{} 引用的代理集合不存在：{provider}",
                                reference()
                            );
                        }
                    }
                }
            }
        }

        if self.rule_providers.is_empty()
            && self.prepend_rules.is_empty()
            && self.append_rules.is_empty()
        {
            return Ok(());
        }
        let mut providers = match map.remove("rule-providers") {
            None | Some(Value::Null) if self.rule_providers.is_empty() => None,
            None | Some(Value::Null) => Some(Mapping::new()),
            Some(Value::Mapping(providers)) => Some(providers),
            _ => bail!("rule-providers 必须是配置对象"),
        };
        if let Some(providers) = &mut providers {
            for (name, provider) in &self.rule_providers {
                ensure!(
                    !providers.contains_key(name),
                    "全局规则集与订阅同名：{}",
                    name.as_str().unwrap_or_default()
                );
                providers.insert(name.clone(), provider.clone());
            }
        }
        let mut combined = match map.remove("rules") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Sequence(rules)) => rules,
            _ => bail!("订阅 rules 必须是规则列表"),
        };
        let targets: BTreeSet<_> = ["proxies", "proxy-groups"]
            .into_iter()
            .filter_map(|key| map.get(key).and_then(Value::as_sequence))
            .flatten()
            .filter_map(|entry| entry.get("name").and_then(Value::as_str))
            .chain(RESERVED_POLICIES.iter().copied())
            .collect();
        for (key, rules) in [
            ("prepend-rules", &self.prepend_rules),
            ("append-rules", &self.append_rules),
        ] {
            for (index, rule) in rules.iter().enumerate() {
                let parts = crate::rule_manager::parts(rule)?;
                let reference = || format!("{key}[{}]", index + 1);
                if parts.kind == "SUB-RULE" {
                    ensure!(
                        map.get("sub-rules")
                            .and_then(|value| value.get(parts.policy))
                            .is_some(),
                        "{} 引用的子规则不存在：{}",
                        reference(),
                        parts.policy
                    );
                } else {
                    ensure!(
                        targets.contains(parts.policy),
                        "{} 引用的策略不存在：{}",
                        reference(),
                        parts.policy
                    );
                }
                if parts.kind == "RULE-SET" {
                    ensure!(
                        providers
                            .as_ref()
                            .is_some_and(|providers| providers.contains_key(parts.payload)),
                        "{} 引用的规则集不存在：{}",
                        reference(),
                        parts.payload
                    );
                }
            }
        }
        let fallback = combined
            .iter()
            .position(|rule| {
                rule.as_str()
                    .and_then(|text| text.split_once(','))
                    .is_some_and(|(kind, _)| kind.trim().eq_ignore_ascii_case("MATCH"))
            })
            .unwrap_or(combined.len());
        combined.splice(
            fallback..fallback,
            self.append_rules.iter().cloned().map(Value::from),
        );
        combined.splice(..0, self.prepend_rules.iter().cloned().map(Value::from));
        if let Some(providers) = providers {
            map.insert(Value::from("rule-providers"), Value::Mapping(providers));
        }
        if !combined.is_empty() {
            map.insert(Value::from("rules"), Value::Sequence(combined));
        }
        Ok(())
    }

    pub(super) fn apply_sniffer(&self, map: &mut Mapping) -> Result<()> {
        self.sniffer.merge(map)
    }

    pub(super) fn apply_dns(&self, map: &mut Mapping) -> Result<()> {
        self.dns.merge(map)
    }

    #[cfg(test)]
    pub(super) fn apply(&self, map: &mut Mapping) -> Result<()> {
        self.apply_base(map)?;
        self.apply_sniffer(map)?;
        self.apply_dns(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OVERRIDE: &str = "\
rule-providers:
  local: {type: inline, behavior: domain, payload: ['+.fixture.invalid']}
prepend-rules: ['RULE-SET,local,DIRECT']
append-rules: ['DOMAIN,tail.fixture.invalid,REJECT']";

    #[test]
    fn combines_global_rules_with_the_subscription_without_touching_builtin() {
        let settings = super::super::Settings::default();
        let overrides = GlobalOverride::parse(OVERRIDE).unwrap();
        for fallback in ["", "  - MATCH,DIRECT\n"] {
            let source = format!(
                "proxies: []\nrules:\n  - DOMAIN,origin.fixture.invalid,DIRECT\n{fallback}"
            );
            for builtin in [false, true] {
                let raw = super::super::runtime_config_with_override(
                    &source,
                    &settings,
                    None,
                    builtin,
                    Some(&overrides),
                )
                .unwrap();
                let mut rules = if builtin {
                    vec!["DOMAIN,origin.fixture.invalid,DIRECT"]
                } else {
                    vec![
                        "RULE-SET,local,DIRECT",
                        "DOMAIN,origin.fixture.invalid,DIRECT",
                        "DOMAIN,tail.fixture.invalid,REJECT",
                    ]
                };
                if !fallback.is_empty() {
                    rules.push("MATCH,DIRECT");
                }
                let output: Value = yaml_serde::from_str(&raw).unwrap();
                assert_eq!(output["rules"], yaml_serde::to_value(rules).unwrap());
                assert_eq!(output["rule-providers"].get("local").is_some(), !builtin);
            }
        }
    }

    #[test]
    fn rejects_invalid_content_and_conflicting_references() {
        for input in [
            "secret: unsafe",
            "prepend-rules: [MATCH]\nprepend-rules: []",
            "rule-providers:\n  local: {type: file, behavior: domain, path: ../private.yaml}",
            "rule-providers:\n  local: {type: file, behavior: domain, path: C:\\private.yaml}",
            "rule-providers:\n  local: {type: file, behavior: domain, path: /private.yaml}",
            "rule-providers:\n  local: {type: file, behavior: domain, path: config.yaml}",
            "rule-providers:\n  local: {type: http, behavior: domain, url: file:///private.yaml}",
        ] {
            assert!(GlobalOverride::parse(input).is_err(), "{input}");
        }
        assert!(GlobalOverride::parse(&" ".repeat(EDIT_LIMIT + 1)).is_err());
        let source = "\
proxies: []
rule-providers:
  local: {type: inline, behavior: domain, payload: ['+.fixture.invalid']}";
        for input in [
            OVERRIDE,
            "append-rules: ['DOMAIN,fixture.invalid,missing']",
            "append-rules: ['RULE-SET,missing,DIRECT']",
            "append-rules: ['SUB-RULE,(DOMAIN,fixture.invalid),missing']",
        ] {
            let mut map = super::super::parse_profile(source).unwrap();
            assert!(
                GlobalOverride::parse(input)
                    .unwrap()
                    .apply(&mut map)
                    .is_err()
            );
        }
    }

    #[test]
    fn refuses_a_stale_document_and_recovers_the_committed_document() {
        let root = tempfile::tempdir().unwrap();
        let store = Store {
            root: root.path().into(),
        };
        let missing = Document::read(&store, false).unwrap();
        let change = Change {
            text: OVERRIDE.into(),
            enabled: true,
            revision: missing.revision,
            expected_enabled: false,
        };
        assert!(change.checked(&store, false).is_ok());
        assert!(change.checked(&store, true).is_err());
        let path = store.root.join("merge.yaml");
        let mut transaction = crate::profile_transaction::Transaction::new(&store.root).unwrap();
        transaction.stage(&path, change.text.as_bytes()).unwrap();
        transaction.prepare().unwrap();
        transaction.commit().unwrap();
        crate::profile_transaction::recover(&store.root).unwrap();
        assert_eq!(Document::read(&store, true).unwrap().text, OVERRIDE);
        assert!(
            GlobalOverride::applied(&store, true, false)
                .unwrap()
                .is_some()
        );
        assert!(
            GlobalOverride::applied(&store, true, true)
                .unwrap()
                .is_none()
        );
        assert!(
            GlobalOverride::applied(&store, false, false)
                .unwrap()
                .is_none()
        );
        assert!(change.checked(&store, false).is_err());
    }

    #[test]
    fn builtin_templates_are_valid_overrides() {
        for kind in [
            "route-exclude",
            "rule-set",
            "hosts",
            "dns",
            "proxy",
            "tun-sniffer",
        ] {
            let snippet = template_snippet(kind).expect(kind);
            GlobalOverride::parse(snippet).expect(kind);
        }
        assert!(template_snippet("unknown").is_none());
    }

    #[test]
    fn merges_hosts_dns_sniffer_proxies_and_groups_and_skips_builtin() {
        let source = "\
hosts:
  keep.example: 192.0.2.1
  override.example: 192.0.2.2
dns:
  enable: true
  nameserver: ['https://old.example/dns-query']
  nameserver-policy:
    '+.keep.example': '192.0.2.53'
    '+.override.example': '192.0.2.54'
    '+.qq.com': '192.0.2.55'
  fake-ip-filter: ['+.existing.example']
sniffer:
  skip-domain: ['+.sub-skip.example']
  force-domain: ['+.*']
proxies:
  - {name: Origin, type: socks5, server: 192.0.2.10, port: 1080}
proxy-providers:
  SubFeed: {type: file, path: providers/sub.yaml}
proxy-groups:
  - {name: Main, type: select, proxies: [Origin, DIRECT]}
rules:
  - DOMAIN,origin.example,Main
  - MATCH,Main
";
        let overlay = GlobalOverride::parse(
            "\
hosts:
  override.example: 198.51.100.2
  '*.corp.example': ['198.51.100.10', '2001:db8::10']
dns:
  nameserver-policy:
    '+.override.example': '198.51.100.53'
    '+.corp.example': ['198.51.100.54', '2001:db8::54']
  fake-ip-filter: ['+.EXISTING.example', '+.corp.example']
  nameserver: ['https://new.example/dns-query']
  default-nameserver: ['223.5.5.5']
  direct-nameserver: ['https://direct.example/dns-query']
sniffer:
  skip-domain: ['+.SUB-SKIP.example', '+.custom-skip.example']
  force-domain: ['+.custom-force.example', '+.CUSTOM-FORCE.example']
proxy-providers:
  ExtraFeed:
    type: inline
    payload:
      - {name: InlineNode, type: socks5, server: 198.51.100.30, port: 1080}
prepend-proxies:
  - {name: HeadNode, type: socks5, server: 198.51.100.20, port: 1080}
append-proxies:
  - {name: TailNode, type: http, server: 198.51.100.21, port: 8080}
prepend-proxy-groups:
  - {name: CustomSelect, type: select, proxies: [HeadNode, Origin, TailNode, DIRECT], use: [ExtraFeed, SubFeed]}
append-proxy-groups:
  - {name: AutoAll, type: url-test, include-all: true, url: 'https://www.gstatic.com/generate_204', interval: 300}
prepend-rules:
  - DOMAIN,head.example,CustomSelect
append-rules:
  - DOMAIN,tail.example,TailNode
",
        )
        .unwrap();
        let settings = super::super::Settings::default();
        let rendered: Value = yaml_serde::from_str(
            &super::super::runtime_config_with_override(
                source,
                &settings,
                None,
                false,
                Some(&overlay),
            )
            .unwrap(),
        )
        .unwrap();

        // hosts + use-hosts
        assert_eq!(rendered["use-hosts"], true);
        assert_eq!(rendered["hosts"]["keep.example"], "192.0.2.1");
        assert_eq!(rendered["hosts"]["override.example"], "198.51.100.2");
        assert_eq!(rendered["hosts"]["*.corp.example"][1], "2001:db8::10");

        // dns override + WeChat IPv4-only + Fake-IP exclusions
        assert_eq!(
            rendered["dns"]["nameserver"],
            yaml_serde::to_value(["https://new.example/dns-query"]).unwrap()
        );
        assert_eq!(
            rendered["dns"]["default-nameserver"],
            yaml_serde::to_value(["223.5.5.5"]).unwrap()
        );
        assert_eq!(
            rendered["dns"]["direct-nameserver"],
            yaml_serde::to_value(["https://direct.example/dns-query"]).unwrap()
        );
        assert_eq!(
            rendered["dns"]["nameserver-policy"]["+.keep.example"],
            "192.0.2.53"
        );
        assert_eq!(
            rendered["dns"]["nameserver-policy"]["+.override.example"],
            "198.51.100.53"
        );
        assert_eq!(
            rendered["dns"]["nameserver-policy"]["+.corp.example"][0],
            "198.51.100.54"
        );
        assert_eq!(
            rendered["dns"]["nameserver-policy"]["+.weixin.qq.com"],
            "192.0.2.55#disable-ipv6=true"
        );
        let filters: Vec<_> = rendered["dns"]["fake-ip-filter"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(
            filters
                .iter()
                .filter(|v| v.eq_ignore_ascii_case("+.existing.example"))
                .count(),
            1
        );
        assert!(filters.contains(&"+.corp.example"));
        assert!(filters.contains(&"+.tailscale.com"));

        // sniffer: subscription force-domain cleared, override force/skip merged & deduped
        assert_eq!(
            rendered["sniffer"]["skip-domain"],
            yaml_serde::to_value(["+.sub-skip.example", "+.custom-skip.example"]).unwrap()
        );
        assert_eq!(
            rendered["sniffer"]["force-domain"],
            yaml_serde::to_value(["+.custom-force.example"]).unwrap()
        );

        // proxies / proxy-groups / proxy-providers / rules + UDP propagation
        let proxies = rendered["proxies"].as_sequence().unwrap();
        assert_eq!(proxies[0]["name"], "HeadNode");
        assert_eq!(proxies[1]["name"], "Origin");
        assert_eq!(proxies[2]["name"], "TailNode");
        assert_eq!(proxies[0]["udp"], true);
        let groups = rendered["proxy-groups"].as_sequence().unwrap();
        assert_eq!(groups[0]["name"], "CustomSelect");
        assert_eq!(groups[1]["name"], "Main");
        assert_eq!(groups[2]["name"], "AutoAll");
        assert!(rendered["proxy-providers"].get("ExtraFeed").is_some());
        assert_eq!(
            rendered["rules"],
            yaml_serde::to_value([
                "DOMAIN,head.example,CustomSelect",
                "DOMAIN,origin.example,Main",
                "DOMAIN,tail.example,TailNode",
                "MATCH,Main",
            ])
            .unwrap()
        );

        // Builtin profile skips the override completely.
        let builtin: Value = yaml_serde::from_str(
            &super::super::runtime_config_with_override(
                source,
                &settings,
                None,
                true,
                Some(&overlay),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(builtin.get("use-hosts").is_none());
        assert_eq!(builtin["hosts"]["override.example"], "192.0.2.2");
        assert_eq!(builtin["proxies"].as_sequence().unwrap().len(), 1);
        assert!(
            builtin["sniffer"]["force-domain"]
                .as_sequence()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn dns_fake_ip_filter_override_coexists_with_whitelist_and_rule_modes() {
        let settings = super::super::Settings::default();
        let whitelist_source = "\
proxies: []
dns:
  enable: true
  nameserver: ['https://old.example/dns-query']
  fake-ip-filter-mode: whitelist
  fake-ip-filter: ['+.sub.example']
";
        let whitelist_override =
            GlobalOverride::parse("dns: {fake-ip-filter: ['+.override.example']}").unwrap();
        let rendered: Value = yaml_serde::from_str(
            &super::super::runtime_config_with_override(
                whitelist_source,
                &settings,
                None,
                false,
                Some(&whitelist_override),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(rendered["dns"]["fake-ip-filter-mode"], "rule");
        let payload = rendered["rule-providers"]["COR-FakeIP-Whitelist"]["payload"]
            .as_sequence()
            .unwrap();
        assert!(payload.contains(&Value::from("+.sub.example")));
        assert!(payload.contains(&Value::from("+.override.example")));

        let rule_source = "\
proxies: []
dns:
  enable: true
  nameserver: ['https://old.example/dns-query']
  fake-ip-filter-mode: rule
  fake-ip-filter: ['DOMAIN-SUFFIX,sub.example,real-ip', 'MATCH,fake-ip']
";
        let rule_override =
            GlobalOverride::parse("dns: {fake-ip-filter: ['DOMAIN-SUFFIX,corp.example,real-ip']}")
                .unwrap();
        let rendered: Value = yaml_serde::from_str(
            &super::super::runtime_config_with_override(
                rule_source,
                &settings,
                None,
                false,
                Some(&rule_override),
            )
            .unwrap(),
        )
        .unwrap();
        let filters: Vec<_> = rendered["dns"]["fake-ip-filter"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(filters.contains(&"DOMAIN-SUFFIX,tailscale.com,real-ip"));
        assert!(filters.contains(&"DOMAIN-SUFFIX,corp.example,real-ip"));
    }

    #[test]
    fn node_dns_override_only_changes_node_resolution() {
        let render = |dns: &str, overlay: &str| -> Value {
            let overlay = GlobalOverride::parse(overlay).unwrap();
            let raw = super::super::runtime_config_with_override(
                &format!("proxies: []\ndns: {dns}\n"),
                &super::super::Settings::default(),
                None,
                false,
                Some(&overlay),
            )
            .unwrap();
            yaml_serde::from_str::<Value>(&raw).unwrap()["dns"].clone()
        };
        let yaml = |raw: &str| yaml_serde::from_str::<Value>(raw).unwrap();
        let plain = "{enable: true, nameserver: [223.5.5.5], nameserver-policy: {'+.node.example': 192.0.2.53}}";
        let baseline = render(plain, "{}");
        assert!(baseline.get("proxy-server-nameserver").is_none());
        assert!(baseline.get("proxy-server-nameserver-policy").is_none());

        // The subscription's split DNS keeps applying to node names.
        let mut dns = render(
            plain,
            "dns: {proxy-server-nameserver: ['https://doh.example/dns-query']}",
        );
        assert_eq!(
            dns["proxy-server-nameserver"],
            yaml("['https://doh.example/dns-query']")
        );
        assert_eq!(
            dns["proxy-server-nameserver-policy"],
            yaml("{'+.node.example': 192.0.2.53}")
        );
        // Every other DNS setting matches the output without the override.
        let fields = dns.as_mapping_mut().unwrap();
        fields.remove("proxy-server-nameserver");
        fields.remove("proxy-server-nameserver-policy");
        assert_eq!(dns, baseline);

        // A policy on its own still needs a resolver for the remaining nodes.
        let dns = render(
            plain,
            "dns: {proxy-server-nameserver-policy: {'+.other.example': ['https://doh.example/dns-query']}}",
        );
        assert_eq!(dns["proxy-server-nameserver"], yaml("[223.5.5.5]"));
        assert_eq!(
            dns["proxy-server-nameserver-policy"],
            yaml(
                "{'+.node.example': 192.0.2.53, '+.other.example': ['https://doh.example/dns-query']}"
            )
        );

        // A dedicated subscription resolver never used the general policy.
        let dedicated = "{enable: true, nameserver: [223.5.5.5], nameserver-policy: {'+.node.example': 192.0.2.53}, proxy-server-nameserver: [192.0.2.54]}";
        let dns = render(dedicated, "dns: {proxy-server-nameserver: [192.0.2.55]}");
        assert_eq!(dns["proxy-server-nameserver"], yaml("[192.0.2.55]"));
        assert!(dns.get("proxy-server-nameserver-policy").is_none());
        let dns = render(
            dedicated,
            "dns: {proxy-server-nameserver-policy: {'+.other.example': 192.0.2.56}}",
        );
        assert_eq!(dns["proxy-server-nameserver"], yaml("[192.0.2.54]"));
        assert_eq!(
            dns["proxy-server-nameserver-policy"],
            yaml("{'+.other.example': 192.0.2.56}")
        );
    }

    #[test]
    fn claude_protection_overrides_hosts_dns_sniffer_and_tun_exclusions() {
        let profile_id = uuid::Uuid::new_v4().to_string();
        let source = "\
proxies:
  - {name: SafeNode, type: socks5, server: 192.0.2.10, port: 1080}
rules:
  - MATCH,SafeNode
";
        let overlay = GlobalOverride::parse(
            "\
hosts:
  claude.ai: 198.51.100.1
dns:
  nameserver: ['https://custom.example/dns-query']
  nameserver-policy:
    '+.claude.ai': '198.51.100.53'
  direct-nameserver: ['223.5.5.5']
  proxy-server-nameserver: ['https://node.example/dns-query#SafeNode']
sniffer:
  force-domain: ['+.claude.ai']
  skip-domain: ['+.anthropic.com']
tun:
  route-exclude-address: ['192.0.2.0/24']
",
        )
        .unwrap();
        let mut settings = super::super::Settings {
            active_profile: Some(profile_id.clone()),
            ..Default::default()
        };
        settings.claude_protection = Some(
            crate::protection::Protection::new(
                profile_id,
                "SafeNode".into(),
                crate::protection::Previous {
                    mode: "rule".into(),
                    proxy_mode: crate::model::ProxyMode::Tun,
                    selectors: vec![],
                },
            )
            .into(),
        );
        let rendered: Value = yaml_serde::from_str(
            &super::super::runtime_config_with_override(
                source,
                &settings,
                None,
                false,
                Some(&overlay),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(rendered.get("hosts").is_none());
        assert_eq!(rendered["use-hosts"], false);
        assert!(
            rendered["sniffer"]["force-domain"]
                .as_sequence()
                .unwrap()
                .is_empty()
        );
        assert!(
            !rendered["sniffer"]["skip-domain"]
                .as_sequence()
                .unwrap()
                .contains(&Value::from("+.anthropic.com"))
        );
        assert!(rendered["dns"].get("direct-nameserver").is_none());
        // Node lookups keep the chosen resolver but never depend on the node.
        assert_eq!(
            rendered["dns"]["proxy-server-nameserver"],
            yaml_serde::to_value(["https://node.example/dns-query#DIRECT"]).unwrap()
        );
        assert!(
            rendered["dns"]["nameserver-policy"]
                .get("+.claude.ai")
                .is_none()
        );
        assert!(rendered["tun"].get("route-exclude-address").is_none());
    }

    #[test]
    fn rejects_forbidden_fields_and_invalid_extended_override_values() {
        for input in [
            "listeners: [{name: bad, type: mixed, port: 7890}]",
            "tunnels: ['tcp,127.0.0.1:8080,example.com:80']",
            "external-controller: 0.0.0.0:9090",
            "external-controller-tls: 0.0.0.0:9443",
            "secret: leaked",
            "mixed-port: 7890",
            "allow-lan: true",
            "iptables: {enable: true}",
            "ntp: {write-to-system: true}",
            "script: {code: 'function main() {}'}",
            "dns: {listen: '0.0.0.0:53'}",
            "dns: {enable: false}",
            "dns: {ipv6: false}",
            "dns: {enhanced-mode: redir-host}",
            "sniffer: {override-destination: true}",
            "hosts: {'bad host': '192.0.2.1'}",
            "hosts: {'ok.example': 'not-an-ip'}",
            "hosts: {'ok.example': []}",
            "hosts: {'<<': '192.0.2.1'}",
            "dns: {nameserver-policy: {'+.a.example': ''}}",
            "dns: {nameserver: ['']}",
            "dns: {proxy-server-nameserver: ['']}",
            "dns: {proxy-server-nameserver-policy: {'+.a.example': []}}",
            "dns: {proxy-server-nameserver-policy: {'<<': '192.0.2.53'}}",
            "sniffer: {skip-domain: ['has space']}",
            "proxy-providers:\n  p: {type: file, path: /etc/passwd}",
            "proxy-providers:\n  p: {type: file, path: ../outside.yaml}",
            "proxy-providers:\n  p: {type: http, url: ftp://example.invalid/p.yaml}",
            "proxy-providers:\n  p: {type: inline, payload: [{name: n, type: unknown}]}",
            "prepend-proxies: [{name: DIRECT, type: socks5, server: 192.0.2.1, port: 1080}]",
            "prepend-proxies: [{name: Dup, type: socks5}, {name: Dup, type: http}]",
            "prepend-proxies: [{name: BadType, type: unknown-proto}]",
            "prepend-proxy-groups: [{name: SelfLoop, type: select, proxies: [SelfLoop]}]",
            "prepend-proxy-groups: [{name: EmptyGroup, type: select}]",
            "prepend-proxy-groups: [{name: BadType, type: custom, proxies: [DIRECT]}]",
        ] {
            assert!(
                GlobalOverride::parse(input).is_err(),
                "should reject: {input}"
            );
        }

        let source = "\
proxies:
  - {name: Origin, type: socks5, server: 192.0.2.1, port: 1080}
proxy-providers:
  SubFeed: {type: file, path: providers/sub.yaml}
";
        for conflict in [
            "proxy-providers:\n  SubFeed: {type: file, path: providers/dup.yaml}",
            "prepend-proxies: [{name: Origin, type: socks5, server: 192.0.2.2, port: 1080}]",
            "prepend-proxy-groups: [{name: Origin, type: select, proxies: [DIRECT]}]",
            "prepend-proxy-groups: [{name: MissingRef, type: select, proxies: [NoSuchNode]}]",
            "prepend-proxy-groups: [{name: MissingFeed, type: select, use: [NoSuchFeed]}]",
        ] {
            let mut map = super::super::parse_profile(source).unwrap();
            assert!(
                GlobalOverride::parse(conflict)
                    .unwrap()
                    .apply(&mut map)
                    .is_err(),
                "should fail on merge: {conflict}"
            );
        }
    }
}
