//! Keep WeChat DNS IPv4-only without changing routing or disabling IPv6 for other clients.
use super::{Mapping, Value};

const SUFFIXES: [&str; 4] = [
    "+.weixin.qq.com",
    "+.wx.qq.com",
    "+.weixin.com",
    "+.wechat.com",
];

fn wechat_domain(key: &str) -> bool {
    SUFFIXES
        .iter()
        .any(|suffix| key == &suffix[2..] || key.ends_with(&suffix[1..]))
}

// mihomo parses DNS parameters after the proxy/interface in the URL fragment.
// Reuse the effective resolver, including any protection route, instead of
// redirecting these queries to a hard-coded public or system resolver.
fn ipv4_server(server: &str) -> Option<String> {
    let (address, options) = server.split_once('#').unwrap_or((server, ""));
    let mut result = match address {
        "system" | "dhcp://system" => "system://".to_owned(),
        // mihomo includes the literal fragment in the DHCP interface name.
        s if s.starts_with("dhcp://") => return None,
        s if s.parse::<std::net::Ipv6Addr>().is_ok() => format!("[{s}]"),
        s => s.to_owned(),
    };
    result.push('#');
    for option in options.split('&') {
        if !option.is_empty() && !option.starts_with("disable-ipv6=") {
            result.push_str(option);
            result.push('&');
        }
    }
    result.push_str("disable-ipv6=true");
    Some(result)
}

fn ipv4_servers(servers: &Value) -> Option<Value> {
    match servers {
        Value::String(server) => ipv4_server(server).map(Value::String),
        Value::Sequence(list) if !list.is_empty() => list
            .iter()
            .map(|server| ipv4_server(server.as_str()?).map(Value::String))
            .collect::<Option<Vec<_>>>()
            .map(Value::Sequence),
        _ => None,
    }
}

pub(super) fn apply(dns: &mut Mapping, exclusions: &mut Vec<&str>) {
    if dns.get("ipv6").and_then(Value::as_bool) != Some(true) {
        return;
    }
    let Some(servers) = dns.get("nameserver") else {
        return;
    };
    let empty = Mapping::new();
    let original = match dns.get("nameserver-policy") {
        Some(Value::Mapping(policy)) => policy,
        None | Some(Value::Null) => &empty,
        _ => return,
    };
    let mut policy = Mapping::new();
    // Keep rule-set/geosite priority and user-chosen resolvers. Only split
    // ordinary comma lists if some of their domains need a different answer.
    for (key, value) in original {
        let Some(name) = key.as_str() else { return };
        let name = name.to_ascii_lowercase();
        if name.contains(':') || !name.split(',').map(str::trim).any(wechat_domain) {
            policy.insert(key.clone(), value.clone());
            continue;
        }
        for domain in name.split(',').map(str::trim).filter(|d| !d.is_empty()) {
            let filtered = wechat_domain(domain).then(|| ipv4_servers(value)).flatten();
            policy.insert(domain.into(), filtered.unwrap_or_else(|| value.clone()));
        }
    }
    // A fake IPv6 pool answers before nameserver-policy. Without that pool,
    // fake-ip already gives an empty AAAA reply and can retain its IPv4 mapping.
    let fake_v6 = dns
        .get("fake-ip-range6")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    for suffix in SUFFIXES {
        let inherited = original
            .iter()
            .filter_map(|(key, value)| {
                let name = key.as_str()?.to_ascii_lowercase();
                if name.contains(':') {
                    return None;
                }
                name.split(',')
                    .filter_map(|domain| domain.strip_prefix("+."))
                    .filter(|parent| suffix.ends_with(&format!(".{parent}")))
                    .map(|parent| (parent.len(), value))
                    .max_by_key(|(len, _)| *len)
            })
            .max_by_key(|(len, _)| *len);
        let Some(filtered) = ipv4_servers(inherited.map_or(servers, |(_, value)| value)) else {
            continue;
        };
        policy.insert(suffix.into(), filtered);
        if fake_v6 {
            exclusions.push(suffix);
        }
    }
    if !policy.is_empty() {
        dns.insert("nameserver-policy".into(), Value::Mapping(policy));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Settings, runtime_config};

    fn config(extra: &str, settings: Settings) -> Value {
        let raw = format!(
            "proxies: []\nrules: ['MATCH,DIRECT']\ndns:\n  enable: true\n  nameserver: [system, '2001:db8::1']\n{extra}"
        );
        yaml_serde::from_str(&runtime_config(&raw, &settings).unwrap()).unwrap()
    }

    #[test]
    fn keep_resolvers_and_routes_without_broadening_suffixes() {
        let cfg = config(
            "  nameserver-policy:\n    'geosite:example,other': system\n    '+.qq.com,+.other.com': 'https://dns.test/query#via&h3=true'\n    ' LOGIN.WeChat.com , notwechat.com ': '1.1.1.1#disable-ipv6=false'\n    '+.wx.qq.com': '9.9.9.9'\n",
            Settings::default(),
        );
        let mut dns = cfg["dns"].as_mapping().unwrap().clone();
        let policy = &dns["nameserver-policy"];
        assert_eq!(
            policy["+.weixin.qq.com"],
            "https://dns.test/query#via&h3=true&disable-ipv6=true"
        );
        assert_eq!(policy["+.wx.qq.com"], "9.9.9.9#disable-ipv6=true");
        assert_eq!(
            policy["+.qq.com,+.other.com"],
            "https://dns.test/query#via&h3=true"
        );
        assert_eq!(policy["login.wechat.com"], "1.1.1.1#disable-ipv6=true");
        assert_eq!(policy["notwechat.com"], "1.1.1.1#disable-ipv6=false");
        assert_eq!(policy["+.wechat.com"][0], "system://#disable-ipv6=true");
        assert_eq!(policy["+.wechat.com"][1], "[2001:db8::1]#disable-ipv6=true");
        assert_eq!(
            policy.as_mapping().unwrap().keys().next().unwrap(),
            "geosite:example,other"
        );
        assert_eq!(cfg["ipv6"], true);
        assert_eq!(cfg["rules"][0], "MATCH,DIRECT");
        apply(&mut dns, &mut vec![]);
        assert_eq!(dns, cfg["dns"].as_mapping().unwrap().clone());
    }

    #[test]
    fn leave_unmanaged_dns_and_interface_specific_dhcp_alone() {
        for settings in [
            Settings {
                ipv6: false,
                ..Default::default()
            },
            Settings {
                dns_override: false,
                ..Default::default()
            },
        ] {
            assert!(config("", settings)["dns"]["nameserver-policy"].is_null());
        }
        assert!(ipv4_server("dhcp://en0").is_none());
        assert_eq!(ipv4_server("dhcp://system"), ipv4_server("system"));
    }

    #[test]
    fn bypass_synthetic_answers_only_with_an_ipv6_pool() {
        for mode in ["blacklist", "whitelist", "rule"] {
            for pool in ["", "  fake-ip-range6: 'fdfe:dead:beef::/64'\n"] {
                let cfg = config(
                    &format!("{pool}  fake-ip-filter-mode: {mode}\n"),
                    Settings::default(),
                );
                let entries = cfg["dns"]["fake-ip-filter"].as_sequence().unwrap();
                for domain in SUFFIXES {
                    let filter = if mode == "blacklist" {
                        domain.to_owned()
                    } else {
                        format!("DOMAIN-SUFFIX,{},real-ip", &domain[2..])
                    };
                    assert_eq!(entries.contains(&Value::from(filter)), !pool.is_empty());
                }
            }
        }
    }
}
