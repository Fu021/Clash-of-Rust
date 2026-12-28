//! Tray node menu: the Proxies page's delays and order in a native menu.
use super::*;
use clash_of_rust::tray_model::Nodes;

/// Native menus become unusable far earlier than the Proxies page.
const MAX_ROWS: usize = 200;

#[derive(Default)]
pub(super) struct State {
    nodes: Option<Nodes>,
    /// Indices into the group. Kept while its nodes are being measured, so
    /// rows do not move under the pointer with every result.
    order: Vec<usize>,
    loading: bool,
    /// Group whose measurement was started by opening the menu.
    testing: Option<String>,
}

impl App {
    /// Opening the menu shows what is known at once, then reads the core.
    pub(super) fn load_tray_nodes(&mut self) -> Task<Message> {
        if self.tray_nodes.loading || !self.snapshot.running || self.exiting {
            return Task::none();
        }
        let Some(engine) = self.engine.clone() else {
            return Task::none();
        };
        self.tray_nodes.loading = true;
        Task::perform(
            async move { engine.lock().await.tray_nodes().await.unwrap_or(None) },
            |nodes| Message::TrayNodes(nodes.map(Box::new)),
        )
    }

    pub(super) fn tray_nodes_loaded(&mut self, nodes: Option<Nodes>) -> Task<Message> {
        self.tray_nodes.loading = false;
        if !self.snapshot.running {
            return Task::none();
        }
        self.set_tray_nodes(nodes);
        let Some(group) = self.untested_tray_group() else {
            return Task::none();
        };
        let batch = DelayBatch::Group(group.clone());
        self.tray_nodes.testing = Some(group);
        let task = self.update(Message::GroupDelay(batch.clone()));
        if self.testing_groups.contains_key(&batch) {
            self.sync_tray_nodes();
        } else {
            self.tray_nodes.testing = None;
        }
        task
    }

    pub(super) fn set_tray_nodes(&mut self, nodes: Option<Nodes>) {
        self.tray_nodes.nodes = nodes.map(|mut nodes| {
            nodes.fill_missing_group();
            nodes
        });
        self.tray_nodes.order.clear();
        self.sync_tray_nodes();
    }

    /// Publishes current delays. Does nothing until a menu has been loaded.
    pub(super) fn sync_tray_nodes(&mut self) {
        let menu = self.tray_node_menu();
        if let Some(tray) = &self.tray {
            tray.nodes(menu);
        }
    }

    /// Whether the finished measurement was started by the tray menu. Its
    /// results are already visible there and need no separate message.
    pub(super) fn finish_tray_test(&mut self, group: &DelayBatch) -> bool {
        let finished = matches!(group, DelayBatch::Group(name) if self.tray_nodes.testing.as_ref() == Some(name));
        if finished {
            self.tray_nodes.testing = None;
        }
        finished
    }

    pub(super) fn cancel_tray_test(&mut self) {
        if self.tray_nodes.testing.take().is_some() {
            self.sync_tray_nodes();
        }
    }

    pub(super) fn tray_test_targets(&self, group: &str) -> Option<BTreeSet<String>> {
        let nodes = self.tray_nodes.nodes.as_ref()?;
        (self.tray_nodes.testing.as_deref() == Some(group))
            .then(|| clash_of_rust::api::delay_group_targets(&nodes.proxies, group))
    }

    fn tray_delay(&self, nodes: &Nodes, name: &str) -> Option<u32> {
        proxy_order::entry_delay(name, &nodes.proxies, |name| {
            self.own_delay_in(name, &nodes.proxies)
        })
    }

    fn tray_testing(&self, nodes: &Nodes, name: &str) -> bool {
        proxy_order::entry_testing(
            name,
            &nodes.proxies,
            |name| self.is_node_testing_direct(name),
            |name| self.own_delay_in(name, &nodes.proxies).is_some(),
        )
    }

