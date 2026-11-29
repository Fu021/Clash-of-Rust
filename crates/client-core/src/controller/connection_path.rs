use super::{Api, Network, connection_preview::sample};
use crate::runtime::logging::LOG_LIMIT;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, net::IpAddr, time::Duration};

const SAMPLE_LIMIT: usize = 24;
const CHAIN_LIMIT: usize = 8;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    #[serde(rename = "type", default)]
    inbound: String,
    #[serde(default)]
    network: Network,
    #[serde(default)]
    remote_destination: String,
}

#[derive(Deserialize)]
struct Row {
    #[serde(default)]
    metadata: Metadata,
    #[serde(default, deserialize_with = "sample::<_, String, CHAIN_LIMIT>")]
    chains: (usize, Vec<String>),
    upload: Option<u64>,
    download: Option<u64>,
}

#[derive(Deserialize)]
struct Snapshot {
    #[serde(
        rename = "connections",
        deserialize_with = "sample::<_, Row, SAMPLE_LIMIT>"
    )]
    sample: (usize, Vec<Row>),
}

fn inbound_kind(value: &str) -> &'static str {
    match value {
        "Tun" => "tun",
        "HTTP" => "http",
        "HTTPS" => "http_connect",
        "Socks4" => "socks4",
        "Socks5" => "socks5",
        "Redir" => "redir",
        "TProxy" => "tproxy",
        "Inner" => "internal",
        _ => "unknown",
    }
}

fn address_family(value: &str) -> &'static str {
    match value
        .parse::<IpAddr>()
        .map(|address| address.to_canonical())
    {
        Ok(IpAddr::V4(_)) => "ipv4",
        Ok(IpAddr::V6(_)) => "ipv6",
        Err(_) => "unknown",
    }
}

fn named_outbound(name: String, aliases: &mut BTreeMap<String, usize>) -> Value {
    match name.as_str() {
        "DIRECT" | "COMPATIBLE" | "REJECT" | "REJECT-DROP" | "PASS" => json!(name),
        "" => Value::Null,
        _ => {
            let next = aliases.len() + 1;
            json!(*aliases.entry(name).or_insert(next))
        }
    }
}

impl Snapshot {
    fn report(self) -> Value {
        let (count, rows) = self.sample;
        let sampled = rows.len();
        let mut aliases = BTreeMap::new();
        let rows: Vec<_> = rows
            .into_iter()
            .map(|row| {
                let (protocol, stage) = match row.metadata.network {
                    Network::Tcp => ("tcp", "tcp_tracker_created"),
                    Network::Udp => ("udp", "udp_tracker_created"),
                    _ => ("unknown", "unknown"),
                };
                let traffic = match (row.upload, row.download) {
                    (Some(0), Some(0)) => "no_bytes_observed",
                    (Some(_), Some(0)) => "upload_only",
                    (Some(0), Some(_)) => "download_only",
                    (Some(_), Some(_)) => "bidirectional",
                    _ => "unknown",
                };
                let (chain_count, chain) = row.chains;
                let chain_truncated = chain_count > chain.len();
                let outbound_chain: Vec<_> = chain
                    .into_iter()
                    .map(|name| named_outbound(name, &mut aliases))
                    .collect();
                json!({
                    "entry":inbound_kind(&row.metadata.inbound),
                    "protocol":protocol,
                    "outbound_chain":outbound_chain,
                    "chain_truncated":chain_truncated,
                    "reported_remote_family":address_family(&row.metadata.remote_destination),
                    "observed_stage":stage,
                    "traffic":traffic
                })
            })
            .collect();
        json!({
            "state":"collected","captured_at":crate::support::timestamp(),
            "active":count,"truncated":count > sampled,"samples":rows
        })
    }
}

pub async fn connection_paths(api: Option<&Api>) -> Value {
    let Some(api) = api else {
        return json!({"state":"not_sampled"});
    };
    match tokio::time::timeout(Duration::from_secs(3), api.get::<Snapshot>("connections")).await {
        Ok(Ok(snapshot)) => snapshot.report(),
        Ok(Err(_)) => json!({"state":"unknown","reason":"connection_snapshot_failed"}),
        Err(_) => json!({"state":"unknown","reason":"connection_snapshot_timeout"}),
    }
}

