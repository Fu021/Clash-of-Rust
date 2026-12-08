//! Page data shared by clients, with bounded lifetime and explicit release of inactive data.
use crate::api::{Connections, Proxies, Rules};
use crate::model::ProxyMode;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Home,
    Proxies,
    Connections,
    Rules,
    Logs,
    Claude,
    Other,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub version: String,
    pub mode: String,
    pub active_node: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_route: Option<Vec<String>>,
    pub active_group: Option<String>,
    /// The group rule mode starts from, so other modes can rank it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_group: Option<String>,
    pub tun: bool,
    pub system_proxy: bool,
    pub proxies: Proxies,
    pub connections: Connections,
    #[serde(skip)]
    pub connections_sampled_at: Option<Instant>,
    pub connection_count: usize,
    pub rules: Rules,
    pub upload_rate: u64,
    pub download_rate: u64,
    pub logs: Vec<Arc<str>>,
    pub running: bool,
    pub claude_guard: Option<crate::claude_check::guard::Snapshot>,
    #[serde(default)]
    pub protection_status: crate::protection::status::Status,
    #[serde(default)]
    pub subscription_failure: Option<crate::subscription::UpdateFailure>,
}

impl Snapshot {
    pub fn proxy_mode(&self) -> ProxyMode {
        if self.tun {
            ProxyMode::Tun
        } else if self.system_proxy {
            ProxyMode::System
        } else {
            ProxyMode::Off
        }
    }

    /// Release heap-backed page data, including spare vector capacity.
    pub fn retain_scope(&mut self, scope: Scope) {
        if scope != Scope::Claude {
            self.claude_guard = None;
        }
        if scope != Scope::Proxies {
            self.proxies = Proxies::default();
        }
        if scope != Scope::Rules {
            self.rules = Rules::default();
        }
        if scope == Scope::Home {
            self.connections
                .connections
                .truncate(crate::api::CONNECTION_PREVIEW_LIMIT);
            self.connections.connections.shrink_to_fit();
        } else if scope != Scope::Connections {
            self.connections.connections = Vec::new();
            self.connections_sampled_at = None;
        }
        if scope != Scope::Logs {
            self.logs = Vec::new();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proxy_mode_uses_observed_flags_and_survives_page_cleanup() {
        for (tun, system, expected) in [
            (false, false, ProxyMode::Off),
            (false, true, ProxyMode::System),
            (true, false, ProxyMode::Tun),
            (true, true, ProxyMode::Tun),
        ] {
            let mut snapshot = Snapshot {
                tun,
                system_proxy: system,
                ..Default::default()
            };
            snapshot.retain_scope(Scope::Other);
            assert_eq!(snapshot.proxy_mode(), expected);
        }
    }

    #[test]
    fn home_keeps_a_bounded_sample_and_the_actual_total_then_releases_it_on_exit() {
        let mut snapshot = Snapshot {
            connection_count: 100,
            connections_sampled_at: Some(Instant::now()),
            ..Default::default()
        };
        snapshot.connections.connections = (0..100).map(|_| Default::default()).collect();
        snapshot.retain_scope(Scope::Home);
        assert_eq!(snapshot.connection_count, 100);
        assert_eq!(
            snapshot.connections.connections.len(),
            crate::api::CONNECTION_PREVIEW_LIMIT
        );
        assert!(snapshot.connections_sampled_at.is_some());
        snapshot.retain_scope(Scope::Other);
        assert_eq!(snapshot.connections.connections.capacity(), 0);
    }

    #[test]
    fn leaving_a_page_releases_data_and_vector_capacity() {
        let mut snapshot = Snapshot::default();
        snapshot.connections.connections.reserve(10_000);
        snapshot.rules.rules.reserve(10_000);
        snapshot
            .proxies
            .proxies
            .insert("group".into(), Default::default());
        snapshot.logs.push(Arc::from("log"));
        snapshot.retain_scope(Scope::Rules);
        assert_eq!(snapshot.connections.connections.capacity(), 0);
        assert!(snapshot.proxies.proxies.is_empty());
        assert_eq!(snapshot.logs.capacity(), 0);
        assert!(snapshot.rules.rules.capacity() >= 10_000);
        snapshot.retain_scope(Scope::Other);
        assert_eq!(snapshot.rules.rules.capacity(), 0);
    }

    #[test]
    fn page_cleanup_keeps_protection_readiness_without_retaining_guard_routes() {
        let status = crate::protection::status::Status::observe(
            true,
            false,
            true,
            true,
            Some((false, "DNS 接管未就绪")),
        );
        let mut snapshot = Snapshot {
            protection_status: status.clone(),
            claude_guard: Some(Default::default()),
            ..Default::default()
        };
        for scope in [Scope::Home, Scope::Rules, Scope::Logs, Scope::Other] {
            snapshot.retain_scope(scope);
            assert!(snapshot.claude_guard.is_none());
            assert_eq!(snapshot.protection_status, status);
            let decoded: Snapshot =
                serde_json::from_value(serde_json::to_value(&snapshot).unwrap()).unwrap();
            assert_eq!(decoded.protection_status, status);
        }
        let mut legacy = serde_json::to_value(snapshot).unwrap();
        legacy.as_object_mut().unwrap().remove("protection_status");
        let legacy: Snapshot = serde_json::from_value(legacy).unwrap();
        assert_eq!(legacy.protection_status, Default::default());
    }
}
