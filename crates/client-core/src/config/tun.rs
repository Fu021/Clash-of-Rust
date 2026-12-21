use super::{Mapping, Value};
use anyhow::{Context, Result, ensure};
use std::net::IpAddr;

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct Override {
    pub(super) route_exclude_address: Vec<String>,
    pub(super) mtu: Option<u16>,
    pub(super) stack: Option<String>,
}

// Compare network prefixes, including equivalent IPv6 spelling and host bits.
fn prefix(value: &str) -> Option<(IpAddr, u8)> {
    let (address, length) = value.split_once('/')?;
    if !length.bytes().all(|b| b.is_ascii_digit()) || (length.starts_with('0') && length.len() > 1)
    {
        return None;
    }
    let length = length.parse::<u8>().ok()?;
    let network = match address.parse().ok()? {
        IpAddr::V4(ip) if length <= 32 => {
            IpAddr::V4((ip.to_bits() & !(u32::MAX.checked_shr(length.into()).unwrap_or(0))).into())
        }
        IpAddr::V6(ip) if length <= 128 => {
            IpAddr::V6((ip.to_bits() & !(u128::MAX.checked_shr(length.into()).unwrap_or(0))).into())
        }
        _ => return None,
    };
    Some((network, length))
}

impl Override {
    pub(super) fn has_stack(&self) -> bool {
        self.stack.is_some()
    }

    pub(super) fn validate(&self) -> Result<()> {
        for (i, address) in self.route_exclude_address.iter().enumerate() {
            ensure!(
                prefix(address).is_some(),
                "tun.route-exclude-address 第 {} 项需要 IPv4 或 IPv6 CIDR",
                i + 1
            );
        }
        if let Some(mtu) = self.mtu {
            ensure!(
                (576..=65535).contains(&mtu),
                "tun.mtu 需要在 576 到 65535 之间"
            );
        }
        if let Some(stack) = &self.stack {
            ensure!(
                matches!(stack.as_str(), "system" | "gvisor" | "mixed"),
                "tun.stack 仅支持 system、gvisor 或 mixed"
            );
        }
        Ok(())
    }