pub fn dial_attempts(lines: Option<&[String]>) -> Value {
    let Some(lines) = lines else {
        return json!({"state":"not_sampled"});
    };
    let mut tcp = 0;
    let mut udp = 0;
    for line in lines.iter().rev().take(LOG_LIMIT) {
        let Some(payload) = line
            .strip_prefix("[warning] ")
            .or_else(|| line.strip_prefix("[warn] "))
            .or_else(|| {
                line.strip_prefix("[WARN] [observed_at=")?
                    .split_once("] ")
                    .map(|(_, payload)| payload)
            })
            .or_else(|| {
                line.strip_prefix("time=")?
                    .split_once(" level=warning msg=\"")
                    .map(|(_, payload)| payload)
            })
        else {
            continue;
        };
        if !payload
            .split_once(" --> ")
            .is_some_and(|(_, destination)| destination.contains(" error: "))
        {
            continue;
        }
        if payload.starts_with("[TCP] dial ") {
            tcp += 1;
        } else if payload.starts_with("[UDP] dial ") {
            udp += 1;
        }
    }
    json!({"state":"collected","scope":"recent_core_log","tcp":tcp,"udp":udp})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_use_only_reported_peer_family_and_hide_connection_identifiers() {
        let snapshot: Snapshot = serde_json::from_value(json!({"connections":[
            {"id":"private-id","metadata":{"type":"Tun","network":"tcp",
              "destinationIP":"198.18.0.3","remoteDestination":"2001:db8::3","host":"private.test"},
              "upload":12,"download":0,"chains":["private-node","private-group"]},
            {"metadata":{"type":"HTTPS","network":"tcp","remoteDestination":"::ffff:192.0.2.1"},
              "upload":12,"download":6,"chains":["DIRECT","private-group"]},
            {"metadata":{"type":"Socks5","network":"udp","destinationIP":"2001:db8::3"},
              "upload":0,"download":0,"chains":null},
            {"metadata":{"type":"secret label","remoteDestination":"proxy.example.test"}}
        ]}))
        .unwrap();
        let report = snapshot.report();
        let rows = report["samples"].as_array().unwrap();
        assert_eq!(
            rows[0],
            json!({
                "entry":"tun","protocol":"tcp","outbound_chain":[1,2],"chain_truncated":false,
            "reported_remote_family":"ipv6","observed_stage":"tcp_tracker_created","traffic":"upload_only"
            })
        );
        assert_eq!(rows[1]["entry"], "http_connect");
        assert_eq!(rows[1]["outbound_chain"], json!(["DIRECT", 2]));
        assert_eq!(rows[1]["reported_remote_family"], "ipv4");
        assert_eq!(rows[1]["traffic"], "bidirectional");
        assert_eq!(rows[2]["reported_remote_family"], "unknown");
        assert_eq!(rows[2]["observed_stage"], "udp_tracker_created");
        assert_eq!(rows[3]["entry"], "unknown");
        assert_eq!(rows[3]["traffic"], "unknown");
        let text = report.to_string();
        for private in ["private", "secret", "proxy.example", "198.18.", "2001:db8"] {
            assert!(!text.contains(private));
        }
    }

    #[test]
    fn caps_samples_and_keeps_an_empty_snapshot_distinct_from_invalid_evidence() {
        let mut connections = vec![json!({}); SAMPLE_LIMIT + 2];
        let mut chain = vec!["DIRECT"; CHAIN_LIMIT];
        chain.push("discarded-private-node");
        connections[0] = json!({"chains":chain});
        let snapshot: Snapshot =
            serde_json::from_value(json!({"connections":connections})).unwrap();
        let report = snapshot.report();
        assert_eq!(report["active"], SAMPLE_LIMIT + 2);
        assert_eq!(report["truncated"], true);
        assert_eq!(report["samples"].as_array().unwrap().len(), SAMPLE_LIMIT);
        assert_eq!(report["samples"][0]["chain_truncated"], true);
        assert_eq!(
            report["samples"][0]["outbound_chain"],
            json!(vec!["DIRECT"; CHAIN_LIMIT])
        );
        assert!(serde_json::from_str::<Snapshot>("{}").is_err());
        let idle: Snapshot = serde_json::from_str(r#"{"connections":null}"#).unwrap();
        assert_eq!(idle.report()["active"], 0);
    }

    #[test]
    fn dial_errors_remain_separate_from_tracked_traffic_and_hide_payloads() {
        let lines = vec![
            "[warning] [TCP] dial PRIVATE (match Match/) 127.0.0.1:32 --> private.test:443 error: i/o timeout".into(),
            "[warn] [UDP] dial DIRECT 127.0.0.1:32 --> private.test:443 error: fail".into(),
            "[WARN] [observed_at=2026-11-29T00:00:00Z] [TCP] dial DIRECT 127.0.0.1:32 --> private.test:443 error: fail".into(),
            "time=\"2026-11-29T00:00:00Z\" level=warning msg=\"[TCP] dial DIRECT 127.0.0.1:32 --> private.test:443 error: fail\"".into(),
            "[info] [TCP] 127.0.0.1:32 --> private.test:443 using DIRECT".into(),
            "[warning] [UDP] Parse metadata failed: error: fail".into(),
        ];
        assert_eq!(
            dial_attempts(Some(&lines)),
            json!({
                "state":"collected","scope":"recent_core_log","tcp":3,"udp":1
            })
        );
        assert_eq!(dial_attempts(None)["state"], "not_sampled");
    }
}
