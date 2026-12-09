//! The header represents the default route, since rule mode can route individual
//! connections through different groups. Resolve groups to their selected leaf.
use crate::{api::Proxies, rule_manager::parts};
use anyhow::Result;
use std::collections::BTreeMap;
use yaml_serde::Value;

pub const MAX_DEPTH: usize = 16;
pub fn root(raw: &str) -> Result<String> {
    // This is the validated runtime configuration, whose size limit is higher
    // than the original subscription's after serialization and rule additions.
    let map: yaml_serde::Mapping = yaml_serde::from_str(raw)?;
    if let Some(Value::Sequence(rules)) = map.get(Value::from("rules")) {
        for rule in rules.iter().filter_map(Value::as_str) {
            if let Ok(rule) = parts(rule)
                && rule.kind == "MATCH"
            {
                return Ok(rule.policy.to_owned());
            }
        }
    }
    if let Some(Value::Sequence(groups)) = map.get(Value::from("proxy-groups")) {
        for group in groups {
            if let Some(name) = group.get("name").and_then(Value::as_str) {
                return Ok(name.to_owned());
            }
        }
    }
    Ok("DIRECT".into())
}
pub fn start<'a>(mode: &str, default: &'a str) -> &'a str {
    match mode {
        "direct" => "DIRECT",
        "global" => "GLOBAL",
        _ => default,
    }
}
pub fn terminal(name: &str) -> bool {
    matches!(name, "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS")
}
pub fn group<'a>(mode: &str, default: &'a str, proxies: &Proxies) -> Option<&'a str> {
    let name = start(mode, default);
    proxies
        .proxies
        .get(name)
        .filter(|group| !group.all.is_empty())
        .map(|_| name)
}
/// Returns the active group and the nested proxy groups along its current chain
/// in chain order.
pub fn active_chain_groups<'a>(active: Option<&str>, proxies: &'a Proxies) -> Vec<&'a str> {
    let Some(active) = active else {
        return Vec::new();
    };
    let Some((root, _)) = proxies.proxies.get_key_value(active) else {
        return Vec::new();
    };
    snapshot_path(root.as_str(), proxies)
        .unwrap_or_else(|| vec![root.as_str()])
        .into_iter()
        .filter(|name| {
            proxies
                .proxies
                .get(*name)
                .is_some_and(|proxy| !proxy.all.is_empty())
        })
        .collect()
}
/// Determines whether a proxy group should be displayed expanded.
/// Explicit user overrides win over defaults; otherwise groups on the active
/// routing chain and leading search matches expand automatically.
pub fn group_expanded(
    name: &str,
    active_chain: &[&str],
    query: &str,
    index: usize,
    search_expansion_limit: usize,
    overrides: &BTreeMap<String, bool>,
) -> bool {
    overrides.get(name).copied().unwrap_or_else(|| {
        active_chain.contains(&name) || (!query.is_empty() && index < search_expansion_limit)
    })
}
/// Clears manual collapse overrides along a newly selected group's chain so the
/// chosen branch expands automatically while preserving manual expand choices.
pub fn clear_collapsed_for_selected_group(
    overrides: &mut BTreeMap<String, bool>,
    selected_node: &str,
    proxies: &Proxies,
) -> Vec<String> {
    let mut cleared = Vec::new();
    for group in active_chain_groups(Some(selected_node), proxies) {
        if matches!(overrides.get(group), Some(false)) {
            overrides.remove(group);
        }
        cleared.push(group.to_owned());
    }
    cleared
}
/// Orders proxy groups for display. The active group and the groups on its
/// current chain come first in chain order. The entry group that the current
/// mode ignores goes last: GLOBAL outside global mode, and the rule-mode group
/// in global mode unless GLOBAL currently routes through it. Other groups keep
/// their existing order.
pub fn arrange_groups<T>(
    groups: &mut [T],
    name: impl Fn(&T) -> &str,
    mode: &str,
    active: Option<&str>,
    rule_group: Option<&str>,
    proxies: &Proxies,
) {
    let chain = active.map_or_else(Vec::new, |active| {
        snapshot_path(active, proxies).unwrap_or_else(|| vec![active])
    });
    let idle = if mode == "global" {
        rule_group
    } else {
        Some("GLOBAL")
    };
    groups.sort_by_key(|item| {
        let name = name(item);
        match chain.iter().position(|step| *step == name) {
            Some(index) => (0, index),
            None if Some(name) == idle => (2, 0),
            None => (1, 0),
        }
    });
}
/// Use the already loaded proxy page without fetching it a second time.
pub fn from_snapshot(root: &str, proxies: &Proxies) -> Option<String> {
    snapshot_path(root, proxies).and_then(|path| path.last().map(|name| (*name).to_owned()))
}