    pub(super) fn merge(&self, map: &mut Mapping) -> Result<()> {
        if self.route_exclude_address.is_empty() && self.mtu.is_none() && self.stack.is_none() {
            return Ok(());
        }
        let tun = map
            .entry("tun".into())
            .or_insert(Value::Mapping(Mapping::new()));
        if tun.is_null() {
            *tun = Value::Mapping(Mapping::new());
        }
        let tun = tun.as_mapping_mut().context("tun 必须是配置对象")?;
        if !self.route_exclude_address.is_empty() {
            let routes = tun
                .entry("route-exclude-address".into())
                .or_insert(Value::Sequence(Vec::new()));
            if routes.is_null() {
                *routes = Value::Sequence(Vec::new());
            }
            let routes = routes
                .as_sequence_mut()
                .context("tun.route-exclude-address 必须是列表")?;
            let mut seen: std::collections::BTreeSet<_> =
                routes.iter().filter_map(|v| prefix(v.as_str()?)).collect();
            for entry in &self.route_exclude_address {
                let network = prefix(entry).context("tun.route-exclude-address 需要 CIDR")?;
                if seen.insert(network) {
                    routes.push(Value::from(entry.clone()));
                }
            }
        }
        if let Some(mtu) = self.mtu {
            tun.insert(Value::from("mtu"), Value::from(mtu));
        }
        if let Some(stack) = &self.stack {
            tun.insert(Value::from("stack"), Value::from(stack.clone()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Settings, overrides::GlobalOverride, runtime_config_with_override};

    #[test]
    fn merge_preserves_subscription_exclusions_and_ignores_builtin() {
        let raw = "proxies: []\ntun: {mtu: 1400, route-exclude-address: ['10.0.0.0/8', 'fd7a:115c:a1e0::/48']}\n";
        let overlay = GlobalOverride::parse("tun:\n  route-exclude-address: ['fd7a:115c:a1e0:0::/48', '100.64.0.0/10', '100.64.0.0/10', '2001:db8::/32']").unwrap();
        for (builtin, enabled) in [(false, false), (false, true), (true, true)] {
            let rendered = runtime_config_with_override(
                raw,
                &Settings::default(),
                None,
                builtin,
                enabled.then_some(&overlay),
            )
            .unwrap();
            let parsed: Value = yaml_serde::from_str(&rendered).unwrap();
            let tun = &parsed["tun"];
            let mut expected = vec!["10.0.0.0/8", "fd7a:115c:a1e0::/48"];
            if enabled && !builtin {
                expected.extend(["100.64.0.0/10", "2001:db8::/32"]);
            }
            assert_eq!(
                tun["route-exclude-address"],
                yaml_serde::to_value(expected).unwrap()
            );
            assert!(tun.get("route-address").is_none());
            assert_eq!(tun["mtu"], 1400);
            assert_eq!(tun["auto-route"], true);
            assert_eq!(tun["enable"], false);
            assert!(parsed.get("rules").is_none());
        }
    }

    #[test]
    fn empty_override_preserves_defaults_and_explicit_routes_are_optional() {
        let settings = Settings::default();
        for source in [
            "proxies: []",
            "proxies: []\ntun: null",
            "proxies: []\ntun: {route-exclude-address: null}",
        ] {
            let render = |text| {
                let overlay = GlobalOverride::parse(text).unwrap();
                let raw =
                    runtime_config_with_override(source, &settings, None, false, Some(&overlay))
                        .unwrap();
                yaml_serde::from_str::<Value>(&raw).unwrap()
            };
            let defaults = render("");
            assert!(defaults["tun"]["route-address"].is_null());
            assert!(defaults["tun"]["route-exclude-address"].is_null());
            let custom = render("tun: {route-exclude-address: ['192.0.2.0/24']}");
            assert_eq!(custom["tun"]["route-exclude-address"][0], "192.0.2.0/24");
        }
    }

    #[test]
    fn rejects_invalid_exclusions_and_unmanaged_tun_keys() {
        let error = GlobalOverride::parse("tun: {route-exclude-address: ['192.0.2.0/24', 'bad']}")
            .err()
            .unwrap();
        assert!(
            crate::error_message::localize(&error.to_string(), crate::config::Language::English)
                .contains("entry 2")
        );
        for input in [
            "enable: true",
            "file-descriptor: 4",
            "route-exclude-address: 42",
            "route-exclude-address: [example.org]",
            "route-exclude-address: ['10.0.0.0/33']",
            "route-exclude-address: ['fd00::/129']",
            "mtu: 575",
            "mtu: 0",
            "mtu: 70000",
            "stack: mips",
            "stack: invalid",
        ] {
            assert!(
                GlobalOverride::parse(&format!("tun:\n  {input}")).is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn merges_tun_mtu_and_stack_override_while_preserving_default_stack_otherwise() {
        let source = "proxies: []\ntun: {mtu: 1400, stack: gvisor}\n";
        let settings = Settings::default();
        let no_stack = GlobalOverride::parse("tun: {mtu: 1280}").unwrap();
        let rendered: Value = yaml_serde::from_str(
            &runtime_config_with_override(source, &settings, None, false, Some(&no_stack)).unwrap(),
        )
        .unwrap();
        assert_eq!(rendered["tun"]["mtu"], 1280);
        assert_eq!(rendered["tun"]["stack"], "mips");

        for stack in ["system", "gvisor", "mixed"] {
            let overlay =
                GlobalOverride::parse(&format!("tun: {{mtu: 1350, stack: {stack}}}")).unwrap();
            let rendered: Value = yaml_serde::from_str(
                &runtime_config_with_override(source, &settings, None, false, Some(&overlay))
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(rendered["tun"]["mtu"], 1350);
            assert_eq!(rendered["tun"]["stack"], stack);
            let builtin: Value = yaml_serde::from_str(
                &runtime_config_with_override(source, &settings, None, true, Some(&overlay))
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(builtin["tun"]["mtu"], 1400);
            assert_eq!(builtin["tun"]["stack"], "mips");
        }
    }
}
