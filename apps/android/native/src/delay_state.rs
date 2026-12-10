use clash_mobile_runtime::core::{api, proxy_order};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DelayScope {
    All,
    PeriodicAll,
    Group(String),
    Node(String),
}

#[derive(Default)]
pub(crate) struct DelayTracker {
    pub(crate) generation: u64,
    tasks: BTreeMap<DelayScope, BTreeSet<String>>,
    delays: BTreeMap<String, u32>,
}

impl DelayTracker {
    pub(crate) fn start(
        &mut self,
        scope: DelayScope,
        proxies: &api::Proxies,
    ) -> Option<(u64, DelayScope)> {
        let scope = match scope {
            DelayScope::Node(name)
                if proxies.proxies.get(name.as_str()).is_some_and(|proxy| {
                    matches!(proxy.kind.as_str(), "URLTest" | "Fallback") && !proxy.all.is_empty()
                }) =>
            {
                DelayScope::Group(name)
            }
            other => other,
        };
        let has_full = self.tasks.contains_key(&DelayScope::All)
            || self.tasks.contains_key(&DelayScope::PeriodicAll);
        match &scope {
            DelayScope::All | DelayScope::PeriodicAll => {
                if !self.tasks.is_empty() {
                    return None;
                }
            }
            DelayScope::Group(group) => {
                let active_groups = self
                    .tasks
                    .keys()
                    .filter(|key| matches!(key, DelayScope::Group(_)))
                    .count();
                if has_full
                    || group.is_empty()
                    || active_groups >= 2
                    || self.tasks.contains_key(&scope)
                {
                    return None;
                }
            }
            DelayScope::Node(node) => {
                let active_nodes = self
                    .tasks
                    .keys()
                    .filter(|key| matches!(key, DelayScope::Node(_)))
                    .count();
                if has_full
                    || node.is_empty()
                    || active_nodes >= 6
                    || self.is_node_testing_direct(node)
                {
                    return None;
                }
            }
        }
        let targets = match &scope {
            DelayScope::All => api::delay_all_targets(proxies),
            DelayScope::PeriodicAll => BTreeSet::new(),
            DelayScope::Group(group) => api::delay_group_targets(proxies, group),
            DelayScope::Node(node) => api::delay_node_targets(proxies, node),
        };
        if !matches!(scope, DelayScope::PeriodicAll) {
            for node in &targets {
                self.delays.remove(node);
            }
        }
        self.tasks.insert(scope.clone(), targets);
        Some((self.generation, scope))
    }

    pub(crate) fn progress(
        &mut self,
        generation: u64,
        scope: &DelayScope,
        node: String,
        delay: u32,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        let Some(pending) = self.tasks.get_mut(scope) else {
            return false;
        };
        pending.remove(&node);
        self.delays.insert(node, delay);
        true
    }

    pub(crate) fn finish(
        &mut self,
        generation: u64,
        scope: &DelayScope,
        values: Option<BTreeMap<String, u32>>,
    ) -> bool {
        if generation != self.generation || self.tasks.remove(scope).is_none() {
            return false;
        }
        if let Some(values) = values {
            if matches!(scope, DelayScope::All | DelayScope::PeriodicAll) {
                self.delays = values;
            } else {
                self.delays.extend(values);
            }
        }
        true
    }

