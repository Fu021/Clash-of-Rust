use clash_mobile_runtime::core::{api, proxy_order};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DelayScope {
    All,
    PeriodicAll,
    Group(String),
    Node(String),
}

pub(crate) const MAX_GROUP_DELAYS: usize = 4;
pub(crate) const MAX_NODE_DELAYS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DelayRejected {
    /// The request is already running or included in a running check.
    Covered,
    /// Too many manual checks are queued; the user should wait.
    Busy,
}

#[derive(Default)]
pub(crate) struct DelayTracker {
    pub(crate) generation: u64,
    pub(crate) periodic_generation: u64,
    periodic_unreachable_notified: bool,
    tasks: BTreeMap<DelayScope, BTreeSet<String>>,
    delays: BTreeMap<String, u32>,
}

impl DelayTracker {
    /// Admits a check. A manual check replaces a scheduled background run;
    /// overlapping manual checks share the core's probe permits, so the caps
    /// only bound queued work.
    pub(crate) fn start(
        &mut self,
        scope: DelayScope,
        proxies: &api::Proxies,
    ) -> Result<(u64, DelayScope), DelayRejected> {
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
        let manual = self
            .tasks
            .keys()
            .filter(|key| !matches!(key, DelayScope::PeriodicAll));
        let has_all = self.tasks.contains_key(&DelayScope::All);
        match &scope {
            DelayScope::PeriodicAll => {
                if !self.tasks.is_empty() {
                    return Err(DelayRejected::Busy);
                }
            }
            DelayScope::All => {
                if has_all {
                    return Err(DelayRejected::Covered);
                }
                if manual.count() > 0 {
                    return Err(DelayRejected::Busy);
                }
            }
            DelayScope::Group(group) => {
                if has_all
                    || group.is_empty()
                    || self.tasks.contains_key(&scope)
                    || self.is_node_testing_direct(group)
                {
                    return Err(DelayRejected::Covered);
                }
                if manual
                    .filter(|key| matches!(key, DelayScope::Group(_)))
                    .count()
                    >= MAX_GROUP_DELAYS
                {
                    return Err(DelayRejected::Busy);
                }
            }
            DelayScope::Node(node) => {
                if has_all || node.is_empty() || self.is_node_testing_direct(node) {
                    return Err(DelayRejected::Covered);
                }
                if manual
                    .filter(|key| matches!(key, DelayScope::Node(_)))
                    .count()
                    >= MAX_NODE_DELAYS
                {
                    return Err(DelayRejected::Busy);
                }
            }
        }
        let generation = if matches!(scope, DelayScope::PeriodicAll) {
            self.periodic_generation = self.periodic_generation.wrapping_add(1);
            self.periodic_generation
        } else {
            if self.tasks.remove(&DelayScope::PeriodicAll).is_some() {
                self.periodic_generation = self.periodic_generation.wrapping_add(1);
            }
            self.generation
        };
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
        Ok((generation, scope))
    }

    pub(crate) fn periodic_active(&self) -> bool {
        self.tasks.contains_key(&DelayScope::PeriodicAll)
    }

    pub(crate) fn cancel_periodic(&mut self) {
        self.periodic_generation = self.periodic_generation.wrapping_add(1);
        self.tasks.remove(&DelayScope::PeriodicAll);
        self.periodic_unreachable_notified = false;
    }