    fn untested_tray_group(&self) -> Option<String> {
        let nodes = self.tray_nodes.nodes.as_ref().filter(|n| !n.locked)?;
        // A direct route is measured along with its group, but scheduled checks
        // skip it, so a missing result there must not start a measurement.
        let targets = clash_of_rust::api::delay_all_targets(&nodes.proxies);
        nodes.proxies.proxies[nodes.group.as_str()]
            .all
            .iter()
            .any(|name| {
                self.tray_delay(nodes, name).is_none()
                    && !self.tray_testing(nodes, name)
                    && clash_client_core::active_route::from_snapshot(name, &nodes.proxies)
                        .is_some_and(|leaf| targets.contains(leaf.as_str()))
            })
            .then(|| nodes.group.clone())
    }

    pub(super) fn tray_node_menu(&mut self) -> Option<tray::NodeMenu> {
        let nodes = self.tray_nodes.nodes.as_ref()?;
        let members = &nodes.proxies.proxies[nodes.group.as_str()].all;
        let measuring = members.iter().any(|name| self.tray_testing(nodes, name));
        let order = if !measuring || self.tray_nodes.order.is_empty() {
            let mut order = proxy_order::sorted_indices(
                members,
                self.node_sort,
                |name| self.tray_delay(nodes, name),
                |_| true,
            );
            order.truncate(MAX_ROWS);
            order
        } else {
            self.tray_nodes.order.clone()
        };
        let menu = tray::NodeMenu {
            group: nodes.group.clone(),
            selected: nodes.selected.clone(),
            rows: order
                .iter()
                .map(|&index| {
                    let name = members[index].as_str();
                    tray::NodeRow {
                        name: name.into(),
                        delay: if self.tray_testing(nodes, name) {
                            tray::NodeDelay::Testing
                        } else {
                            tray::NodeDelay::Measured(self.tray_delay(nodes, name))
                        },
                    }
                })
                .collect(),
            more: nodes.total > order.len(),
            locked: nodes.locked,
        };
        self.tray_nodes.order = order;
        Some(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes(delays: [Option<u32>; 3], locked: bool) -> Nodes {
        let history = |delay: Option<u32>| match delay {
            Some(delay) => serde_json::json!([{ "delay": delay }]),
            None => serde_json::json!([]),
        };
        let proxies = serde_json::from_value(serde_json::json!({"proxies":{
            "Main":{"type":"Selector","now":"n10","all":["n10","n2","DIRECT","n1"]},
            "n10":{"type":"ss","history":history(delays[0])},
            "n2":{"type":"ss","history":history(delays[1])},
            "n1":{"type":"ss","history":history(delays[2])},
            "DIRECT":{"type":"Direct"}
        }}))
        .unwrap();
        let mut nodes = Nodes::new("Main", proxies, None).unwrap();
        nodes.locked = locked;
        nodes
    }

    fn app() -> App {
        let mut app = App::initial_state(Err(anyhow::anyhow!("tray test")), None);
        app.snapshot.running = true;
        // Without an engine the app starts with a visible startup error.
        app.notice_visible = false;
        app
    }

    fn names(app: &mut App) -> Vec<String> {
        let menu = app.tray_node_menu().unwrap();
        menu.rows.into_iter().map(|row| row.name).collect()
    }

    #[test]
    fn rows_follow_the_order_chosen_on_the_proxies_page() {
        let mut app = app();
        for (sort, expected) in [
            (NodeSort::Original, ["n10", "n2", "DIRECT", "n1"]),
            (NodeSort::Name, ["DIRECT", "n1", "n2", "n10"]),
            (NodeSort::LatencyAscending, ["DIRECT", "n2", "n10", "n1"]),
            (NodeSort::LatencyDescending, ["DIRECT", "n10", "n2", "n1"]),
        ] {
            app.node_sort = sort;
            let _ = app.tray_nodes_loaded(Some(nodes([Some(90), Some(30), Some(0)], false)));
            assert_eq!(names(&mut app), expected, "{sort:?}");
        }
        let menu = app.tray_node_menu().unwrap();
        assert_eq!(menu.selected, "n10");
        assert!(!menu.more);
        assert_eq!(menu.rows[1].delay, tray::NodeDelay::Measured(Some(90)));
        // Results shown on the page take precedence over the core's history.
        app.node_delays.insert("n10".into(), 12);
        let menu = app.tray_node_menu().unwrap();
        assert_eq!(menu.rows[2].delay, tray::NodeDelay::Measured(Some(12)));
    }

    #[test]
    fn long_groups_are_sorted_before_they_are_shortened() {
        let mut app = app();
        app.node_sort = NodeSort::Name;
        let all: Vec<_> = (0..250).rev().map(|n| format!("n{n}")).collect();
        let proxies = serde_json::from_value(
            serde_json::json!({"proxies":{"Main":{"type":"Selector","now":"n0","all":all}}}),
        )
        .unwrap();
        app.set_tray_nodes(Nodes::new("Main", proxies, None));
        let menu = app.tray_node_menu().unwrap();
        assert!(menu.more);
        assert_eq!(menu.rows.len(), MAX_ROWS);
        assert_eq!(menu.rows[0].name, "n0");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn opening_the_menu_measures_only_unknown_nodes_and_sorts_when_finished() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = app();
        app.engine = Some(ui_tests::idle_engine(temp.path()));
        app.working = false;
        app.node_sort = NodeSort::LatencyAscending;

        // Known results, including a timeout, and a locked group stay as they are.
        let _ = app.tray_nodes_loaded(Some(nodes([Some(90), Some(30), Some(0)], false)));
        assert!(app.testing_groups.is_empty());
        let _ = app.tray_nodes_loaded(Some(nodes([None; 3], true)));
        assert!(app.testing_groups.is_empty());

        let _ = app.tray_nodes_loaded(Some(nodes([Some(90), None, None], false)));
        let batch = DelayBatch::Group("Main".into());
        assert_eq!(app.testing_groups[&batch].len(), 4);
        let before = names(&mut app);
        let menu = app.tray_node_menu().unwrap();
        assert!(
            menu.rows
                .iter()
                .all(|row| row.delay == tray::NodeDelay::Testing)
        );
        // Opening the menu again joins the running measurement.
        let _ = app.tray_nodes_loaded(Some(nodes([Some(90), None, None], false)));
        assert_eq!(app.testing_groups.len(), 1);
        let before_results = names(&mut app);
        assert_eq!(before.len(), before_results.len());

        let generation = app.delay_generation;
        for (node, delay) in [("n1", 10), ("n2", 50), ("DIRECT", 5)] {
            let _ = app.update(Message::GroupDelayProgress(
                generation,
                batch.clone(),
                node.into(),
                delay,
            ));
            assert_eq!(names(&mut app), before_results, "rows must hold still");
        }
        let results = BTreeMap::from([
            ("n1".into(), 10),
            ("n2".into(), 50),
            ("n10".into(), 20),
            ("DIRECT".into(), 5),
        ]);
        let _ = app.update(Message::GroupDelayDone(generation, batch, Ok(results)));
        assert_eq!(names(&mut app), ["DIRECT", "n1", "n10", "n2"]);
        assert!(!app.notice_visible, "the menu already shows the results");
        assert!(app.tray_nodes.testing.is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn closing_the_window_during_a_tray_measurement_leaves_no_testing_rows() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = app();
        app.engine = Some(ui_tests::idle_engine(temp.path()));
        app.working = false;
        let _ = app.tray_nodes_loaded(Some(nodes([None; 3], false)));
        assert!(app.tray_nodes.testing.is_some());
        app.cancel_manual_delay_checks();
        assert!(app.tray_nodes.testing.is_none());
        assert!(
            app.tray_node_menu()
                .unwrap()
                .rows
                .iter()
                .all(|row| row.delay == tray::NodeDelay::Measured(None))
        );
    }
}
