//! Sort display indices without copying proxy snapshots or node names.
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, fmt};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeSort {
    /// The policy group's own member order, which is also the fallback order.
    Original,
    LatencyAscending,
    LatencyDescending,
    #[default]
    Name,
}

impl NodeSort {
    pub const ALL: [Self; 4] = [
        Self::Original,
        Self::LatencyAscending,
        Self::LatencyDescending,
        Self::Name,
    ];
    /// Position in [`Self::ALL`], which is also the option order in every UI.
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0)
    }
}

impl fmt::Display for NodeSort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Original => "默认排序",
            Self::LatencyAscending => "延迟从低到高",
            Self::LatencyDescending => "延迟从高到低",
            Self::Name => "名称排序",
        })
    }
}

/// Numeric runs compare by value without integer parsing or lowercase buffers.
pub fn natural_cmp(mut left: &str, mut right: &str) -> Ordering {
    while !left.is_empty() && !right.is_empty() {
        if left.as_bytes()[0].is_ascii_digit() && right.as_bytes()[0].is_ascii_digit() {
            let a = left.bytes().take_while(u8::is_ascii_digit).count();
            let b = right.bytes().take_while(u8::is_ascii_digit).count();
            let digits_a = left[..a].trim_start_matches('0');
            let digits_b = right[..b].trim_start_matches('0');
            let order = digits_a
                .len()
                .cmp(&digits_b.len())
                .then_with(|| digits_a.cmp(digits_b));
            if order != Ordering::Equal {
                return order;
            }
            left = &left[a..];
            right = &right[b..];
        } else {
            let a = left.chars().next().unwrap();
            let b = right.chars().next().unwrap();
            let order = a.to_lowercase().cmp(b.to_lowercase());
            if order != Ordering::Equal {
                return order;
            }
            left = &left[a.len_utf8()..];
            right = &right[b.len_utf8()..];
        }
    }
    left.len().cmp(&right.len())
}

fn special(name: &str) -> u8 {
    match name {
        "DIRECT" => 0,
        "REJECT" => 1,
        "REJECT-DROP" => 2,
        "PASS" => 3,
        _ => 4,
    }
}

/// Semantic latency status shared by desktop and mobile; never an accent color.
/// 1 green (< 300 ms), 2 amber (< 800 ms), 3 red (slow/timeout), 4 untested.
pub fn delay_tone(delay: Option<u32>) -> i32 {
    match delay {
        None => 4,
        Some(0) => 3,
        Some(millis) => response_tone(u128::from(millis)),
    }
}

pub fn response_tone(millis: u128) -> i32 {
    match millis {
        0..300 => 1,
        300..800 => 2,
        _ => 3,
    }
}

pub fn delay_label(delay: Option<u32>) -> String {
    delay_label_in(delay, crate::config::Language::SimplifiedChinese)
}

pub fn delay_label_in(delay: Option<u32>, language: crate::config::Language) -> String {
    match delay {
        None => language.text("未测速", "Not tested").into(),
        Some(0) => language.text("超时", "Timed out").into(),
        Some(ms) => format!("{ms} ms"),
    }
}

fn latency(delay: Option<u32>) -> (u8, u32) {
    match delay {
        Some(value) if value > 0 => (0, value),
        None => (1, 0),
        Some(_) => (2, 0),
    }
}

pub fn sorted_indices<T: AsRef<str>>(
    nodes: &[T],
    mode: NodeSort,
    delay: impl Fn(&str) -> Option<u32>,
    matches: impl Fn(&str) -> bool,
) -> Vec<usize> {
    let mut indices: Vec<_> = (0..nodes.len())
        .filter(|&i| matches(nodes[i].as_ref()))
        .collect();
    if mode == NodeSort::Original {
        indices.shrink_to_fit();
        return indices;
    }
    indices.sort_unstable_by(|&a, &b| {
        let left = nodes[a].as_ref();
        let right = nodes[b].as_ref();
        special(left).cmp(&special(right)).then_with(|| {
            let order = if mode == NodeSort::Name {
                Ordering::Equal
            } else {
                let (class_a, value_a) = latency(delay(left));
                let (class_b, value_b) = latency(delay(right));
                class_a.cmp(&class_b).then_with(|| {
                    if mode == NodeSort::LatencyDescending {
                        value_b.cmp(&value_a)
                    } else {
                        value_a.cmp(&value_b)
                    }
                })
            };
            order.then_with(|| natural_cmp(left, right)).then(a.cmp(&b))
        })
    });
    indices.shrink_to_fit();
    indices
}

/// Delay shown for a group member. A nested group without its own measurement
/// shows the delay of the node it currently selects; no request is made.
pub fn entry_delay(
    name: &str,
    proxies: &crate::api::Proxies,
    measured: impl Fn(&str) -> Option<u32>,
) -> Option<u32> {
    measured(name).or_else(|| {
        let leaf = crate::active_route::from_snapshot(name, proxies)?;
        (leaf != name).then(|| measured(&leaf)).flatten()
    })
}

/// Whether a group member is currently being measured. A nested group without
/// its own cached measurement mirrors the in-flight state of its selected leaf.
pub fn entry_testing(
    name: &str,
    proxies: &crate::api::Proxies,
    testing: impl Fn(&str) -> bool,
    has_own_delay: impl Fn(&str) -> bool,
) -> bool {
    if testing(name) {
        return true;
    }
    if has_own_delay(name) {
        return false;
    }
    crate::active_route::from_snapshot(name, proxies)
        .is_some_and(|leaf| leaf != name && testing(&leaf))
}

