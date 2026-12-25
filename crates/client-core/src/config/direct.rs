//! Core configuration while the proxy is off in the app. Programs still using
//! the local port must behave as if they connected by themselves, so names are
//! resolved the way the system does it and nothing from the profile applies.
use super::{Mapping, Value};
use anyhow::{Context, Result};

pub(super) fn apply(map: &mut Mapping) -> Result<()> {
    for key in ["hosts", "interface-name", "routing-mark"] {
        map.remove(Value::from(key));
    }
    // Programs outside the core are not affected by the client's IPv6 switch.
    map.insert(Value::from("ipv6"), Value::from(true));
    let dns = map
        .get_mut(Value::from("dns"))
        .and_then(Value::as_mapping_mut)
        .context("DNS 配置缺失")?;
    let system = || Value::Sequence(vec![Value::from("system")]);
    if dns.get(Value::from("enable")).and_then(Value::as_bool) != Some(true) {
        *dns = Mapping::new();
        dns.insert(Value::from("enable"), Value::from(true));
        dns.insert(Value::from("enhanced-mode"), Value::from("redir-host"));
        dns.insert(Value::from("nameserver"), system());
    }
    // Only names of direct connections change. Latency tests still need the
    // profile's own resolvers to find its nodes.
    dns.insert(Value::from("direct-nameserver"), system());
    for (key, value) in [
        ("direct-nameserver-follow-policy", false),
        ("use-system-hosts", true),
        ("ipv6", true),
    ] {
        dns.insert(Value::from(key), Value::from(value));
    }
    Ok(())
}