    pub(crate) fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.tasks.clear();
        self.delays.clear();
    }

    pub(crate) fn retain_proxies(&mut self, proxies: &api::Proxies) {
        let members = proxies
            .proxies
            .values()
            .flat_map(|proxy| proxy.all.iter().map(|name| name.as_str()))
            .collect::<BTreeSet<_>>();
        self.delays.retain(|name, _| {
            proxies.proxies.contains_key(name.as_str()) || members.contains(name.as_str())
        });
    }

    pub(crate) fn delay_busy(&self) -> bool {
        self.tasks
            .keys()
            .any(|scope| !matches!(scope, DelayScope::PeriodicAll))
    }

    pub(crate) fn any_active(&self) -> bool {
        !self.tasks.is_empty()
    }

    pub(crate) fn group_testing(&self, name: &str) -> bool {
        self.tasks.contains_key(&DelayScope::All)
            || self.tasks.contains_key(&DelayScope::Group(name.to_owned()))
    }

    pub(crate) fn is_node_testing_direct(&self, name: &str) -> bool {
        self.tasks.values().any(|nodes| nodes.contains(name))
    }

    fn own_delay(&self, name: &str, proxies: &api::Proxies) -> Option<u32> {
        if self.is_node_testing_direct(name) {
            return None;
        }
        self.delays
            .get(name)
            .copied()
            .or_else(|| proxies.proxies.get(name).and_then(|proxy| proxy.delay))
    }

    pub(crate) fn node_delay(&self, name: &str, proxies: &api::Proxies) -> Option<u32> {
        proxy_order::entry_delay(name, proxies, |entry| self.own_delay(entry, proxies))
    }

    pub(crate) fn node_testing(&self, name: &str, proxies: &api::Proxies) -> bool {
        proxy_order::entry_testing(
            name,
            proxies,
            |entry| self.is_node_testing_direct(entry),
            |entry| self.own_delay(entry, proxies).is_some(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_proxies() -> api::Proxies {
        serde_json::from_str(
            r#"{"proxies":{"Proxy":{"type":"Selector","now":"Sub","all":["Sub","Auto","fast","slow","REJECT"]},"Sub":{"type":"Selector","now":"fast","all":["fast"]},"Auto":{"type":"URLTest","now":"slow","all":["slow"]},"fast":{"type":"Shadowsocks","history":[{"delay":120}]},"slow":{"type":"Trojan","history":[{"delay":240}]},"REJECT":{"type":"Reject"}}}"#,
        )
        .unwrap()
    }

    #[test]
    fn group_delay_clears_stale_values_and_reveals_nodes_as_each_finishes() {
        let proxies = sample_proxies();
        let mut tracker = DelayTracker::default();
        let (generation, scope) = tracker
            .start(DelayScope::Group("Proxy".into()), &proxies)
            .unwrap();
        assert!(tracker.delay_busy());
        assert!(tracker.group_testing("Proxy"));
        assert!(tracker.node_testing("fast", &proxies));
        assert!(tracker.node_testing("slow", &proxies));
        assert!(tracker.node_testing("Auto", &proxies));
        assert!(tracker.node_testing("Sub", &proxies));
        assert!(!tracker.node_testing("REJECT", &proxies));
        assert_eq!(tracker.node_delay("fast", &proxies), None);
        assert_eq!(tracker.node_delay("slow", &proxies), None);

        assert!(tracker.progress(generation, &scope, "fast".into(), 22));
        assert!(!tracker.node_testing("fast", &proxies));
        assert_eq!(tracker.node_delay("fast", &proxies), Some(22));
        assert!(tracker.node_testing("slow", &proxies));
        assert_eq!(tracker.node_delay("slow", &proxies), None);

        assert!(tracker.finish(generation, &scope, None));
        assert!(!tracker.delay_busy());
        assert!(!tracker.node_testing("slow", &proxies));
        assert_eq!(tracker.node_delay("fast", &proxies), Some(22));
        assert_eq!(tracker.node_delay("slow", &proxies), Some(240));
    }

    #[test]
    fn concurrent_node_and_group_delays_respect_limits_and_periodic_stays_silent() {
        let proxies = sample_proxies();
        let mut tracker = DelayTracker::default();

        // Clicking an automatic group node promotes to a Group scope.
        let (generation, auto_scope) = tracker
            .start(DelayScope::Node("Auto".into()), &proxies)
            .unwrap();
        assert_eq!(auto_scope, DelayScope::Group("Auto".into()));
        assert!(tracker.group_testing("Auto"));
        assert!(tracker.node_testing("slow", &proxies));
        // Duplicate node already covered by Auto cannot start separately.
        assert!(
            tracker
                .start(DelayScope::Node("slow".into()), &proxies)
                .is_none()
        );
        // Unrelated single node can run concurrently.
        let (_, node_scope) = tracker
            .start(DelayScope::Node("fast".into()), &proxies)
            .unwrap();
        assert_eq!(node_scope, DelayScope::Node("fast".into()));
        assert!(tracker.node_testing("fast", &proxies));
        assert!(tracker.node_testing("Sub", &proxies));
        // Periodic delay waits while manual tests are active.
        assert!(tracker.start(DelayScope::PeriodicAll, &proxies).is_none());

        assert!(tracker.finish(
            generation,
            &node_scope,
            Some(BTreeMap::from([("fast".into(), 19)]))
        ));
        assert!(tracker.delay_busy());
        assert_eq!(tracker.node_delay("fast", &proxies), Some(19));
        assert_eq!(tracker.node_delay("Sub", &proxies), Some(19));

        assert!(tracker.finish(
            generation,
            &auto_scope,
            Some(BTreeMap::from([("Auto".into(), 45), ("slow".into(), 45)])),
        ));
        assert!(!tracker.delay_busy());

        // Snapshot retention drops delays for removed nodes while keeping live members.
        let narrowed: api::Proxies = serde_json::from_str(
            r#"{"proxies":{"Proxy":{"type":"Selector","now":"fast","all":["fast"]},"fast":{"type":"Shadowsocks"}}}"#,
        )
        .unwrap();
        tracker.retain_proxies(&narrowed);
        assert_eq!(tracker.node_delay("fast", &narrowed), Some(19));
        assert_eq!(tracker.node_delay("slow", &narrowed), None);

        // Silent periodic test keeps existing delays visible and delay_busy false.
        let (pgen, pscope) = tracker.start(DelayScope::PeriodicAll, &proxies).unwrap();
        assert!(!tracker.delay_busy());
        assert!(tracker.any_active());
        assert!(!tracker.node_testing("fast", &proxies));
        assert_eq!(tracker.node_delay("fast", &proxies), Some(19));
        tracker.cancel();
        assert!(!tracker.progress(pgen, &pscope, "fast".into(), 999));
        assert!(!tracker.finish(pgen, &pscope, Some(BTreeMap::from([("fast".into(), 999)]))));
        assert!(!tracker.any_active());
    }
}