/// Returns the selected chain for a group member, or an empty string for
/// plain nodes and chains that cannot be resolved from the snapshot.
pub fn node_chain(name: &str, proxies: &crate::api::Proxies) -> String {
    match crate::active_route::path_from_snapshot(name, proxies) {
        Some(path) if path.len() > 1 => path
            .join(" → ")
            .chars()
            .filter(|character| !character.is_control())
            .take(512)
            .collect(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_status_preserves_unknown_timeout_and_thresholds() {
        for (delay, tone) in [
            (None, 4),
            (Some(0), 3),
            (Some(1), 1),
            (Some(299), 1),
            (Some(300), 2),
            (Some(799), 2),
            (Some(800), 3),
        ] {
            assert_eq!(delay_tone(delay), tone);
        }
        assert_eq!(delay_label(None), "未测速");
        assert_eq!(delay_label(Some(0)), "超时");
        assert_eq!(delay_label(Some(42)), "42 ms");
        for (millis, tone) in [
            (0, 1),
            (299, 1),
            (300, 2),
            (799, 2),
            (800, 3),
            (u128::MAX, 3),
        ] {
            assert_eq!(response_tone(millis), tone);
        }
    }

    #[test]
    fn natural_names_handle_numbers_unicode_case_and_large_values() {
        assert!(natural_cmp("节点2", "节点10").is_lt());
        assert_eq!(natural_cmp("École02", "école2"), Ordering::Equal);
        assert!(natural_cmp("node999999999999999999999", "node1000000000000000000000").is_lt());
        assert!(natural_cmp("node2a", "node2b").is_lt());
    }

    #[test]
    fn descending_keeps_unknown_and_failures_last_and_special_options_first() {
        let names = [
            "node10", "node2", "unknown", "failed", "DIRECT", "REJECT", "node02",
        ];
        let delay = |name: &str| match name {
            "node10" => Some(80),
            "node2" | "node02" => Some(20),
            "failed" => Some(0),
            _ => None,
        };
        let order = |mode| sorted_indices(&names, mode, delay, |_| true);
        assert_eq!(order(NodeSort::LatencyAscending), [4, 5, 1, 6, 0, 2, 3]);
        assert_eq!(order(NodeSort::LatencyDescending), [4, 5, 0, 1, 6, 2, 3]);
        assert_eq!(order(NodeSort::Name), [4, 5, 3, 1, 6, 0, 2]);
        assert_eq!(order(NodeSort::Original), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(
            serde_json::to_value(NodeSort::Original).unwrap(),
            serde_json::json!("original")
        );
        for (index, mode) in NodeSort::ALL.into_iter().enumerate() {
            assert_eq!(mode.index(), index);
        }
        assert_eq!(
            sorted_indices(&names, NodeSort::Name, delay, |name| name
                .starts_with("node")),
            [1, 6, 0]
        );
    }

    #[test]
    fn filtering_then_sorting_preserves_global_order_across_pages() {
        let nodes: Vec<_> = (0..125).rev().map(|i| format!("node{i}")).collect();
        let ordered = sorted_indices(&nodes, NodeSort::Name, |_| None, |_| true);
        assert_eq!(nodes[ordered[59]], "node59");
        assert_eq!(nodes[ordered[60]], "node60");
        assert_eq!(nodes[ordered[124]], "node124");
    }

    #[test]
    fn nested_groups_show_the_delay_of_their_selected_node() {
        let proxies = serde_json::from_str(
            r#"{"proxies":{"HK":{"type":"Selector","now":"Auto","all":["Auto","hk"]},"Auto":{"type":"URLTest","now":"hk","all":["hk"]},"Idle":{"type":"Selector","now":"DIRECT","all":["DIRECT"]},"hk":{"type":"Shadowsocks"}}}"#,
        )
        .unwrap();
        let measured = |name: &str| match name {
            "hk" => Some(42),
            "Auto" => Some(40),
            _ => None,
        };
        assert_eq!(entry_delay("HK", &proxies, measured), Some(42));
        assert_eq!(entry_delay("Auto", &proxies, measured), Some(40));
        assert_eq!(entry_delay("hk", &proxies, measured), Some(42));
        assert_eq!(entry_delay("Idle", &proxies, measured), None);
        assert_eq!(entry_delay("missing", &proxies, measured), None);
        assert!(entry_testing(
            "HK",
            &proxies,
            |name| name == "hk",
            |name| name == "Auto",
        ));
        assert!(!entry_testing(
            "HK",
            &proxies,
            |name| name == "hk",
            |name| name == "HK",
        ));
        assert!(entry_testing(
            "Auto",
            &proxies,
            |name| name == "Auto",
            |name| name == "Auto",
        ));
        assert!(!entry_testing(
            "Idle",
            &proxies,
            |name| name == "hk",
            |_| false,
        ));
    }

    #[test]
    fn node_chain_lists_group_selection_and_skips_plain_or_uncertain_paths() {
        let proxies = serde_json::from_str(
            r#"{"proxies":{"Auto":{"type":"URLTest","now":"node","all":["node"]},"node":{"type":"Shadowsocks"},"Cycle":{"type":"Selector","now":"Cycle","all":["Cycle"]}}}"#,
        )
        .unwrap();
        assert_eq!(node_chain("Auto", &proxies), "Auto → node");
        assert_eq!(node_chain("node", &proxies), "");
        assert_eq!(node_chain("Cycle", &proxies), "");
        assert_eq!(node_chain("Missing", &proxies), "");
    }
}