pub fn path_from_snapshot(root: &str, proxies: &Proxies) -> Option<Vec<String>> {
    snapshot_path(root, proxies).map(|path| path.into_iter().map(str::to_owned).collect())
}

fn snapshot_path<'a>(root: &'a str, proxies: &'a Proxies) -> Option<Vec<&'a str>> {
    let mut name = root;
    let mut visited = Vec::new();
    for _ in 0..MAX_DEPTH {
        if terminal(name) {
            visited.push(name);
            return Some(visited);
        }
        if visited.contains(&name) {
            return None;
        }
        visited.push(name);
        let Some(proxy) = proxies.proxies.get(name) else {
            // A valid group's selected provider member is absent from this map.
            return (visited.len() > 1).then_some(visited);
        };
        if proxy.now.as_str().is_empty() {
            return Some(visited);
        }
        name = proxy.now.as_str();
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_follow_the_active_chain_and_sink_the_idle_entry_group() {
        let proxies: Proxies = serde_json::from_value(serde_json::json!({"proxies": {
            "Auto": {"type":"URLTest", "now":"jp", "all":["jp"]},
            "GLOBAL": {"type":"Selector", "now":"Proxy", "all":["Proxy", "Streaming"]},
            "Proxy": {"type":"Selector", "now":"Auto", "all":["Auto", "jp"]},
            "Streaming": {"type":"Selector", "now":"jp", "all":["jp"]},
            "jp": {"type":"Trojan"}
        }}))
        .unwrap();
        let order = |mode, active, global_now: &str| {
            let mut proxies = proxies.clone();
            proxies.proxies.get_mut("GLOBAL").unwrap().now = global_now.into();
            let mut groups = ["Auto", "GLOBAL", "Proxy", "Streaming"];
            arrange_groups(
                &mut groups,
                |name| name,
                mode,
                active,
                Some("Proxy"),
                &proxies,
            );
            groups
        };
        assert_eq!(
            order("rule", Some("Proxy"), "Proxy"),
            ["Proxy", "Auto", "Streaming", "GLOBAL"]
        );
        assert_eq!(
            order("direct", None, "Proxy"),
            ["Auto", "Proxy", "Streaming", "GLOBAL"]
        );
        // GLOBAL routes through the rule group, so it stays near the top.
        assert_eq!(
            order("global", Some("GLOBAL"), "Proxy"),
            ["GLOBAL", "Proxy", "Auto", "Streaming"]
        );
        assert_eq!(
            order("global", Some("GLOBAL"), "Streaming"),
            ["GLOBAL", "Streaming", "Auto", "Proxy"]
        );
        // An unresolved chain still keeps the active group first.
        assert_eq!(
            order("rule", Some("Missing"), "Proxy"),
            ["Auto", "Proxy", "Streaming", "GLOBAL"]
        );
    }
    #[test]
    fn active_chain_groups_returns_nested_groups_in_chain_order_without_leaves() {
        let proxies: Proxies = serde_json::from_value(serde_json::json!({"proxies": {
            "GLOBAL": {"type":"Selector", "now":"Proxy", "all":["Proxy", "Streaming"]},
            "Proxy": {"type":"Selector", "now":"Canada", "all":["Canada", "Streaming"]},
            "Canada": {"type":"Selector", "now":"Canada01", "all":["Canada01", "ca-leaf"]},
            "Canada01": {"type":"URLTest", "now":"ca-leaf", "all":["ca-leaf"]},
            "Streaming": {"type":"Selector", "now":"DIRECT", "all":["DIRECT"]},
            "CycleA": {"type":"Selector", "now":"CycleB", "all":["CycleB"]},
            "CycleB": {"type":"Selector", "now":"CycleA", "all":["CycleA"]},
            "Provider": {"type":"Selector", "now":"missing-leaf", "all":["missing-leaf"]},
            "ca-leaf": {"type":"Trojan"}
        }}))
        .unwrap();
        assert_eq!(
            active_chain_groups(Some("Proxy"), &proxies),
            ["Proxy", "Canada", "Canada01"]
        );
        assert_eq!(
            active_chain_groups(Some("GLOBAL"), &proxies),
            ["GLOBAL", "Proxy", "Canada", "Canada01"]
        );
        assert_eq!(
            active_chain_groups(Some("Streaming"), &proxies),
            ["Streaming"]
        );
        assert_eq!(active_chain_groups(Some("CycleA"), &proxies), ["CycleA"]);
        assert_eq!(
            active_chain_groups(Some("Provider"), &proxies),
            ["Provider"]
        );
        assert!(active_chain_groups(Some("ca-leaf"), &proxies).is_empty());
        assert!(active_chain_groups(Some("Missing"), &proxies).is_empty());
        assert!(active_chain_groups(None, &proxies).is_empty());
    }
    #[test]
    fn group_expansion_distinguishes_manual_overrides_from_active_chain_defaults() {
        let proxies: Proxies = serde_json::from_value(serde_json::json!({"proxies": {
            "Proxy": {"type":"Selector", "now":"Germany", "all":["Germany", "Canada"]},
            "Germany": {"type":"Selector", "now":"Germany01", "all":["Germany01", "de-leaf"]},
            "Germany01": {"type":"URLTest", "now":"de-leaf", "all":["de-leaf"]},
            "Canada": {"type":"Selector", "now":"Canada01", "all":["Canada01", "ca-leaf"]},
            "Canada01": {"type":"URLTest", "now":"ca-leaf", "all":["ca-leaf"]},
            "Streaming": {"type":"Selector", "now":"de-leaf", "all":["de-leaf"]},
            "de-leaf": {"type":"Trojan"},
            "ca-leaf": {"type":"Trojan"}
        }}))
        .unwrap();
        let mut overrides = BTreeMap::new();
        let germany_chain = active_chain_groups(Some("Proxy"), &proxies);
        assert!(group_expanded(
            "Germany",
            &germany_chain,
            "",
            1,
            4,
            &overrides
        ));
        assert!(group_expanded(
            "Germany01",
            &germany_chain,
            "",
            2,
            4,
            &overrides
        ));
        assert!(!group_expanded(
            "Canada",
            &germany_chain,
            "",
            3,
            4,
            &overrides
        ));
        // Manual expand survives chain changes; manual collapse blocks automatic expansion.
        overrides.insert("Streaming".into(), true);
        overrides.insert("Canada".into(), false);
        overrides.insert("Canada01".into(), true);
        let mut canada_proxies = proxies.clone();
        canada_proxies.proxies.get_mut("Proxy").unwrap().now = "Canada".into();
        let canada_chain = active_chain_groups(Some("Proxy"), &canada_proxies);
        assert!(!group_expanded(
            "Germany",
            &canada_chain,
            "",
            3,
            4,
            &overrides
        ));
        assert!(!group_expanded(
            "Germany01",
            &canada_chain,
            "",
            4,
            4,
            &overrides
        ));
        assert!(group_expanded(
            "Streaming",
            &canada_chain,
            "",
            5,
            4,
            &overrides
        ));
        assert!(!group_expanded(
            "Canada",
            &canada_chain,
            "",
            1,
            4,
            &overrides
        ));
        // Explicitly selecting Canada clears its manual collapse while preserving manual expand.
        assert_eq!(
            clear_collapsed_for_selected_group(&mut overrides, "Canada", &canada_proxies),
            ["Canada", "Canada01"]
        );
        assert!(!overrides.contains_key("Canada"));
        assert_eq!(overrides.get("Canada01"), Some(&true));
        assert!(group_expanded(
            "Canada",
            &canada_chain,
            "",
            1,
            4,
            &overrides
        ));
        assert!(group_expanded(
            "Canada01",
            &canada_chain,
            "",
            2,
            4,
            &overrides
        ));
        // Selecting a leaf node leaves manual overrides untouched.
        assert!(
            clear_collapsed_for_selected_group(&mut overrides, "ca-leaf", &canada_proxies)
                .is_empty()
        );
        assert_eq!(overrides.get("Streaming"), Some(&true));
    }
    #[test]
    fn mode_and_first_fallback_determine_the_default_route() {
        let raw = "proxies: []\nproxy-groups: [{name: Secondary}]\nrules: [\"DOMAIN,a.test,DIRECT\", \"MATCH,Primary\", \"MATCH,DIRECT\"]";
        assert_eq!(root(raw).unwrap(), "Primary");
        assert_eq!(start("direct", "Primary"), "DIRECT");
        assert_eq!(start("global", "Primary"), "GLOBAL");
        assert_eq!(
            root("proxies: []\nproxy-groups: [{name: First}, {name: Second}]").unwrap(),
            "First"
        );
        assert_eq!(root("proxies: []").unwrap(), "DIRECT");
    }
    #[test]
    fn nested_groups_resolve_to_leaf_and_cycles_do_not_hang() {
        let proxies: Proxies = serde_json::from_value(serde_json::json!({"proxies": {
            "GLOBAL": {"type":"Selector", "now":"Main"},
            "Main": {"type":"Selector", "now":"Auto"},
            "Auto": {"type":"URLTest", "now":"日本节点"},
            "日本节点": {"type":"Trojan"},
            "Cycle": {"type":"Selector", "now":"Cycle"},
            "Provider": {"type":"Selector", "now":"provider leaf", "all":["provider leaf"]}
        }}))
        .unwrap();
        assert_eq!(
            from_snapshot("GLOBAL", &proxies).as_deref(),
            Some("日本节点")
        );
        assert_eq!(
            path_from_snapshot("GLOBAL", &proxies).unwrap(),
            ["GLOBAL", "Main", "Auto", "日本节点"]
        );
        assert_eq!(
            path_from_snapshot("Provider", &proxies).unwrap(),
            ["Provider", "provider leaf"]
        );
        assert_eq!(path_from_snapshot("DIRECT", &proxies).unwrap(), ["DIRECT"]);
        assert!(path_from_snapshot("Cycle", &proxies).is_none());
        assert!(path_from_snapshot("Missing", &proxies).is_none());
        assert!(from_snapshot("Cycle", &proxies).is_none());
        assert!(from_snapshot("Missing", &proxies).is_none());
        assert_eq!(
            from_snapshot("Provider", &proxies).as_deref(),
            Some("provider leaf")
        );
    }

    #[test]
    fn runtime_route_accepts_configs_larger_than_the_subscription_limit() {
        let mut raw = String::from("proxies: []\nrules: [\"MATCH,Primary\"]\n# ");
        raw.extend(std::iter::repeat_n('x', 10 * 1024 * 1024));
        assert_eq!(root(&raw).unwrap(), "Primary");
    }
}
