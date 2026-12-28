//! Small native-menu model shared without loading a tray implementation.
use crate::api::{Proxies, Proxy};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Nodes {
    pub group: String,
    pub selected: String,
    /// First members in subscription order, kept for clients that predate
    /// [`Nodes::proxies`].
    pub names: Vec<String>,
    pub total: usize,
    pub locked: bool,
    /// The group with everything reachable from it, including last delays.
    #[serde(default)]
    pub proxies: Proxies,
}

impl Nodes {
    pub fn new(group: &str, mut all: Proxies, hidden: Option<&str>) -> Option<Self> {
        if let Some(hidden) = hidden {
            all.proxies.remove(hidden);
            for proxy in all.proxies.values_mut() {
                proxy.all.retain(|name| name.as_str() != hidden);
            }
        }
        let mut proxies = Proxies::default();
        let mut pending = vec![group.to_owned()];
        while let Some(name) = pending.pop() {
            if let Some((name, proxy)) = all.proxies.remove_entry(name.as_str()) {
                pending.extend(proxy.all.iter().map(ToString::to_string));
                proxies.proxies.insert(name, proxy);
            }
        }
        let proxy = proxies.proxies.get(group)?;
        Some(Self {
            group: group.into(),
            selected: proxy.now.to_string(),
            names: proxy
                .all
                .iter()
                .take(200)
                .map(ToString::to_string)
                .collect(),
            total: proxy.all.len(),
            locked: hidden.is_some(),
            proxies,
        })
    }

    /// An older background process sends names only.
    pub fn fill_missing_group(&mut self) {
        if !self.proxies.proxies.contains_key(self.group.as_str()) {
            let group = Proxy {
                kind: "Selector".into(),
                now: self.selected.as_str().into(),
                all: self.names.iter().map(|name| name.as_str().into()).collect(),
                ..Proxy::default()
            };
            self.proxies
                .proxies
                .insert(self.group.as_str().into(), group);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxies() -> Proxies {
        serde_json::from_value(serde_json::json!({"proxies":{
            "Main":{"type":"Selector","now":"Auto","all":["Auto","B","Guard"]},
            "Auto":{"type":"URLTest","now":"A","all":["A"]},
            "A":{"type":"ss","history":[{"delay":42}]},
            "B":{"type":"ss"},
            "Guard":{"type":"Selector","now":"A","all":["A"]},
            "Other":{"type":"Selector","now":"B","all":["B"]}
        }}))
        .unwrap()
    }

    #[test]
    fn keeps_only_reachable_entries_and_hides_the_protected_route() {
        let nodes = Nodes::new("Main", proxies(), Some("Guard")).unwrap();
        assert!(nodes.locked);
        assert_eq!((nodes.total, nodes.selected.as_str()), (2, "Auto"));
        assert_eq!(nodes.names, ["Auto", "B"]);
        assert_eq!(
            nodes
                .proxies
                .proxies
                .keys()
                .map(|name| name.as_str())
                .collect::<Vec<_>>(),
            ["A", "Auto", "B", "Main"]
        );
        assert!(Nodes::new("Gone", proxies(), None).is_none());
    }

    #[test]
    fn delays_cross_the_control_channel_and_older_replies_still_load() {
        let nodes = Nodes::new("Main", proxies(), None).unwrap();
        let mut json = serde_json::to_value(&nodes).unwrap();
        let decoded: Nodes = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(decoded.proxies.proxies["A"].delay, Some(42));

        json.as_object_mut().unwrap().remove("proxies");
        let mut old: Nodes = serde_json::from_value(json).unwrap();
        old.fill_missing_group();
        let group = &old.proxies.proxies["Main"];
        assert_eq!(group.all.len(), 3);
        assert_eq!(group.now.as_str(), "Auto");
    }
}