    pub(crate) fn should_notify_periodic_unreachable(&mut self) -> bool {
        if self.periodic_unreachable_notified {
            false
        } else {
            self.periodic_unreachable_notified = true;
            true
        }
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
        let expected = if matches!(scope, DelayScope::PeriodicAll) {
            self.periodic_generation
        } else {
            self.generation
        };
        if generation != expected || self.tasks.remove(scope).is_none() {
            return false;
        }
        if let Some(values) = values {
            if values.values().any(|&delay| delay > 0) {
                self.periodic_unreachable_notified = false;
            }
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
        self.periodic_generation = self.periodic_generation.wrapping_add(1);
        self.periodic_unreachable_notified = false;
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
        assert_eq!(
            tracker.start(DelayScope::Node("slow".into()), &proxies),
            Err(DelayRejected::Covered)
        );
        // Unrelated single node can run concurrently.
        let (_, node_scope) = tracker
            .start(DelayScope::Node("fast".into()), &proxies)
            .unwrap();
        assert_eq!(node_scope, DelayScope::Node("fast".into()));
        assert!(tracker.node_testing("fast", &proxies));
        assert!(tracker.node_testing("Sub", &proxies));
        // Periodic delay waits while manual tests are active.
        assert_eq!(
            tracker.start(DelayScope::PeriodicAll, &proxies),
            Err(DelayRejected::Busy)
        );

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

    #[test]
    fn manual_checks_preempt_scheduled_runs_and_report_a_full_queue() {
        let proxies = sample_proxies();
        let mut tracker = DelayTracker::default();
        tracker.delays.insert("fast".into(), 30);
        let (periodic_gen, periodic) = tracker.start(DelayScope::PeriodicAll, &proxies).unwrap();
        assert!(tracker.periodic_active());
        let (manual_gen, group) = tracker
            .start(DelayScope::Group("Proxy".into()), &proxies)
            .unwrap();
        assert!(!tracker.periodic_active());
        // Clicking an automatic subgroup already covered by a parent group test
        // is ignored instead of queueing a duplicate check.
        assert_eq!(
            tracker.start(DelayScope::Node("Auto".into()), &proxies),
            Err(DelayRejected::Covered)
        );
        // A result the cancelled scheduled run already queued cannot replace
        // the manual group's fresh values.
        assert!(!tracker.finish(
            periodic_gen,
            &periodic,
            Some(BTreeMap::from([("fast".into(), 999)]))
        ));
        assert!(tracker.progress(manual_gen, &group, "fast".into(), 21));
        assert_eq!(tracker.node_delay("fast", &proxies), Some(21));
        assert!(tracker.finish(manual_gen, &group, None));
        // Even if a fresh scheduled run starts immediately after manual work
        // completes, the older preempted run's late result is still rejected.
        let (fresh_periodic_gen, fresh_periodic) =
            tracker.start(DelayScope::PeriodicAll, &proxies).unwrap();
        assert!(!tracker.finish(
            periodic_gen,
            &periodic,
            Some(BTreeMap::from([("fast".into(), 888)]))
        ));
        assert!(tracker.periodic_active());
        assert!(tracker.finish(
            fresh_periodic_gen,
            &fresh_periodic,
            Some(BTreeMap::from([("fast".into(), 0)]))
        ));
        assert!(tracker.should_notify_periodic_unreachable());
        assert!(!tracker.should_notify_periodic_unreachable());
        let (next_gen, _) = tracker.start(DelayScope::PeriodicAll, &proxies).unwrap();
        tracker.cancel_periodic();
        assert!(!tracker.periodic_active());
        assert!(!tracker.finish(next_gen, &DelayScope::PeriodicAll, None));
        assert!(tracker.should_notify_periodic_unreachable());

        let (_, _) = tracker
            .start(DelayScope::Group("Proxy".into()), &proxies)
            .unwrap();
        assert_eq!(
            tracker.start(DelayScope::All, &proxies),
            Err(DelayRejected::Busy)
        );
        for index in 1..MAX_GROUP_DELAYS {
            tracker
                .start(DelayScope::Group(format!("group-{index}")), &proxies)
                .unwrap();
        }
        assert_eq!(
            tracker.start(DelayScope::Group("group-extra".into()), &proxies),
            Err(DelayRejected::Busy)
        );
        for index in 0..MAX_NODE_DELAYS {
            tracker
                .start(DelayScope::Node(format!("node-{index}")), &proxies)
                .unwrap();
        }
        assert_eq!(
            tracker.start(DelayScope::Node("extra".into()), &proxies),
            Err(DelayRejected::Busy)
        );
        tracker.cancel();
        let (_, all) = tracker.start(DelayScope::All, &proxies).unwrap();
        assert_eq!(all, DelayScope::All);
        assert_eq!(
            tracker.start(DelayScope::Group("Proxy".into()), &proxies),
            Err(DelayRejected::Covered)
        );
    }
}
