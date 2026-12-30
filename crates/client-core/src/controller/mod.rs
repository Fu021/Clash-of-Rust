use crate::config::Settings;
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Method, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Read, time::Duration};

mod connection_path;
mod connection_preview;
mod measurement;
mod probe;
pub use connection_path::{connection_paths, dial_attempts};
pub use connection_preview::{CONNECTION_PREVIEW_LIMIT, ConnectionPreview};
use measurement::{Measurement, MeasurementFailure, MeasurementHistory};
pub use measurement::{MeasurementCode, MeasurementDiagnostic};
use probe::{PROBE_CONCURRENCY, ProbeGate, ProbeKey};

const JSON_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Debug)]
struct ApiResponseError(reqwest::StatusCode);

impl std::fmt::Display for ApiResponseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "mihomo API 返回 {}", self.0)
    }
}

impl std::error::Error for ApiResponseError {}

fn local_address_in_use(error: &anyhow::Error) -> bool {
    error.chain().any(|source| {
        source
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::AddrInUse)
    })
}

pub fn response_status(error: &anyhow::Error) -> Option<u16> {
    error
        .downcast_ref::<ApiResponseError>()
        .map(|error| error.0.as_u16())
}

// Backpressure bounds queued response chunks. Dropping the request closes the
// sender, so a cancelled request also wakes the blocking JSON parser.
struct JsonReader {
    receiver: tokio::sync::mpsc::Receiver<std::io::Result<bytes::Bytes>>,
    chunk: std::io::Cursor<bytes::Bytes>,
}

impl Read for JsonReader {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }
        loop {
            let count = self.chunk.read(output)?;
            if count > 0 {
                return Ok(count);
            }
            self.chunk = std::io::Cursor::new(bytes::Bytes::new());
            match self.receiver.blocking_recv() {
                Some(chunk) => self.chunk = std::io::Cursor::new(chunk?),
                None => return Ok(0),
            }
        }
    }
}

async fn decode_json<T: DeserializeOwned + Send + 'static>(
    response: reqwest::Response,
) -> Result<T> {
    decode_json_with(response, |reader| serde_json::from_reader(reader)).await
}

async fn decode_json_with<T: Send + 'static>(
    mut response: reqwest::Response,
    decode: impl FnOnce(std::io::BufReader<JsonReader>) -> serde_json::Result<T> + Send + 'static,
) -> Result<T> {
    if response
        .content_length()
        .is_some_and(|size| size > JSON_LIMIT as u64)
    {
        bail!("mihomo API 响应超过 32 MiB 限制");
    }
    let (sender, receiver) = tokio::sync::mpsc::channel(2);
    let parser = tokio::task::spawn_blocking(move || {
        decode(std::io::BufReader::with_capacity(
            64 * 1024,
            JsonReader {
                receiver,
                chunk: std::io::Cursor::new(bytes::Bytes::new()),
            },
        ))
    });
    let mut size = 0;
    'response: loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                size += chunk.len();
                if size > JSON_LIMIT {
                    let _ = sender
                        .send(Err(std::io::Error::other("API 响应超过 32 MiB 限制")))
                        .await;
                    break;
                }
                for start in (0..chunk.len()).step_by(16 * 1024) {
                    let end = (start + 16 * 1024).min(chunk.len());
                    if sender.send(Ok(chunk.slice(start..end))).await.is_err() {
                        break 'response;
                    }
                }
            }
            Ok(None) => break,
            Err(error) => {
                let _ = sender.send(Err(std::io::Error::other(error))).await;
                break;
            }
        }
    }
    drop(sender);
    Ok(parser.await??)
}

#[derive(Default, Deserialize)]
pub struct ConfigStatus {
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub tun: TunStatus,
}

#[derive(Default, Deserialize)]
pub struct TunStatus {
    #[serde(default)]
    pub enable: bool,
}

/// Header polling needs only the current selection, not members or delay history.
#[derive(Debug, Default, Deserialize)]
pub struct ProxySelection {
    #[serde(default)]
    pub now: String,
    #[serde(rename = "type", default)]
    pub kind: Text,
}

// Go serializes nil slices as null, rather than []. Both are valid API responses.
fn null_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Clone)]
pub struct Api {
    pub client: Client,
    base: Url,
    secret: String,
    measurements: MeasurementHistory,
    probes: ProbeGate,
}

const DEFAULT_PROBE_URL: &str = "https://www.gstatic.com/generate_204";
/// The kernel gives up after 5 s; the margin absorbs controller scheduling
/// while overlapping checks queue on the shared probe permits.
const PROBE_REQUEST_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_millis(1500)
} else {
    Duration::from_secs(10)
};

#[derive(Default)]
struct ProbeOutcome {
    values: BTreeMap<ProbeKey, u32>,
    failures: usize,
    failure: Option<(String, anyhow::Error)>,
}

impl ProbeOutcome {
    fn fail(&mut self, phase: String, error: anyhow::Error) {
        self.failures += 1;
        if self.failure.is_none() {
            self.failure = Some((phase, error));
        }
    }

    fn into_result(
        self,
        measurement: &mut Measurement,
        delays: BTreeMap<String, u32>,
    ) -> Result<BTreeMap<String, u32>> {
        match self.failure {
            Some((phase, error)) => {
                measurement.phase(&phase);
                Err(error.context(format!(
                    "{} 项测速请求未完成，未判定节点失联",
                    self.failures
                )))
            }
            None => Ok(delays),
        }
    }
}

// The pool belongs to one deserialized document, never to the process lifetime.
// Reader-backed serde can borrow its scratch string here, avoiding temporary
// allocations when a name/type already exists in this snapshot.
thread_local! {
    static TEXT_POOL: std::cell::RefCell<Option<std::collections::HashSet<std::sync::Arc<str>>>> = const { std::cell::RefCell::new(None) };
}
struct TextScope(Option<std::collections::HashSet<std::sync::Arc<str>>>);
impl TextScope {
    fn new() -> Self {
        Self(TEXT_POOL.with(|pool| pool.replace(Some(Default::default()))))
    }
}
impl Drop for TextScope {
    fn drop(&mut self) {
        TEXT_POOL.with(|pool| {
            pool.replace(self.0.take());
        });
    }
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Text(std::sync::Arc<str>);
impl Text {
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn shared(&self) -> std::sync::Arc<str> {
        self.0.clone()
    }
}
impl From<&str> for Text {
    fn from(value: &str) -> Self {
        TEXT_POOL.with(|pool| {
            let mut pool = pool.borrow_mut();
            if let Some(pool) = pool.as_mut() {
                if let Some(found) = pool.get(value) {
                    return Self(found.clone());
                }
                let text: std::sync::Arc<str> = value.into();
                pool.insert(text.clone());
                Self(text)
            } else {
                Self(value.into())
            }
        })
    }
}
impl From<String> for Text {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}
impl Default for Text {
    fn default() -> Self {
        Self::from("")
    }
}
impl std::ops::Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}
impl AsRef<str> for Text {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}
impl std::borrow::Borrow<str> for Text {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}
impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_str().fmt(f)
    }
}
impl PartialEq<&str> for Text {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}
impl Serialize for Text {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self)
    }
}
impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = Text;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a string")
            }
            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Text, E> {
                Ok(Text::from(text))
            }
            fn visit_string<E: serde::de::Error>(self, text: String) -> Result<Text, E> {
                Ok(Text::from(text))
            }
        }
        deserializer.deserialize_str(Visitor)
    }
}
fn compact_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    let mut values = null_default::<D, Vec<T>>(deserializer)?;
    values.shrink_to_fit();
    Ok(values)
}
fn last_delay<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = Option<u32>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a delay array or null")
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            let mut last = None;
            while let Some(delay) = seq.next_element::<Delay>()? {
                last = Some(delay.delay);
            }
            Ok(last)
        }
    }
    deserializer.deserialize_any(Visitor)
}
fn serialize_delay<S: serde::Serializer>(
    delay: &Option<u32>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    let mut seq = serializer.serialize_seq(Some(usize::from(delay.is_some())))?;
    if let Some(delay) = delay {
        seq.serialize_element(&Delay { delay: *delay })?;
    }
    seq.end()
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Proxy {
    #[serde(rename = "type", default)]
    pub kind: Text,
    #[serde(default)]
    pub now: Text,
    #[serde(rename = "testUrl", default)]
    pub test_url: Text,
    #[serde(rename = "expectedStatus", default)]
    pub expected_status: Text,
    #[serde(default)]
    pub fixed: Text,
    #[serde(default, deserialize_with = "compact_vec")]
    pub all: Vec<Text>,
    #[serde(
        rename = "history",
        default,
        deserialize_with = "last_delay",
        serialize_with = "serialize_delay"
    )]
    pub delay: Option<u32>,
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Delay {
    #[serde(default)]
    pub delay: u32,
}

fn automatic(proxy: &Proxy) -> bool {
    matches!(proxy.kind.as_str(), "URLTest" | "Fallback") && !proxy.all.is_empty()
}

fn group_depends_on_pending<'a>(
    group: &str,
    members: impl IntoIterator<Item = &'a str>,
    pending: &std::collections::BTreeSet<&str>,
    proxies: &Proxies,
) -> bool {
    let mut visited = std::collections::BTreeSet::from([group]);
    let mut stack: Vec<&str> = members.into_iter().collect();
    while let Some(name) = stack.pop() {
        if !visited.insert(name) {
            continue;
        }
        if pending.contains(name) {
            return true;
        }
        if let Some(proxy) = proxies.proxies.get(name) {
            for child in &proxy.all {
                if !visited.contains(child.as_str()) {
                    stack.push(child.as_str());
                }
            }
        }
    }
    false
}

fn delay_eligible(proxies: &Proxies, name: &Text, direct: bool) -> bool {
    proxies.proxies.get(name.as_str()).is_none_or(|p| {
        !matches!(p.kind.as_str(), "Reject" | "Pass" | "Compatible")
            && (direct || p.kind != "Direct")
    })
}

fn delay_group_roots(proxies: &Proxies, group: &str) -> Option<Vec<Text>> {
    let current = proxies.proxies.get(group).filter(|p| !p.all.is_empty())?;
    Some(if automatic(current) {
        vec![Text::from(group)]
    } else {
        current.all.clone()
    })
}

fn delay_all_roots(proxies: &Proxies) -> Vec<Text> {
    proxies
        .proxies
        .values()
        .flat_map(|proxy| proxy.all.iter())
        .chain(
            proxies
                .proxies
                .iter()
                .filter(|(_, proxy)| automatic(proxy))
                .map(|(name, _)| name),
        )
        .filter(|name| {
            proxies.proxies.get(name.as_str()).is_none_or(|proxy| {
                (proxy.all.is_empty() || automatic(proxy))
                    && !matches!(
                        proxy.kind.as_str(),
                        "Direct" | "Reject" | "Compatible" | "Pass"
                    )
            })
        })
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

struct DelayPlan {
    automatic_groups: Vec<(Text, Vec<Text>)>,
    targets: Vec<Text>,
    missing: std::collections::BTreeSet<Text>,
}

impl DelayPlan {
    fn build(proxies: &Proxies, roots: Vec<Text>, direct: bool) -> Self {
        // Visit child groups first, without recursion or an unbounded fan-out.
        // Native /group/{name}/delay probes every member concurrently; keeping
        // individual requests preserves this client's shared probe bound.
        let mut seen = std::collections::BTreeSet::new();
        let mut stack: Vec<_> = roots.iter().cloned().map(|name| (name, false)).collect();
        let mut automatic_names = Vec::new();
        while let Some((name, expanded)) = stack.pop() {
            if expanded {
                if proxies.proxies.get(name.as_str()).is_some_and(automatic) {
                    automatic_names.push(name);
                }
                continue;
            }
            if !seen.insert(name.clone()) {
                continue;
            }
            stack.push((name.clone(), true));
            if let Some(proxy) = proxies.proxies.get(name.as_str()) {
                for member in proxy.all.iter().rev() {
                    if !seen.contains(member) {
                        stack.push((member.clone(), false));
                    }
                }
            }
        }
        let missing = seen
            .into_iter()
            .filter(|name| !proxies.proxies.contains_key(name.as_str()))
            .collect::<std::collections::BTreeSet<_>>();
        let covered: std::collections::BTreeSet<_> = automatic_names
            .iter()
            .filter_map(|name| proxies.proxies.get(name.as_str()))
            .flat_map(|proxy| proxy.all.iter().cloned())
            .collect();
        let automatic_groups = automatic_names
            .into_iter()
            .map(|name| {
                let members = proxies.proxies[name.as_str()]
                    .all
                    .iter()
                    .filter(|member| delay_eligible(proxies, member, direct))
                    .cloned()
                    .collect();
                (name, members)
            })
            .collect();
        let targets = roots
            .into_iter()
            .filter(|name| {
                delay_eligible(proxies, name, direct)
                    && !covered.contains(name)
                    && !proxies.proxies.get(name.as_str()).is_some_and(automatic)
            })
            .collect();
        Self {
            automatic_groups,
            targets,
            missing,
        }
    }

    fn planned_nodes(&self) -> std::collections::BTreeSet<String> {
        let mut nodes = std::collections::BTreeSet::new();
        for (group, members) in &self.automatic_groups {
            nodes.insert(group.to_string());
            for member in members {
                nodes.insert(member.to_string());
            }
        }
        for target in &self.targets {
            nodes.insert(target.to_string());
        }
        nodes
    }
}

/// Nodes and automatic groups that [`Api::delay_group_with`] will measure.
pub fn delay_group_targets(proxies: &Proxies, group: &str) -> std::collections::BTreeSet<String> {
    let Some(roots) = delay_group_roots(proxies, group) else {
        return std::collections::BTreeSet::new();
    };
    DelayPlan::build(proxies, roots, true).planned_nodes()
}

/// Nodes and automatic groups that [`Api::delay_all_nodes_with`] will measure.
pub fn delay_all_targets(proxies: &Proxies) -> std::collections::BTreeSet<String> {
    let roots = delay_all_roots(proxies);
    DelayPlan::build(proxies, roots, false).planned_nodes()
}

/// Nodes and automatic groups that [`Api::delay_node_with`] will measure.
pub fn delay_node_targets(proxies: &Proxies, name: &str) -> std::collections::BTreeSet<String> {
    if proxies.proxies.get(name).is_some_and(automatic) {
        delay_group_targets(proxies, name)
    } else if name.is_empty() {
        std::collections::BTreeSet::new()
    } else {
        std::collections::BTreeSet::from([name.to_owned()])
    }
}

fn recovery_targets(proxies: &Proxies) -> std::collections::BTreeSet<Text> {
    proxies
        .proxies
        .iter()
        .filter(|(_, proxy)| proxy.all.is_empty())
        .map(|(name, _)| name)
        .chain(proxies.proxies.values().flat_map(|proxy| proxy.all.iter()))
        .filter(|name| {
            proxies.proxies.get(name.as_str()).is_none_or(|proxy| {
                proxy.all.is_empty()
                    && !matches!(
                        proxy.kind.as_str(),
                        "Direct" | "Reject" | "Compatible" | "Pass"
                    )
            })
        })
        .cloned()
        .collect()
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Proxies {
    pub proxies: BTreeMap<Text, Proxy>,
}
impl<'de> Deserialize<'de> for Proxies {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let _scope = TextScope::new();
        #[derive(Deserialize)]
        struct Document {
            #[serde(default, deserialize_with = "null_default")]
            proxies: BTreeMap<Text, Proxy>,
        }
        Ok(Self {
            proxies: Document::deserialize(deserializer)?.proxies,
        })
    }
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Rule {
    #[serde(rename = "type", default)]
    pub kind: Text,
    #[serde(default)]
    pub payload: Box<str>,
    #[serde(default)]
    pub proxy: Text,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Rules {
    pub rules: Vec<Rule>,
}
impl<'de> Deserialize<'de> for Rules {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let _scope = TextScope::new();
        #[derive(Deserialize)]
        struct Document {
            #[serde(default, deserialize_with = "compact_vec")]
            rules: Vec<Rule>,
        }
        Ok(Self {
            rules: Document::deserialize(deserializer)?.rules,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Network {
    Tcp,
    Udp,
    Other(Box<str>),
}
impl Default for Network {
    fn default() -> Self {
        Self::Other(Box::default())
    }
}
impl Network {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
            Self::Other(value) => value,
        }
    }
}
impl std::fmt::Display for Network {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_str().fmt(f)
    }
}
impl Serialize for Network {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}
impl<'de> Deserialize<'de> for Network {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = Network;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a network name")
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Network, E> {
                Ok(match value {
                    "tcp" => Network::Tcp,
                    "udp" => Network::Udp,
                    _ => Network::Other(value.into()),
                })
            }
        }
        deserializer.deserialize_str(Visitor)
    }
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Metadata {
    #[serde(default)]
    pub host: Box<str>,
    #[serde(rename = "sniffHost", default)]
    pub sniff_host: Text,
    #[serde(rename = "destinationIP", default)]
    pub destination_ip: Box<str>,
    #[serde(rename = "destinationPort", default)]
    pub destination_port: Text,
    #[serde(default)]
    pub network: Network,
    #[serde(default)]
    pub process: Text,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionRates {
    pub upload: u64,
    pub download: u64,
}
/// Only what is needed to find connections that use a proxy node.
#[derive(Default, Deserialize)]
struct ProxiedConnections {
    #[serde(default, deserialize_with = "compact_vec")]
    connections: Vec<ConnectionExit>,
}
#[derive(Deserialize)]
struct ConnectionExit {
    id: Box<str>,
    #[serde(default, deserialize_with = "compact_vec")]
    chains: Vec<Box<str>>,
}
impl ConnectionExit {
    fn proxied(&self) -> bool {
        !self.chains.iter().any(|name| {
            matches!(
                name.as_ref(),
                "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE"
            )
        })
    }

    /// The chain lists the final outbound first and the outermost group last,
    /// so a group's choice comes right before the group itself.
    fn left_behind(&self, group: &str, node: &str) -> bool {
        self.chains
            .windows(2)
            .any(|pair| pair[1].as_ref() == group && pair[0].as_ref() != node)
    }
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Connection {
    pub id: Box<str>,
    #[serde(default)]
    pub metadata: Metadata,
    #[serde(default)]
    pub upload: u64,
    #[serde(default)]
    pub download: u64,
    #[serde(skip)]
    pub rates: Option<ConnectionRates>,
    #[serde(default, deserialize_with = "compact_vec")]
    pub chains: Vec<Text>,
    #[serde(default)]
    pub rule: Text,
    #[serde(rename = "rulePayload", default)]
    pub rule_payload: Text,
    #[serde(default)]
    pub start: Box<str>,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Connections {
    #[serde(rename = "uploadTotal")]
    pub upload_total: u64,
    #[serde(rename = "downloadTotal")]
    pub download_total: u64,
    pub connections: Vec<Connection>,
}
impl<'de> Deserialize<'de> for Connections {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let _scope = TextScope::new();
        #[derive(Deserialize)]
        struct Document {
            #[serde(rename = "uploadTotal", default)]
            upload_total: u64,
            #[serde(rename = "downloadTotal", default)]
            download_total: u64,
            #[serde(default, deserialize_with = "compact_vec")]
            connections: Vec<Connection>,
        }
        let value = Document::deserialize(deserializer)?;
        Ok(Self {
            upload_total: value.upload_total,
            download_total: value.download_total,
            connections: value.connections,
        })
    }
}

/// Background indicators need counts and totals without allocating connection metadata.
#[derive(Debug, Default, Deserialize)]
pub struct ConnectionStats {
    #[serde(rename = "uploadTotal", default)]
    pub upload_total: u64,
    #[serde(rename = "downloadTotal", default)]
    pub download_total: u64,
    #[serde(
        rename = "connections",
        default,
        deserialize_with = "count_connections"
    )]
    pub count: usize,
}

fn count_connections<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    struct Counter;
    impl<'de> serde::de::Visitor<'de> for Counter {
        type Value = usize;
        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a connection array or null")
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<usize, E> {
            Ok(0)
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<usize, A::Error> {
            let mut count = 0;
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                count += 1;
            }
            Ok(count)
        }
    }
    deserializer.deserialize_any(Counter)
}

impl Api {
    pub async fn application_provider_targets(&self) -> Result<BTreeMap<String, Vec<String>>> {
        #[derive(Deserialize)]
        struct Node {
            name: String,
        }
        #[derive(Deserialize)]
        struct Provider {
            #[serde(default)]
            proxies: Vec<Node>,
        }
        #[derive(Deserialize)]
        struct Providers {
            providers: BTreeMap<String, Provider>,
        }
        let response = self
            .read_response(self.url(&["providers", "proxies"])?)
            .await?;
        let providers: Providers = decode_json(Self::checked(response).await?).await?;
        Ok(providers
            .providers
            .into_iter()
            .map(|(name, provider)| {
                (
                    name,
                    provider.proxies.into_iter().map(|node| node.name).collect(),
                )
            })
            .collect())
    }

    pub async fn provider_leaf(&self, name: &str) -> Result<Option<(String, String)>> {
        #[derive(Deserialize)]
        struct Node {
            name: String,
            #[serde(rename = "type")]
            kind: String,
        }
        #[derive(Deserialize)]
        struct Provider {
            #[serde(default)]
            proxies: Vec<Node>,
        }
        #[derive(Deserialize)]
        struct Providers {
            providers: BTreeMap<String, Provider>,
        }
        let response = self
            .request(Method::GET, self.url(&["providers", "proxies"])?)
            .send()
            .await?;
        let sources: Providers = decode_json(Self::checked(response).await?).await?;
        let mut found = None;
        for (provider, source) in sources.providers {
            for node in source.proxies {
                if node.name == name {
                    if found.is_some() {
                        bail!("代理集合中存在同名节点，请改名后再开启 Claude 保护");
                    }
                    found = Some((provider.clone(), node.kind));
                }
            }
        }
        Ok(found)
    }
    fn controller_client() -> reqwest::ClientBuilder {
        crate::network::client_builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(2))
    }

    fn fresh_client() -> Result<Client> {
        Ok(Self::controller_client()
            .pool_max_idle_per_host(0)
            .build()?)
    }

    pub fn new(settings: &Settings) -> Result<Self> {
        Ok(Self {
            // Visible polls issue several sequential GETs each second. Keep the
            // connection alive across both foreground and five-second tray polls.
            client: Self::controller_client()
                .pool_max_idle_per_host(2)
                .pool_idle_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(8))
                .build()?,
            base: Url::parse(&format!("http://127.0.0.1:{}/", settings.controller_port))?,
            secret: settings.secret.clone(),
            measurements: Default::default(),
            probes: ProbeGate::default(),
        })
    }
    pub fn reconfigured(&self, settings: &Settings) -> Result<Self> {
        if self.base.port() == Some(settings.controller_port) && self.secret == settings.secret {
            return Ok(self.clone());
        }
        let mut api = Self::new(settings)?;
        api.measurements = self.measurements.clone();
        Ok(api)
    }
    pub fn url(&self, segments: &[&str]) -> Result<Url> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| anyhow::anyhow!("无效 API URL"))?
            .clear()
            .extend(segments);
        Ok(url)
    }
    pub fn request(&self, method: Method, url: Url) -> reqwest::RequestBuilder {
        self.client.request(method, url).bearer_auth(&self.secret)
    }
    async fn read_response(&self, url: Url) -> Result<reqwest::Response> {
        self.read_request(self.request(Method::GET, url)).await
    }
    async fn read_request(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
        let retry = request.try_clone().context("无法重建控制查询")?;
        let first = match tokio::time::timeout(Duration::from_secs(8), request.send()).await {
            Ok(Ok(response)) => return Ok(response),
            Ok(Err(error)) if !error.is_timeout() && !error.is_connect() && !error.is_request() => {
                return Err(error.into());
            }
            Ok(Err(error)) => anyhow::Error::from(error),
            Err(error) => anyhow::Error::from(error),
        };
        // Another connect cannot immediately free a local source port (WSAEADDRINUSE).
        if local_address_in_use(&first) {
            return Err(first);
        }
        // Never borrow a second stale connection from the same pool. Only
        // read-only queries reach this path, and the log stream has no body deadline.
        let fresh = Self::fresh_client()?;
        tokio::time::timeout(Duration::from_secs(2), fresh.execute(retry.build()?))
            .await
            .context("控制查询重试超时")
            .and_then(|result| result.map_err(anyhow::Error::from))
            .context(first)
            .context("mihomo 控制查询失败，已用新连接重试一次")
    }
    async fn checked(response: reqwest::Response) -> Result<reqwest::Response> {
        let status = response.status();
        if !status.is_success() {
            // Do not include arbitrary server bodies or subscription URLs in diagnostics.
            return Err(ApiResponseError(status).into());
        }
        Ok(response)
    }
    pub async fn get<T: DeserializeOwned + Send + 'static>(&self, path: &str) -> Result<T> {
        let response = self
            .read_response(self.url(&[path])?)
            .await
            .context("无法连接 mihomo 控制接口")?;
        decode_json(Self::checked(response).await?).await
    }
    /// Decode a bounded streaming response without buffering the entire document.
    pub async fn get_decoded<T: Send + 'static>(
        &self,
        path: &str,
        decode: impl FnOnce(&mut dyn Read) -> serde_json::Result<T> + Send + 'static,
    ) -> Result<T> {
        let response = self.read_response(self.url(&[path])?).await?;
        decode_json_with(Self::checked(response).await?, move |mut reader| {
            decode(&mut reader)
        })
        .await
    }
    pub async fn proxy_selection(&self, name: &str) -> Result<Option<ProxySelection>> {
        let response = self.read_response(self.url(&["proxies", name])?).await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None); // Provider members do not have a /proxies/{name} entry.
        }
        decode_json(Self::checked(response).await?).await.map(Some)
    }
    pub async fn proxy_nodes(&self, name: &str) -> Result<Proxy> {
        let response = self.read_response(self.url(&["proxies", name])?).await?;
        decode_json(Self::checked(response).await?).await
    }
    pub async fn patch(&self, body: Value) -> Result<()> {
        Self::checked(
            self.request(Method::PATCH, self.url(&["configs"])?)
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }
    pub async fn reload(&self, payload: &str) -> Result<()> {
        self.reload_config(payload, true).await
    }
    async fn reload_config(&self, payload: &str, force: bool) -> Result<()> {
        #[derive(Serialize)]
        struct Payload<'a> {
            payload: &'a str,
        }
        let mut url = self.url(&["configs"])?;
        url.query_pairs_mut()
            .append_pair("force", if force { "true" } else { "false" });
        Self::checked(
            self.request(Method::PUT, url)
                .json(&Payload { payload })
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }
    /// Reapply only the current runtime configuration after the host reconnects.
    pub async fn refresh_network(&self, payload: &str) -> Result<()> {
        self.reload_in_place(payload).await?;
        self.close_connections().await
    }
    /// Load a configuration without interrupting open connections. The core
    /// flushes its interface cache and resets resolver connections on reload.
    /// Keep inbound listeners, fake-IP mappings and live user choices.
    pub async fn reload_in_place(&self, payload: &str) -> Result<()> {
        let config: Value = self.get("configs").await?;
        let mode = config["mode"].as_str().unwrap_or_default();
        ensure!(
            matches!(mode, "rule" | "global" | "direct"),
            "网络恢复时读取到无效运行模式"
        );
        let tun = config["tun"]["enable"]
            .as_bool()
            .context("网络恢复时未取得实际 TUN 状态")?;
        let proxies: Proxies = self.get("proxies").await?;
        let selectors: BTreeMap<_, _> = proxies
            .proxies
            .into_iter()
            .filter(|(_, proxy)| proxy.kind == "Selector" && !proxy.now.is_empty())
            .map(|(name, proxy)| (name, proxy.now))
            .collect();
        let mut payload: yaml_serde::Value = yaml_serde::from_str(payload)?;
        ensure!(payload.is_mapping(), "运行配置必须是 YAML 对象");
        payload["mode"] = yaml_serde::Value::from(mode);
        if payload["tun"].is_null() {
            payload["tun"] = yaml_serde::Value::Mapping(Default::default());
        }
        ensure!(payload["tun"].is_mapping(), "运行配置 TUN 格式无效");
        payload["tun"]["enable"] = yaml_serde::Value::from(tun);
        if let Some(groups) = payload["proxy-groups"].as_sequence_mut() {
            for group in groups {
                if group["type"].as_str() == Some("select")
                    && let Some(selected) =
                        group["name"].as_str().and_then(|name| selectors.get(name))
                {
                    group["default-selected"] = yaml_serde::Value::from(selected.to_string());
                }
            }
        }
        self.reload_config(&yaml_serde::to_string(&payload)?, false)
            .await?;
        for (group, node) in selectors {
            self.select(&group, &node).await?;
        }
        Self::checked(
            self.request(Method::POST, self.url(&["cache", "dns", "flush"])?)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }
    /// Query addresses through the controller with the core's DNS policy.
    pub async fn resolve_domain(&self, host: &str) -> Result<Vec<std::net::IpAddr>> {
        let query = |kind: &'static str| async move {
            let mut url = self.url(&["dns", "query"])?;
            url.query_pairs_mut()
                .append_pair("name", host)
                .append_pair("type", kind);
            let response = Self::checked(self.read_response(url).await?).await?;
            let answer: crate::dns::Answer = decode_json(response).await?;
            answer.addresses()
        };
        let (v4, v6) = tokio::join!(query("A"), query("AAAA"));
        crate::dns::combine(v4, v6)
    }

    /// A newly authorized TUN may still be warming its node and encrypted DNS.
    /// Retry this same controller path within one deadline; never use system DNS.
    pub async fn wait_for_dns(
        &self,
        host: &str,
        budget: Duration,
    ) -> Result<Vec<std::net::IpAddr>> {
        let deadline = tokio::time::Instant::now() + budget;
        let mut last_error = None;
        loop {
            match tokio::time::timeout_at(deadline, self.resolve_domain(host)).await {
                Ok(Ok(addresses)) => return Ok(addresses),
                Ok(Err(error)) => last_error = Some(error),
                Err(_) => break,
            }
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep_until(
                (tokio::time::Instant::now() + Duration::from_millis(500)).min(deadline),
            )
            .await;
        }
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("保护 DNS 查询超时")))
            .context("保护节点与加密 DNS 在等待期限内未就绪")
    }

    /// Finish a protection transition before reporting it as enabled.
    pub async fn finish_protection_enable(&self) -> Result<()> {
        self.close_connections()
            .await
            .context("无法关闭原有内核连接")?;
        self.wait_for_dns("www.cloudflare.com", Duration::from_secs(30))
            .await
            .map(|_| ())
            .context("保护节点或加密 DNS 无法连通，请检查节点和节点 DNS 配置")
    }

    pub async fn select(&self, group: &str, name: &str) -> Result<()> {
        Self::checked(
            self.request(Method::PUT, self.url(&["proxies", group])?)
                .json(&json!({"name": name}))
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }
    pub async fn delay(&self, name: &str) -> Result<u32> {
        let mut measurement = Measurement::new("node");
        measurement.phase("measure");
        let key = self.probe_key(name, DEFAULT_PROBE_URL, "", None);
        let result = self.probe_single(key, &mut measurement).await;
        self.finish_measurement(measurement, &result);
        result
    }
    /// Measures one standalone probe: retries a single kernel node timeout
    /// (HTTP 504) once, and checks controller liveness if the client timeout
    /// fires instead.
    async fn probe_single(&self, key: ProbeKey, measurement: &mut Measurement) -> Result<u32> {
        let first = self.probe(key.clone()).await;
        let timed_out = first
            .as_ref()
            .err()
            .and_then(|error| error.downcast_ref::<MeasurementFailure>())
            .is_some_and(|failure| failure.code == MeasurementCode::NodeTimeout);
        let result = if timed_out {
            measurement.observe(first, &key.url).ok();
            self.probe(key.clone()).await
        } else {
            first
        };
        let settled = self.settle_single_probe(result).await;
        measurement.observe(settled, &key.url)
    }
    /// A lone probe that outlives the kernel's own timeout is that node timing
    /// out when the controller still answers; otherwise it stays a controller
    /// failure.
    async fn settle_single_probe(&self, result: Result<u32>) -> Result<u32> {
        let timed_out = result
            .as_ref()
            .err()
            .and_then(|error| error.downcast_ref::<MeasurementFailure>())
            .is_some_and(|failure| failure.code == MeasurementCode::ControllerTimeout);
        if timed_out && self.controller_answers().await {
            return Err(MeasurementFailure::new(MeasurementCode::NodeTimeout, None).into());
        }
        result
    }
    async fn controller_answers(&self) -> bool {
        let Ok(url) = self.url(&["version"]) else {
            return false;
        };
        self.request(Method::GET, url)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .is_ok_and(|response| response.status().is_success())
    }
    fn probe_key(
        &self,
        name: &str,
        url: &str,
        expected: &str,
        provider: Option<&Text>,
    ) -> ProbeKey {
        ProbeKey {
            name: name.to_owned(),
            url: url.to_owned(),
            expected: expected.to_owned(),
            provider: provider.map(ToString::to_string),
        }
    }
    /// One bounded, de-duplicated controller probe; see [`probe`].
    fn probe(&self, key: ProbeKey) -> impl std::future::Future<Output = Result<u32>> + use<> {
        use futures_util::FutureExt;
        let api = self.clone();
        let request = key.clone();
        let shared = self.probes.join(key, move || {
            async move {
                match &request.provider {
                    Some(provider) => {
                        api.provider_delay(&request.name, &request.url, &request.expected, provider)
                            .await
                    }
                    None => {
                        api.delay_at(&request.name, &request.url, &request.expected)
                            .await
                    }
                }
            }
            .boxed()
        });
        async move { shared.await.map_err(anyhow::Error::from) }
    }
    async fn delay_at(&self, name: &str, test_url: &str, expected: &str) -> Result<u32> {
        let mut url = self.url(&["proxies", name, "delay"])?;
        url.query_pairs_mut()
            .append_pair("url", test_url)
            .append_pair("timeout", "5000")
            .append_pair("expected", expected);
        let response = self
            .request(Method::GET, url)
            .timeout(PROBE_REQUEST_TIMEOUT)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            let (provider, _) = self
                .provider_leaf(name)
                .await?
                .ok_or_else(|| MeasurementFailure::new(MeasurementCode::MissingNode, Some(404)))?;
            return self
                .provider_delay(name, test_url, expected, &provider)
                .await;
        }
        Self::measurement_response(response).await
    }

    async fn provider_delay(
        &self,
        name: &str,
        test_url: &str,
        expected: &str,
        provider: &str,
    ) -> Result<u32> {
        let mut url = self.url(&["providers", "proxies", provider, name, "healthcheck"])?;
        url.query_pairs_mut()
            .append_pair("url", test_url)
            .append_pair("timeout", "5000")
            .append_pair("expected", expected);
        Self::measurement_response(
            self.request(Method::GET, url)
                .timeout(PROBE_REQUEST_TIMEOUT)
                .send()
                .await?,
        )
        .await
    }

    async fn provider_routes(
        &self,
        wanted: &std::collections::BTreeSet<Text>,
    ) -> Result<BTreeMap<Text, Text>> {
        #[derive(Deserialize)]
        struct Node {
            name: Text,
        }
        #[derive(Deserialize)]
        struct Source {
            #[serde(default)]
            proxies: Vec<Node>,
        }
        #[derive(Deserialize)]
        struct Sources {
            providers: BTreeMap<Text, Source>,
        }
        let response = self
            .read_response(self.url(&["providers", "proxies"])?)
            .await?;
        let sources: Sources = decode_json(Self::checked(response).await?).await?;
        let mut routes = BTreeMap::new();
        for (provider, source) in sources.providers {
            for node in source.proxies {
                if wanted.contains(&node.name) {
                    ensure!(
                        routes.insert(node.name, provider.clone()).is_none(),
                        "代理集合包含同名节点，无法确定测速目标"
                    );
                }
            }
        }
        Ok(routes)
    }

    pub async fn delay_group(&self, group: &str) -> Result<BTreeMap<String, u32>> {
        self.delay_group_with(group, |_, _| {}).await
    }

    pub async fn delay_group_with(
        &self,
        group: &str,
        mut on_result: impl FnMut(&str, u32),
    ) -> Result<BTreeMap<String, u32>> {
        let mut measurement = Measurement::new("group");
        let result = self
            .delay_group_measured(group, &mut measurement, &mut on_result)
            .await;
        self.finish_measurement(measurement, &result);
        result
    }

    async fn delay_group_measured(
        &self,
        group: &str,
        measurement: &mut Measurement,
        on_result: &mut impl FnMut(&str, u32),
    ) -> Result<BTreeMap<String, u32>> {
        let proxies: Proxies = self.get("proxies").await?;
        let roots = delay_group_roots(&proxies, group)
            .ok_or_else(|| anyhow::anyhow!("策略组不存在或没有节点"))?;
        self.delay_batch(proxies, roots, true, measurement, on_result)
            .await
    }

    pub async fn delay_all_nodes(&self) -> Result<BTreeMap<String, u32>> {
        self.delay_all_nodes_with(|_, _| {}).await
    }

    pub async fn delay_all_nodes_with(
        &self,
        mut on_result: impl FnMut(&str, u32),
    ) -> Result<BTreeMap<String, u32>> {
        let mut measurement = Measurement::new("all");
        let result = self
            .delay_all_measured(&mut measurement, &mut on_result)
            .await;
        self.finish_measurement(measurement, &result);
        result
    }

    async fn delay_all_measured(
        &self,
        measurement: &mut Measurement,
        on_result: &mut impl FnMut(&str, u32),
    ) -> Result<BTreeMap<String, u32>> {
        let proxies: Proxies = self.get("proxies").await?;
        let roots = delay_all_roots(&proxies);
        self.delay_batch(proxies, roots, false, measurement, on_result)
            .await
    }

    pub async fn confirm_all_nodes_unreachable(&self) -> Result<bool> {
        let mut measurement = Measurement::new("confirmation");
        let result = self.confirm_unreachable_measured(&mut measurement).await;
        self.finish_measurement(measurement, &result);
        result
    }

    async fn confirm_unreachable_measured(&self, measurement: &mut Measurement) -> Result<bool> {
        let proxies: Proxies = self.get("proxies").await?;
        let targets = recovery_targets(&proxies);
        if targets.is_empty() {
            return Ok(false);
        }
        let missing = targets
            .iter()
            .filter(|name| !proxies.proxies.contains_key(name.as_str()))
            .cloned()
            .collect();
        measurement.phase("query_providers");
        let providers = self.provider_routes(&missing).await?;
        let mut noop = |_: &str, _: u32| {};
        let measured = self
            .measure_delays(
                targets.iter().cloned().collect(),
                "https://www.gstatic.com/generate_204",
                "204",
                &providers,
                measurement,
                &mut noop,
            )
            .await?;
        if measured.values().any(|delay| *delay > 0) {
            return Ok(false);
        }
        let confirmed = self
            .measure_delays(
                targets.iter().cloned().collect(),
                "https://www.cloudflare.com/cdn-cgi/trace",
                "200",
                &providers,
                measurement,
                &mut noop,
            )
            .await?;
        measurement.phase("verify_controller");
        let current: Proxies = self.get("proxies").await?;
        let _: ConfigStatus = self.get("configs").await?;
        Ok(recovery_targets(&current) == targets
            && confirmed.len() == targets.len()
            && confirmed.values().all(|delay| *delay == 0))
    }

    pub async fn delay_node(&self, name: &str) -> Result<BTreeMap<String, u32>> {
        self.delay_node_with(name, |_, _| {}).await
    }

    pub async fn delay_node_with(
        &self,
        name: &str,
        mut on_result: impl FnMut(&str, u32),
    ) -> Result<BTreeMap<String, u32>> {
        let mut measurement = Measurement::new("node");
        let result = async {
            let proxy = self.proxy_selection(name).await?;
            if proxy.is_some_and(|p| matches!(p.kind.as_str(), "URLTest" | "Fallback")) {
                self.delay_group_measured(name, &mut measurement, &mut on_result)
                    .await
            } else {
                measurement.phase("measure");
                let key = self.probe_key(name, DEFAULT_PROBE_URL, "", None);
                let delay = self.probe_single(key, &mut measurement).await?;
                on_result(name, delay);
                Ok(BTreeMap::from([(name.to_owned(), delay)]))
            }
        }
        .await;
        self.finish_measurement(measurement, &result);
        result
    }

    pub async fn restore_automatic_groups(
        &self,
        locked: &BTreeMap<String, String>,
        fixed: &BTreeMap<String, String>,
    ) -> Result<()> {
        if locked.is_empty() {
            return Ok(());
        }
        let proxies: Proxies = self.get("proxies").await?;
        for group in locked.keys() {
            let Some(proxy) = proxies.proxies.get(group.as_str()).filter(|p| automatic(p)) else {
                continue;
            };
            if let Some(node) = fixed.get(group).filter(|node| {
                proxy
                    .all
                    .iter()
                    .any(|candidate| candidate.as_str() == node.as_str())
            }) {
                self.select(group, node).await?;
            } else {
                self.unfix(group).await?;
            }
        }
        Ok(())
    }
    async fn unfix(&self, group: &str) -> Result<()> {
        Self::checked(
            self.request(Method::DELETE, self.url(&["proxies", group])?)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    async fn measure_delays(
        &self,
        names: Vec<Text>,
        url: &str,
        expected: &str,
        providers: &BTreeMap<Text, Text>,
        measurement: &mut Measurement,
        on_result: &mut impl FnMut(&str, u32),
    ) -> Result<BTreeMap<String, u32>> {
        // Recovery confirmation already requires two distinct targets to fail,
        // so keep one attempt per target without retrying node timeouts.
        let keys = names
            .iter()
            .map(|name| self.probe_key(name, url, expected, providers.get(name.as_str())))
            .collect();
        let mut outcome = ProbeOutcome::default();
        self.run_probes(keys, false, measurement, on_result, &mut outcome)
            .await;
        let delays = std::mem::take(&mut outcome.values)
            .into_iter()
            .map(|(key, delay)| (key.name, delay))
            .collect();
        outcome.into_result(measurement, delays)
    }

    /// Measures every probe even when some fail. Transient controller errors
    /// and (when `retry_timeouts` is set) kernel node timeouts (HTTP 504) are
    /// deferred to one trailing pass so they never hold up the primary queue.
    /// A request that outlives the kernel's own probe timeout counts as that
    /// node timing out once the controller has answered another probe of this
    /// check; it is only a controller failure when the controller answered
    /// nothing, so one stuck node cannot fail the batch.
    async fn run_probes(
        &self,
        mut keys: Vec<ProbeKey>,
        retry_timeouts: bool,
        measurement: &mut Measurement,
        on_result: &mut impl FnMut(&str, u32),
        outcome: &mut ProbeOutcome,
    ) {
        use futures_util::{StreamExt, stream};
        measurement.phase("measure");
        // Keep configuration order so results appear in the order shown.
        let mut seen = std::collections::BTreeSet::new();
        keys.retain(|key| !outcome.values.contains_key(key) && seen.insert(key.clone()));
        let failure_of =
            |error: &anyhow::Error| error.downcast_ref::<MeasurementFailure>().copied();
        let mut answered = !outcome.values.is_empty();
        let mut stalled = Vec::new();
        for attempt in 0..2 {
            let mut retry = Vec::new();
            let mut transient_retry = false;
            let mut pending = stream::iter(keys.into_iter().map(|key| {
                let probe = self.probe(key.clone());
                async move { (key, probe.await) }
            }))
            .buffer_unordered(PROBE_CONCURRENCY);
            while let Some((key, result)) = pending.next().await {
                let failure = result.as_ref().err().and_then(failure_of);
                let result = match failure {
                    Some(failure) if failure.code == MeasurementCode::ControllerTimeout => {
                        if !answered {
                            stalled.push((key, result));
                            continue;
                        }
                        Err(MeasurementFailure::new(MeasurementCode::NodeTimeout, None).into())
                    }
                    Some(failure)
                        if attempt == 0
                            && retry_timeouts
                            && failure.code == MeasurementCode::NodeTimeout =>
                    {
                        answered |= failure.http_status.is_some();
                        measurement.observe(result, &key.url).ok();
                        retry.push(key);
                        continue;
                    }
                    Some(failure) if attempt == 0 && failure.code.transient() => {
                        answered |= failure.http_status.is_some();
                        measurement.observe(result, &key.url).ok();
                        transient_retry = true;
                        retry.push(key);
                        continue;
                    }
                    _ => result,
                };
                answered |= result.is_ok() || failure.is_some_and(|f| f.http_status.is_some());
                match measurement.observe(result, &key.url) {
                    Ok(delay) => {
                        on_result(&key.name, delay);
                        outcome.values.insert(key, delay);
                    }
                    Err(error) => outcome.fail(measurement.current_phase(), error),
                }
            }
            if retry.is_empty() {
                break;
            }
            if transient_retry {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            keys = retry;
        }
        if !answered && !stalled.is_empty() {
            answered = self.controller_answers().await;
        }
        for (key, result) in stalled {
            let result = if answered {
                Err(MeasurementFailure::new(MeasurementCode::NodeTimeout, None).into())
            } else {
                result
            };
            match measurement.observe(result, &key.url) {
                Ok(delay) => {
                    on_result(&key.name, delay);
                    outcome.values.insert(key, delay);
                }
                Err(error) => outcome.fail(measurement.current_phase(), error),
            }
        }
    }

    async fn delay_batch(
        &self,
        proxies: Proxies,
        roots: Vec<Text>,
        direct: bool,
        measurement: &mut Measurement,
        on_result: &mut impl FnMut(&str, u32),
    ) -> Result<BTreeMap<String, u32>> {
        let plan = DelayPlan::build(&proxies, roots, direct);
        let providers = if plan.missing.is_empty() {
            BTreeMap::new()
        } else {
            measurement.phase("query_providers");
            self.provider_routes(&plan.missing).await?
        };
        let key = |name: &Text, url: &str, expected: &str| {
            self.probe_key(name, url, expected, providers.get(name.as_str()))
        };
        let groups: Vec<(Text, Vec<ProbeKey>)> = plan
            .automatic_groups
            .iter()
            .map(|(name, members)| {
                let group = &proxies.proxies[name.as_str()];
                let url = if group.test_url.is_empty() {
                    DEFAULT_PROBE_URL
                } else {
                    group.test_url.as_str()
                };
                let keys = members
                    .iter()
                    .map(|member| key(member, url, &group.expected_status))
                    .collect();
                (name.clone(), keys)
            })
            .collect();
        let automatic_set = groups.iter().map(|(name, _)| name.as_str()).collect();
        // Only target groups with an automatic dependency wait for a fresh
        // winner. Ordinary siblings and the automatic groups advance separately.
        let (independent, dependent): (Vec<_>, Vec<_>) = plan.targets.iter().partition(|name| {
            proxies.proxies.get(name.as_str()).is_none_or(|proxy| {
                !group_depends_on_pending(
                    name.as_str(),
                    proxy.all.iter().map(Text::as_str),
                    &automatic_set,
                    &proxies,
                )
            })
        });
        let independent = independent
            .into_iter()
            .map(|name| key(name, DEFAULT_PROBE_URL, ""))
            .collect();
        let dependent = dependent
            .into_iter()
            .map(|name| key(name, DEFAULT_PROBE_URL, ""))
            .collect();
        let on_result = std::sync::Mutex::new(on_result);
        let emit = |name: &str, delay| {
            on_result.lock().unwrap_or_else(|error| error.into_inner())(name, delay);
        };
        let mut emit_direct = &emit;
        let mut emit_group = &emit;
        let mut direct_measurement = Measurement::new("batch_targets");
        let mut direct_outcome = ProbeOutcome::default();
        let ((mut outcome, mut delays), ()) = tokio::join!(
            self.refresh_automatic_groups(
                &proxies,
                groups,
                dependent,
                measurement,
                &mut emit_group,
            ),
            self.run_probes(
                independent,
                true,
                &mut direct_measurement,
                &mut emit_direct,
                &mut direct_outcome,
            ),
        );
        measurement.merge_probes(direct_measurement);
        outcome.failures += direct_outcome.failures;
        outcome.failure = outcome.failure.or(direct_outcome.failure);
        delays.extend(
            direct_outcome
                .values
                .into_iter()
                .map(|(key, delay)| (key.name, delay)),
        );
        outcome.into_result(measurement, delays)
    }

    async fn refresh_automatic_groups(
        &self,
        proxies: &Proxies,
        groups: Vec<(Text, Vec<ProbeKey>)>,
        selectors: Vec<ProbeKey>,
        measurement: &mut Measurement,
        on_result: &mut impl FnMut(&str, u32),
    ) -> (ProbeOutcome, BTreeMap<String, u32>) {
        let mut outcome = ProbeOutcome::default();
        let automatic_set: std::collections::BTreeSet<&str> =
            groups.iter().map(|(name, _)| name.as_str()).collect();
        let mut remaining: Vec<usize> = (0..groups.len()).collect();
        let mut delays = BTreeMap::new();
        while !remaining.is_empty() {
            let pending: std::collections::BTreeSet<&str> = remaining
                .iter()
                .map(|&index| groups[index].0.as_str())
                .collect();
            let mut ready = Vec::new();
            let mut deferred = Vec::new();
            for index in remaining {
                let (name, members) = &groups[index];
                if group_depends_on_pending(
                    name.as_str(),
                    members.iter().map(|key| key.name.as_str()),
                    &pending,
                    proxies,
                ) {
                    deferred.push(index);
                } else {
                    ready.push(index);
                }
            }
            if ready.is_empty() && !deferred.is_empty() {
                ready.push(deferred.remove(0));
            }
            let wave_keys: Vec<ProbeKey> = ready
                .iter()
                .flat_map(|&index| groups[index].1.iter().cloned())
                .collect();
            // Re-measure members whose child automatic groups just switched winners.
            for key in &wave_keys {
                if proxies
                    .proxies
                    .get(key.name.as_str())
                    .is_some_and(|proxy| !proxy.all.is_empty())
                {
                    outcome.values.remove(key);
                }
            }
            if !wave_keys.is_empty() {
                self.run_probes(wave_keys, true, measurement, on_result, &mut outcome)
                    .await;
            }
            for index in ready {
                let (name, members) = &groups[index];
                for member in members {
                    if !automatic_set.contains(member.name.as_str())
                        && let Some(delay) = outcome.values.get(member)
                    {
                        delays.insert(member.name.clone(), *delay);
                    }
                }
                // Clears both a previous manual override and URLTest's cached winner
                // AFTER its own URL has fresh measurements. Selector groups created
                // by Claude protection never enter this branch.
                measurement.phase("reset_automatic_group");
                if let Err(error) = self.unfix(name).await {
                    outcome.fail(measurement.current_phase(), error);
                    continue;
                }
                measurement.phase("read_automatic_selection");
                let current = match self.proxy_nodes(name).await {
                    Ok(current) => current,
                    Err(error) => {
                        outcome.fail(measurement.current_phase(), error);
                        continue;
                    }
                };
                let winner = members
                    .iter()
                    .find(|member| member.name == current.now.as_str());
                // A winner whose own request failed has no fresh value; do not
                // present that controller failure as the group timing out.
                let delay = match winner {
                    Some(member) => match outcome.values.get(member) {
                        Some(delay) => *delay,
                        None => continue,
                    },
                    None => 0,
                };
                on_result(name.as_str(), delay);
                delays.insert(name.to_string(), delay);
            }
            remaining = deferred;
        }
        if !selectors.is_empty() {
            self.run_probes(
                selectors.clone(),
                true,
                measurement,
                on_result,
                &mut outcome,
            )
            .await;
        }
        for target in &selectors {
            if let Some(delay) = outcome.values.get(target) {
                delays.insert(target.name.clone(), *delay);
            }
        }
        (outcome, delays)
    }
    pub async fn close_connections(&self) -> Result<()> {
        Self::checked(
            self.request(Method::DELETE, self.url(&["connections"])?)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }
    /// Close the connections that leave through a proxy node; direct and
    /// rejected ones are unaffected by turning the proxy off.
    pub async fn close_proxied_connections(&self) -> Result<()> {
        let open: ProxiedConnections = self.get("connections").await?;
        for connection in open.connections.iter().filter(|c| c.proxied()) {
            self.close_connection(&connection.id).await?;
        }
        Ok(())
    }
    /// Close the connections that went through `group` before it switched to
    /// `node`; everything else keeps its route and stays open.
    pub async fn close_replaced_connections(&self, group: &str, node: &str) -> Result<()> {
        let open: ProxiedConnections = self.get("connections").await?;
        for connection in &open.connections {
            if connection.left_behind(group, node) {
                self.close_connection(&connection.id).await?;
            }
        }
        Ok(())
    }
    pub async fn close_connection(&self, id: &str) -> Result<()> {
        Self::checked(
            self.request(Method::DELETE, self.url(&["connections", id])?)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }
    pub async fn logs(&self) -> Result<reqwest::Response> {
        let mut url = self.url(&["logs"])?;
        url.query_pairs_mut().append_pair("level", "info");
        let client = Self::fresh_client()?;
        Self::checked(
            self.read_request(client.get(url).bearer_auth(&self.secret))
                .await?,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_conflicts_skip_immediate_reconnect_even_when_wrapped() {
        use std::io::{Error, ErrorKind};
        #[cfg(windows)]
        let in_use = Error::from_raw_os_error(10048);
        #[cfg(not(windows))]
        let in_use = Error::from(ErrorKind::AddrInUse);
        assert!(local_address_in_use(
            &anyhow::Error::new(in_use).context("connect")
        ));
        assert!(!local_address_in_use(
            &Error::from(ErrorKind::ConnectionReset).into()
        ));
        assert!(!local_address_in_use(&anyhow::anyhow!("os error 10048")));
    }

    #[tokio::test]
    async fn controller_reuses_one_socket_for_successive_dashboard_polls_and_recovers_after_drop() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api::new(&Settings {
            controller_port: listener.local_addr().unwrap().port(),
            secret: "dashboard-test".into(),
            ..Default::default()
        })
        .unwrap();
        let server = tokio::spawn(async move {
            // One persistent connection for a sequence of polls, then drop it
            // after receiving the next GET. Only its retry may open another.
            for count in [41, 1] {
                let (socket, _) = listener.accept().await.unwrap();
                let mut socket = BufReader::new(socket);
                for i in 0..count {
                    let mut line = String::new();
                    assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
                    assert!(line.starts_with("GET "));
                    let mut auth = false;
                    loop {
                        line.clear();
                        assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
                        if line == "\r\n" {
                            break;
                        }
                        auth |=
                            line.eq_ignore_ascii_case("authorization: Bearer dashboard-test\r\n");
                    }
                    assert!(auth);
                    if i == 40 {
                        break;
                    }
                    socket
                        .get_mut()
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                        .await
                        .unwrap();
                }
            }
        });
        tokio::time::timeout(Duration::from_secs(5), async {
            for _ in 0..10 {
                api.get::<Value>("configs").await.unwrap();
                api.get::<Value>("connections").await.unwrap();
                api.proxy_selection("group").await.unwrap();
                api.proxy_selection("node").await.unwrap();
            }
            api.get::<Value>("configs").await.unwrap();
            server.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn controller_reads_retry_a_closed_connection_without_replaying_writes() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api::new(&Settings {
            controller_port: listener.local_addr().unwrap().port(),
            secret: "fresh-control-test".into(),
            ..Default::default()
        })
        .unwrap();
        let server = tokio::spawn(async move {
            let mut methods = Vec::new();
            for attempt in 0..3 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    let mut buffer = [0; 4096];
                    let count = socket.read(&mut buffer).await.unwrap();
                    assert_ne!(count, 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                methods.push(
                    String::from_utf8_lossy(&request)
                        .split_whitespace()
                        .next()
                        .unwrap()
                        .to_owned(),
                );
                if attempt == 1 {
                    let body = r#"{"version":"test"}"#;
                    socket.write_all(format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()
                    ).as_bytes()).await.unwrap();
                }
            }
            assert!(
                tokio::time::timeout(Duration::from_millis(150), listener.accept())
                    .await
                    .is_err()
            );
            methods
        });
        let version: Value = tokio::time::timeout(Duration::from_secs(5), api.get("version"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(version["version"], "test");
        assert!(api.patch(json!({"tun":{"enable":false}})).await.is_err());
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), server)
                .await
                .unwrap()
                .unwrap(),
            ["GET", "GET", "PATCH"]
        );
    }

    #[tokio::test]
    async fn controller_http_rejections_are_not_transport_retried() {
        let (api, server) = recovery_controller(vec![("401 Unauthorized", "{}")]).await;
        assert!(
            api.get::<Value>("configs")
                .await
                .unwrap_err()
                .to_string()
                .contains("401")
        );
        assert_eq!(server.await.unwrap().len(), 1);
    }

    async fn recovery_controller(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (Api, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api::new(&Settings {
            controller_port: listener.local_addr().unwrap().port(),
            secret: "recovery-test-secret".into(),
            ..Default::default()
        })
        .unwrap();
        let server = tokio::spawn(async move {
            let mut requests = Vec::new();
            for (status, body) in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                loop {
                    let mut buffer = [0; 4096];
                    let count = socket.read(&mut buffer).await.unwrap();
                    assert_ne!(count, 0);
                    bytes.extend_from_slice(&buffer[..count]);
                    if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&bytes[..end]);
                        let size = header
                            .lines()
                            .filter_map(|line| line.split_once(':'))
                            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                            .map_or(0, |(_, size)| size.trim().parse::<usize>().unwrap());
                        if bytes.len() >= end + 4 + size {
                            break;
                        }
                    }
                }
                let request = String::from_utf8(bytes).unwrap();
                assert!(
                    request
                        .to_ascii_lowercase()
                        .contains("authorization: bearer recovery-test-secret")
                );
                requests.push(request);
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
            requests
        });
        (api, server)
    }

    #[tokio::test]
    async fn network_refresh_preserves_live_choices_tun_dns_and_inbound_listeners() {
        let (api, server) = recovery_controller(vec![
            ("200 OK", r#"{"mode":"global","tun":{"enable":true}}"#),
            (
                "200 OK",
                r#"{"proxies":{"group":{"type":"Selector","now":"node-b"},"auto":{"type":"URLTest","now":"node-a"}}}"#,
            ),
            ("204 No Content", ""),
            ("204 No Content", ""),
            ("204 No Content", ""),
            ("204 No Content", ""),
        ])
        .await;
        let raw = "mode: rule\ntun: {enable: false, auto-route: true}\n\
dns: {enable: true, nameserver: ['https://example.test/dns-query#group']}\n\
proxy-groups:\n  - {name: group, type: select, proxies: [node-a, node-b]}\n\
rules: ['MATCH,group']\n";
        tokio::time::timeout(Duration::from_secs(5), api.refresh_network(raw))
            .await
            .unwrap()
            .unwrap();
        let requests = server.await.unwrap();
        assert!(requests[0].starts_with("GET /configs "));
        assert!(requests[1].starts_with("GET /proxies "));
        assert!(requests[2].starts_with("PUT /configs?force=false "));
        let (_, body) = requests[2].split_once("\r\n\r\n").unwrap();
        let body: Value = serde_json::from_str(body).unwrap();
        let next: yaml_serde::Value =
            yaml_serde::from_str(body["payload"].as_str().unwrap()).unwrap();
        let original: yaml_serde::Value = yaml_serde::from_str(raw).unwrap();
        assert_eq!(next["mode"].as_str(), Some("global"));
        assert_eq!(next["tun"]["enable"].as_bool(), Some(true));
        assert_eq!(next["tun"]["auto-route"], original["tun"]["auto-route"]);
        assert_eq!(next["dns"], original["dns"]);
        assert_eq!(next["rules"], original["rules"]);
        assert_eq!(
            next["proxy-groups"][0]["default-selected"].as_str(),
            Some("node-b")
        );
        assert!(requests[3].starts_with("PUT /proxies/group "));
        assert!(requests[3].ends_with(r#"{"name":"node-b"}"#));
        assert!(requests[4].starts_with("POST /cache/dns/flush "));
        assert!(requests[5].starts_with("DELETE /connections "));
        assert!(!requests.iter().any(|request| request.contains("fakeip")));
    }

    #[tokio::test]
    async fn switching_a_node_closes_only_the_connections_it_replaces() {
        let (api, server) = recovery_controller(vec![
            (
                "200 OK",
                r#"{"connections":[
                    {"id":"old","chains":["Old","Auto","Proxy"]},
                    {"id":"kept","chains":["New","Proxy"]},
                    {"id":"other-group","chains":["Old","Streaming"]},
                    {"id":"direct","chains":["DIRECT"]},
                    {"id":"nested","chains":["Old","Proxy","Final"]},
                    {"id":"unknown"}
                ]}"#,
            ),
            ("204 No Content", ""),
            ("204 No Content", ""),
        ])
        .await;
        api.close_replaced_connections("Proxy", "New")
            .await
            .unwrap();
        let requests = server.await.unwrap();
        assert!(requests[0].starts_with("GET /connections "));
        assert!(requests[1].starts_with("DELETE /connections/old "));
        assert!(requests[2].starts_with("DELETE /connections/nested "));
        assert_eq!(requests.len(), 3);
    }

    #[tokio::test]
    async fn failed_network_reload_stops_before_selection_and_connection_changes() {
        let (api, server) = recovery_controller(vec![
            ("200 OK", r#"{"mode":"rule","tun":{"enable":false}}"#),
            ("200 OK", r#"{"proxies":{}}"#),
            ("400 Bad Request", r#"{"message":"reload rejected"}"#),
        ])
        .await;
        assert!(
            tokio::time::timeout(Duration::from_secs(5), api.refresh_network("mode: rule"))
                .await
                .unwrap()
                .is_err()
        );
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 3);
        assert!(requests[2].starts_with("PUT /configs?force=false "));
    }

    #[tokio::test]
    async fn protection_enable_closes_connections_before_dns_verification() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for close_status in ["204 No Content", "503 Service Unavailable"] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let api = Api::new(&Settings {
                controller_port: listener.local_addr().unwrap().port(),
                ..Default::default()
            })
            .unwrap();
            let server = tokio::spawn(async move {
                let requests = if close_status.starts_with("204") {
                    3
                } else {
                    1
                };
                for index in 0..requests {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut request = [0; 8192];
                    let count = socket.read(&mut request).await.unwrap();
                    let text = String::from_utf8_lossy(&request[..count]);
                    let (status, body) = if index == 0 {
                        assert!(text.starts_with("DELETE /connections "));
                        (close_status, "")
                    } else {
                        assert!(text.starts_with("GET /dns/query?name=www.cloudflare.com&type="));
                        (
                            "200 OK",
                            r#"{"Status":0,"Answer":[{"type":1,"data":"203.0.113.2"}]}"#,
                        )
                    };
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    socket.write_all(reply.as_bytes()).await.unwrap();
                }
            });
            let result =
                tokio::time::timeout(Duration::from_secs(5), api.finish_protection_enable())
                    .await
                    .expect("protection verification should finish");
            assert_eq!(result.is_ok(), close_status.starts_with("204"));
            tokio::time::timeout(Duration::from_secs(5), server)
                .await
                .expect("mock controller should receive the expected requests")
                .unwrap();
        }
    }

    #[tokio::test]
    async fn protection_dns_waits_through_cold_start_without_changing_resolvers() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api::new(&Settings {
            controller_port: listener.local_addr().unwrap().port(),
            ..Default::default()
        })
        .unwrap();
        let server = tokio::spawn(async move {
            for index in 0..4 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 8192];
                let count = socket.read(&mut request).await.unwrap();
                let text = String::from_utf8_lossy(&request[..count]);
                assert!(text.starts_with("GET /dns/query?name=example.test&type="));
                let (status, body) = if index < 2 {
                    ("500 Internal Server Error", "not ready")
                } else {
                    (
                        "200 OK",
                        r#"{"Status":0,"Answer":[{"type":1,"data":"203.0.113.2"}]}"#,
                    )
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        assert_eq!(
            api.wait_for_dns("example.test", Duration::from_secs(5))
                .await
                .unwrap(),
            ["203.0.113.2".parse::<std::net::IpAddr>().unwrap()]
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn protection_dns_rejects_unavailable_upstreams_at_its_deadline() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api::new(&Settings {
            controller_port: listener.local_addr().unwrap().port(),
            ..Default::default()
        })
        .unwrap();
        // Keep TCP accepted but send no HTTP reply: the overall readiness
        // deadline must still bound the controller's normal eight-second timeout.
        let result = tokio::time::timeout(
            Duration::from_secs(3),
            api.wait_for_dns("example.test", Duration::from_millis(100)),
        )
        .await;
        assert!(result.unwrap().is_err());
    }
    #[tokio::test]
    async fn connection_dns_queries_both_families_and_keeps_a_working_family() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api::new(&Settings {
            controller_port: listener.local_addr().unwrap().port(),
            ..Default::default()
        })
        .unwrap();
        let server = tokio::spawn(async move {
            let mut types = Vec::new();
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 8192];
                let count = socket.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..count]);
                let target = request
                    .lines()
                    .next()
                    .unwrap()
                    .split_whitespace()
                    .nth(1)
                    .unwrap();
                let url = Url::parse(&format!("http://localhost{target}")).unwrap();
                assert_eq!(url.path(), "/dns/query");
                let query: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
                assert_eq!(query["name"], "example.test");
                types.push(query["type"].clone());
                let body = if query["type"] == "A" {
                    r#"{"Status":0,"Answer":[{"type":1,"data":"203.0.113.2"},{"type":5,"data":"alias.test."}]}"#
                } else {
                    r#"{"Status":2}"#
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
            types.sort();
            assert_eq!(types, ["A", "AAAA"]);
        });
        assert_eq!(
            api.resolve_domain("example.test").await.unwrap(),
            ["203.0.113.2".parse::<std::net::IpAddr>().unwrap()]
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn connection_dns_rejects_controller_redirects() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let controller = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let redirect = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = redirect.local_addr().unwrap();
        let api = Api::new(&Settings {
            controller_port: controller.local_addr().unwrap().port(),
            ..Default::default()
        })
        .unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut stream, _) = controller.accept().await.unwrap();
                let mut request = [0; 4096];
                let size = stream.read(&mut request).await.unwrap();
                assert!(request[..size].starts_with(b"GET /dns/query?name=fixture.test&type="));
                let response = format!(
                    "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{target}/?name=fixture.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let result = tokio::select! {
            result = tokio::time::timeout(Duration::from_secs(3), api.resolve_domain("fixture.test")) => result.unwrap(),
            _ = redirect.accept() => panic!("DNS lookup followed a controller redirect"),
        };
        assert!(result.is_err());
        server.await.unwrap();
    }

    #[test]
    fn snapshots_share_repeated_text_and_release_the_intern_pool() {
        let connections: Connections = serde_json::from_str(r#"{"connections":[{"id":"1","metadata":{"network":"tcp","process":"browser"},"chains":["Auto","node"],"rule":"Domain"},{"id":"2","metadata":{"network":"udp","process":"browser"},"chains":["Auto","node"],"rule":"Domain"}]}"#).unwrap();
        let [a, b] = connections.connections.as_slice() else {
            panic!("missing connections")
        };
        assert!(std::sync::Arc::ptr_eq(&a.chains[0].0, &b.chains[0].0));
        assert_eq!(a.metadata.network, Network::Tcp);
        assert_eq!(b.metadata.network, Network::Udp);
        assert_eq!(a.metadata.process.as_str(), "browser");
        assert!(std::sync::Arc::ptr_eq(
            &a.metadata.process.0,
            &b.metadata.process.0
        ));
        assert!(TEXT_POOL.with(|pool| pool.borrow().is_none()));
        assert!(serde_json::from_str::<Connections>(r#"{"connections":[{"id":123}]}"#).is_err());
        assert!(TEXT_POOL.with(|pool| pool.borrow().is_none()));
        let proxies: Proxies = serde_json::from_str(r#"{"proxies":{"node":{"name":"ignored","type":"HTTP","history":[{"delay":42},{"delay":0}]},"group":{"type":"Selector","now":"node","all":["node"]}}}"#).unwrap();
        let key = proxies.proxies.get_key_value("node").unwrap().0;
        let group = &proxies.proxies["group"];
        assert!(std::sync::Arc::ptr_eq(&key.0, &group.all[0].0));
        assert!(std::sync::Arc::ptr_eq(&key.0, &group.now.0));
        assert_eq!(proxies.proxies["node"].delay, Some(0));
    }

    pub(super) async fn mock_response(
        wire: Vec<u8>,
    ) -> (reqwest::Response, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            assert!(socket.read(&mut request).await.unwrap() > 0);
            // Deliberately split UTF-8 and JSON tokens across HTTP body chunks.
            for chunk in wire.chunks(113) {
                if socket.write_all(chunk).await.is_err() {
                    break;
                }
            }
        });
        let response = crate::network::client_builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{address}/"))
            .send()
            .await
            .unwrap();
        (response, server)
    }

    #[tokio::test]
    async fn streamed_json_accepts_large_payloads_and_rejects_truncation() {
        let json = format!(
            r#"{{"rules":[{}]}}"#,
            vec![r#"{"type":"域名","payload":"example.com","proxy":"DIRECT"}"#; 5000].join(",")
        );
        let wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
            json.len()
        )
        .into_bytes();
        let (response, server) = mock_response(wire).await;
        let rules: Rules = decode_json(response).await.unwrap();
        assert_eq!(rules.rules.len(), 5000);
        assert_eq!(rules.rules[4999].kind, "域名");
        server.await.unwrap();
        for body in [r#"{"rules":["#, r#"{"rules":[]} trailing"#] {
            let wire = format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{body}").into_bytes();
            let (response, server) = mock_response(wire).await;
            assert!(decode_json::<Rules>(response).await.is_err());
            server.await.unwrap();
        }
    }

    #[tokio::test]
    async fn streamed_json_enforces_limits_with_and_without_content_length() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            JSON_LIMIT + 1
        )
        .into_bytes();
        let (response, server) = mock_response(wire).await;
        assert!(
            decode_json::<Value>(response)
                .await
                .unwrap_err()
                .to_string()
                .contains("32 MiB")
        );
        server.await.unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(socket.read(&mut [0; 4096]).await.unwrap() > 0);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"ignored\":\"")
                .await
                .unwrap();
            for _ in 0..=JSON_LIMIT / 16384 {
                if socket.write_all(&[b'x'; 16384]).await.is_err() {
                    break;
                }
            }
        });
        let response = crate::network::client_builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{address}/"))
            .send()
            .await
            .unwrap();
        assert!(
            decode_json::<ConnectionStats>(response)
                .await
                .unwrap_err()
                .to_string()
                .contains("32 MiB")
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn closing_sender_wakes_a_waiting_json_reader() {
        let (sender, receiver) = tokio::sync::mpsc::channel(2);
        let parser = tokio::task::spawn_blocking(move || {
            let mut reader = JsonReader {
                receiver,
                chunk: std::io::Cursor::new(bytes::Bytes::new()),
            };
            reader.read(&mut [0; 1]).unwrap()
        });
        drop(sender);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), parser)
                .await
                .unwrap()
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn group_delay_tests_every_member_and_keeps_failures() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let mut tasks = Vec::new();
            // Eight healthy nodes take one request each; the timed-out node
            // (HTTP 504) gets one trailing retry.
            for _ in 0..(1 + 8 + 2) {
                let (mut socket, _) = listener.accept().await.unwrap();
                tasks.push(tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0; 4096];
                    while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                        let n = socket.read(&mut buffer).await.unwrap();
                        assert!(n > 0);
                        request.extend_from_slice(&buffer[..n]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    assert!(request.to_lowercase().contains("authorization: bearer group-secret"));
                    let (status, body) = if request.starts_with("GET /proxies HTTP") {
                        ("200 OK", r#"{"proxies":{"test":{"type":"Selector","now":"n0","all":["n0","n1","n2","n3","n4","n5","n6","n7","bad"]},"n0":{"type":"Socks5"},"n1":{"type":"Socks5"},"n2":{"type":"Socks5"},"n3":{"type":"Socks5"},"n4":{"type":"Socks5"},"n5":{"type":"Socks5"},"n6":{"type":"Socks5"},"n7":{"type":"Socks5"},"bad":{"type":"Socks5"}}}"#)
                    } else {
                        assert!(request.contains("/delay?url="));
                        assert!(request.contains("timeout=5000"));
                        if request.starts_with("GET /proxies/bad/") { ("504 Gateway Timeout", "{}") } else { ("200 OK", r#"{"delay":42}"#) }
                    };
                    socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
                }));
            }
            for task in tasks {
                task.await.unwrap();
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            secret: "group-secret".into(),
            ..Default::default()
        })
        .unwrap();
        let delays = api.delay_group("test").await.unwrap();
        assert_eq!(delays.len(), 9);
        assert_eq!(delays["bad"], 0);
        assert_eq!(delays.values().filter(|v| **v == 42).count(), 8);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn recovery_requires_all_nodes_to_fail_on_both_targets_and_a_live_controller() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for (primary, secondary, controller, empty, changed, expected) in [
            (42, 0, true, false, false, Some(false)),
            (0, 42, true, false, false, Some(false)),
            (0, 0, true, false, false, Some(true)),
            (0, 0, false, false, false, None),
            (0, 0, true, true, false, Some(false)),
            (0, 0, true, false, true, Some(false)),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = tokio::spawn(async move {
                let reads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let reads = reads.clone();
                    tokio::spawn(async move {
                        let mut request = Vec::new();
                        while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                            let mut buffer = [0; 2048];
                            let count = socket.read(&mut buffer).await.unwrap();
                            if count == 0 || request.len() > 8192 {
                                return;
                            }
                            request.extend_from_slice(&buffer[..count]);
                        }
                        let request = String::from_utf8(request).unwrap();
                        let (status, body) = if request.starts_with("GET /proxies HTTP") {
                            (
                                "200 OK",
                                if empty {
                                    r#"{"proxies":{"DIRECT":{"type":"Direct"}}}"#.into()
                                } else if changed
                                    && reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 0
                                {
                                    r#"{"proxies":{"replacement":{"type":"Socks5"}}}"#.into()
                                } else {
                                    r#"{"proxies":{"Proxy":{"type":"Selector","all":["node","DIRECT"]},"node":{"type":"Socks5"},"DIRECT":{"type":"Direct"}}}"#.into()
                                },
                            )
                        } else if request.starts_with("GET /providers/proxies HTTP") {
                            ("200 OK", r#"{"providers":{}}"#.into())
                        } else if request.starts_with("GET /configs HTTP") {
                            (
                                if controller {
                                    "200 OK"
                                } else {
                                    "503 Service Unavailable"
                                },
                                "{}".into(),
                            )
                        } else {
                            assert!(request.starts_with("GET /proxies/node/delay?"));
                            let delay = if request.contains("cloudflare.com") {
                                secondary
                            } else {
                                primary
                            };
                            ("200 OK", format!(r#"{{"delay":{delay}}}"#))
                        };
                        let _ = socket.write_all(format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()
                        ).as_bytes()).await;
                    });
                }
            });
            let api = Api::new(&Settings {
                controller_port: port,
                ..Default::default()
            })
            .unwrap();
            let result =
                tokio::time::timeout(Duration::from_secs(5), api.confirm_all_nodes_unreachable())
                    .await
                    .unwrap();
            match expected {
                Some(value) => assert_eq!(result.unwrap(), value),
                None => assert!(result.is_err()),
            }
            server.abort();
        }
    }
    #[test]
    fn accepts_go_nil_slices_in_idle_core() {
        let connections: Connections =
            serde_json::from_str(r#"{"uploadTotal":0,"downloadTotal":0,"connections":null}"#)
                .unwrap();
        assert!(connections.connections.is_empty());
        let proxy: Proxy =
            serde_json::from_str(r#"{"name":"DIRECT","type":"Direct","history":null,"all":null}"#)
                .unwrap();
        assert_eq!(proxy.delay, None);
        assert!(proxy.all.is_empty());
    }
    #[test]
    fn only_connections_through_a_node_are_closed_with_the_proxy() {
        let open: ProxiedConnections = serde_json::from_str(
            r#"{"connections":[{"id":"node","metadata":{},"chains":["hk","Auto"]},{"id":"direct","chains":["DIRECT","Auto"]},{"id":"rejected","chains":["REJECT"]},{"id":"unknown","chains":null}]}"#,
        )
        .unwrap();
        let closed: Vec<_> = open
            .connections
            .iter()
            .filter(|connection| connection.proxied())
            .map(|connection| connection.id.as_ref())
            .collect();
        assert_eq!(closed, ["node", "unknown"]);
        let idle: ProxiedConnections = serde_json::from_str(r#"{"connections":null}"#).unwrap();
        assert!(idle.connections.is_empty());
    }
    #[test]
    fn home_stats_count_connections_without_metadata() {
        let stats: ConnectionStats = serde_json::from_str(
            r#"{"uploadTotal":42,"downloadTotal":73,"connections":[{"metadata":{"host":"a.example"},"chains":["node"]},{"metadata":{"host":"b.example"}}]}"#,
        ).unwrap();
        assert_eq!(
            (stats.count, stats.upload_total, stats.download_total),
            (2, 42, 73)
        );
        for json in [r#"{"connections":null}"#, r#"{"connections":[]}"#, "{}"] {
            assert_eq!(
                serde_json::from_str::<ConnectionStats>(json).unwrap().count,
                0
            );
        }
    }

    #[tokio::test]
    async fn manual_delay_uses_auto_url_and_refreshes_its_winner() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let mut requests: Vec<String> = Vec::new();
            for _ in 0..6 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0; 4096];
                let length = socket.read(&mut buffer).await.unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]).to_string();
                let (status, body) = if request.starts_with("GET /proxies HTTP") {
                    (
                        "200 OK",
                        r#"{"proxies":{"Auto":{"type":"URLTest","testUrl":"https://health.example/check","expectedStatus":"204","now":"b","all":["a","b","DIRECT"]},"Manual":{"type":"Selector","all":["Auto","a","b"]},"GLOBAL":{"type":"Selector","all":["Manual","Auto"]},"a":{"type":"Shadowsocks","all":[]},"b":{"type":"Trojan","all":[]},"DIRECT":{"type":"Direct","all":[]}}}"#,
                    )
                } else if request.starts_with("GET /proxies/a/delay?") {
                    ("200 OK", r#"{"delay":99}"#)
                } else if request.starts_with("GET /proxies/b/delay?") {
                    ("504 Gateway Timeout", "{}")
                } else if request.starts_with("DELETE /proxies/Auto HTTP") {
                    assert_eq!(
                        requests.len(),
                        1 + 1 + 2,
                        "Refresh only after all measurements finish"
                    );
                    ("204 No Content", "")
                } else {
                    assert!(request.starts_with("GET /proxies/Auto HTTP"));
                    assert!(requests.last().unwrap().starts_with("DELETE "));
                    (
                        "200 OK",
                        r#"{"type":"URLTest","now":"a","all":["a","b","DIRECT"]}"#,
                    )
                };
                if request.contains("/delay?") {
                    let path = request.split_whitespace().nth(1).unwrap();
                    let url = Url::parse(&format!("http://localhost{path}")).unwrap();
                    assert!(url.query_pairs().any(
                        |(key, value)| key == "url" && value == "https://health.example/check"
                    ));
                    assert!(
                        url.query_pairs()
                            .any(|(key, value)| key == "expected" && value == "204")
                    );
                }
                socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
                requests.push(request);
            }
            assert_eq!(
                requests
                    .iter()
                    .filter(|request| request.starts_with("GET /proxies/a/"))
                    .count(),
                1
            );
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Settings::default()
        })
        .unwrap();
        let delays = api.delay_all_nodes().await.unwrap();
        assert_eq!(delays.len(), 3);
        assert_eq!(delays["Auto"], 99);
        assert_eq!(delays["a"], 99);
        assert_eq!(delays["b"], 0);
        server.await.unwrap();
    }
    #[test]
    fn names_are_single_encoded_path_segments() {
        let api = Api::new(&Settings::default()).unwrap();
        let url = api.url(&["proxies", "香港 / #1?", "delay"]).unwrap();
        assert!(url.as_str().contains("%2F"));
        assert!(url.query().is_none());
        assert!(url.fragment().is_none());
    }
    #[tokio::test]
    async fn automatic_group_probes_provider_members_without_loading_each_provider_again() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            for index in 0..5 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let (path, body) = match index {
                    0 => (
                        "GET /proxies HTTP",
                        r#"{"proxies":{"Auto":{"type":"URLTest","testUrl":"https://health.example/check","now":"provided /1","all":["provided /1"]}}}"#,
                    ),
                    1 => (
                        "GET /providers/proxies HTTP",
                        r#"{"providers":{"Feed":{"proxies":[{"name":"provided /1","type":"Socks5"}]}}}"#,
                    ),
                    2 => (
                        "GET /providers/proxies/Feed/provided%20%2F1/healthcheck?",
                        r#"{"delay":45}"#,
                    ),
                    3 => ("DELETE /proxies/Auto HTTP", ""),
                    _ => (
                        "GET /proxies/Auto HTTP",
                        r#"{"type":"URLTest","now":"provided /1","all":["provided /1"]}"#,
                    ),
                };
                assert!(req.starts_with(path), "{req}");
                let status = if index == 3 {
                    "204 No Content"
                } else {
                    "200 OK"
                };
                socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Default::default()
        })
        .unwrap();
        let delays = api.delay_all_nodes().await.unwrap();
        assert_eq!(
            delays,
            BTreeMap::from([("Auto".into(), 45), ("provided /1".into(), 45)])
        );
        server.await.unwrap();
    }
    #[tokio::test]
    async fn automatic_group_restore_releases_only_previously_automatic_choices() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            for index in 0..3 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = if index == 0 {
                    assert!(req.starts_with("GET /proxies HTTP"));
                    r#"{"proxies":{"Auto":{"type":"URLTest","all":["a","b"]},"Sticky":{"type":"Fallback","all":["a","b"]}}}"#
                } else {
                    if index == 1 {
                        assert!(req.starts_with("DELETE /proxies/Auto HTTP"));
                    } else {
                        assert!(req.starts_with("PUT /proxies/Sticky HTTP"));
                        assert!(req.contains(r#""name":"b""#));
                    }
                    ""
                };
                let status = if index == 0 {
                    "200 OK"
                } else {
                    "204 No Content"
                };
                socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Default::default()
        })
        .unwrap();
        api.restore_automatic_groups(
            &BTreeMap::from([("Auto".into(), "a".into()), ("Sticky".into(), "b".into())]),
            &BTreeMap::from([("Sticky".into(), "b".into())]),
        )
        .await
        .unwrap();
        server.await.unwrap();
    }
    #[tokio::test]
    async fn controller_auth_and_patch_contract() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                let n = stream.read(&mut buffer).await.unwrap();
                bytes.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&bytes);
                if let Some(end) = text.find("\r\n\r\n") {
                    let size = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|s| s.parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if bytes.len() >= end + 4 + size {
                        break;
                    }
                }
            }
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.starts_with("PATCH /configs HTTP/1.1"));
            assert!(
                text.to_lowercase()
                    .contains("authorization: bearer test-secret")
            );
            assert!(text.contains("\"mode\":\"global\""));
            stream
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
        });
        let settings = Settings {
            controller_port: port,
            secret: "test-secret".into(),
            ..Settings::default()
        };
        Api::new(&settings)
            .unwrap()
            .patch(json!({"mode":"global"}))
            .await
            .unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    async fn delay_group_streams_independent_subgroups_before_sibling_timeout() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (release_slow, released) = tokio::sync::watch::channel(false);
        let server = tokio::spawn(async move {
            let mut tasks = Vec::new();
            // Listing, four distinct probes, one timeout retry, and two Auto requests.
            for _ in 0..8 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut released = released.clone();
                tasks.push(tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0; 4096];
                    while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                        let n = socket.read(&mut buffer).await.unwrap();
                        assert!(n > 0);
                        request.extend_from_slice(&buffer[..n]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    let (status, body) = if request.starts_with("GET /proxies HTTP") {
                        (
                            "200 OK",
                            r#"{"proxies":{"Proxy":{"type":"Selector","now":"slow","all":["slow","fast","Auto","Sub"]},"slow":{"type":"Socks5"},"fast":{"type":"Socks5"},"Auto":{"type":"URLTest","now":"nested","all":["nested"]},"Sub":{"type":"Selector","now":"fast","all":["fast"]},"nested":{"type":"Socks5"}}}"#,
                        )
                    } else if request.starts_with("GET /proxies/slow/") {
                        released.wait_for(|open| *open).await.unwrap();
                        ("504 Gateway Timeout", "{}")
                    } else if request.starts_with("GET /proxies/fast/") {
                        ("200 OK", r#"{"delay":18}"#)
                    } else if request.starts_with("GET /proxies/Sub/delay?") {
                        ("200 OK", r#"{"delay":21}"#)
                    } else if request.starts_with("GET /proxies/nested/delay?") {
                        ("200 OK", r#"{"delay":33}"#)
                    } else if request.starts_with("DELETE /proxies/Auto HTTP") {
                        ("204 No Content", "")
                    } else {
                        assert!(request.starts_with("GET /proxies/Auto HTTP"));
                        ("200 OK", r#"{"type":"URLTest","now":"nested","all":["nested"]}"#)
                    };
                    socket
                        .write_all(
                            format!(
                                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await
                        .unwrap();
                }));
            }
            for task in tasks {
                task.await.unwrap();
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Default::default()
        })
        .unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = tokio::spawn(async move {
            api.delay_group_with("Proxy", |name, delay| {
                let _ = tx.send((name.to_owned(), delay));
            })
            .await
        });
        let mut early = BTreeMap::new();
        for _ in 0..4 {
            let (name, delay) = tokio::time::timeout(Duration::from_secs(5), rx.recv())
                .await
                .unwrap()
                .unwrap();
            assert!(early.insert(name, delay).is_none());
        }
        assert_eq!(
            early,
            BTreeMap::from([
                ("Auto".into(), 33),
                ("Sub".into(), 21),
                ("fast".into(), 18),
                ("nested".into(), 33),
            ])
        );
        release_slow.send(true).unwrap();
        let last = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(last, ("slow".to_owned(), 0));
        early.insert(last.0, last.1);
        let delays = handle.await.unwrap().unwrap();
        assert_eq!(delays, early);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn one_stuck_node_times_out_alone_and_transient_errors_are_retried() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let flaky_hits = Arc::new(AtomicUsize::new(0));
        let hits = flaky_hits.clone();
        let server = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let hits = hits.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0; 4096];
                    while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                        let Ok(n) = socket.read(&mut buffer).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        request.extend_from_slice(&buffer[..n]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    let (status, body) = if request.starts_with("GET /proxies HTTP") {
                        (
                            "200 OK",
                            r#"{"proxies":{"Proxy":{"type":"Selector","now":"fast","all":["fast","stuck","flaky"]},"fast":{"type":"Socks5"},"stuck":{"type":"Socks5"},"flaky":{"type":"Socks5"}}}"#,
                        )
                    } else if request.starts_with("GET /proxies/stuck/") {
                        // The kernel never answers this probe at all.
                        std::future::pending::<()>().await;
                        unreachable!()
                    } else if request.starts_with("GET /version ") {
                        ("200 OK", r#"{"version":"fixture"}"#)
                    } else if request.starts_with("GET /proxies/flaky/") {
                        if hits.fetch_add(1, Ordering::SeqCst) == 0 {
                            ("502 Bad Gateway", "{}")
                        } else {
                            ("200 OK", r#"{"delay":77}"#)
                        }
                    } else {
                        assert!(request.starts_with("GET /proxies/fast/"));
                        ("200 OK", r#"{"delay":18}"#)
                    };
                    let _ = socket
                        .write_all(
                            format!(
                                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                });
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Default::default()
        })
        .unwrap();
        let mut streamed = Vec::new();
        let delays = tokio::time::timeout(
            Duration::from_secs(8),
            api.delay_group_with("Proxy", |name, delay| {
                streamed.push((name.to_owned(), delay))
            }),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(
            delays,
            BTreeMap::from([
                ("fast".into(), 18),
                ("flaky".into(), 77),
                ("stuck".into(), 0)
            ])
        );
        assert_eq!(streamed.len(), 3);
        // The 502 ends the first probe; the retry succeeds in one request.
        assert_eq!(flaky_hits.load(Ordering::SeqCst), 2);
        let report = api.measurement_diagnostics().pop().unwrap();
        assert!(report.completed);
        assert_eq!(report.codes[&MeasurementCode::NodeTimeout], 1);
        assert_eq!(report.codes[&MeasurementCode::ControllerHttp], 1);
        // A lone stuck probe is a node timeout while the controller answers.
        assert_eq!(api.delay("stuck").await.unwrap(), 0);
        assert_eq!(
            api.measurement_diagnostics().pop().unwrap().codes[&MeasurementCode::NodeTimeout],
            1
        );
        server.abort();
    }

    #[tokio::test]
    async fn node_timeouts_retry_once_after_primary_pass_and_confirmation_does_not_retry() {
        use std::{
            collections::HashMap,
            sync::{Arc, Mutex},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(Mutex::new(HashMap::<String, usize>::new()));
        let counted = hits.clone();
        let server = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                    let n = socket.read(&mut buffer).await.unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&buffer[..n]);
                }
                let request = String::from_utf8(request).unwrap();
                let (status, body) = if request.starts_with("GET /proxies HTTP") {
                    (
                        "200 OK",
                        r#"{"proxies":{"Proxy":{"type":"Selector","now":"fast","all":["flaky_timeout","dead_timeout","refused","fast"]},"flaky_timeout":{"type":"Socks5"},"dead_timeout":{"type":"Socks5"},"refused":{"type":"Socks5"},"fast":{"type":"Socks5"}}}"#.to_owned(),
                    )
                } else if request.starts_with("GET /providers/proxies HTTP") {
                    ("200 OK", r#"{"providers":{}}"#.to_owned())
                } else if request.starts_with("GET /configs HTTP") {
                    ("200 OK", r#"{"mode":"rule"}"#.to_owned())
                } else {
                    let name = request
                        .strip_prefix("GET /proxies/")
                        .and_then(|rest| rest.split('/').next())
                        .unwrap()
                        .to_owned();
                    let is_confirmation =
                        request.contains("expected=204") || request.contains("expected=200");
                    let key = if is_confirmation {
                        format!(
                            "confirm:{name}:{}",
                            if request.contains("cloudflare.com") {
                                "cf"
                            } else {
                                "gs"
                            }
                        )
                    } else {
                        name.clone()
                    };
                    let index = {
                        let mut hits = counted.lock().unwrap();
                        let entry = hits.entry(key).or_default();
                        *entry += 1;
                        *entry - 1
                    };
                    if is_confirmation {
                        ("504 Gateway Timeout", "{}".to_owned())
                    } else {
                        match (name.as_str(), index) {
                            ("fast", _) => ("200 OK", r#"{"delay":31}"#.to_owned()),
                            ("refused", _) => ("503 Service Unavailable", "{}".to_owned()),
                            ("flaky_timeout", 0) => ("504 Gateway Timeout", "{}".to_owned()),
                            ("flaky_timeout", _) => ("200 OK", r#"{"delay":88}"#.to_owned()),
                            ("dead_timeout", _) => ("504 Gateway Timeout", "{}".to_owned()),
                            ("single_flaky", 0) => ("504 Gateway Timeout", "{}".to_owned()),
                            ("single_flaky", _) => ("200 OK", r#"{"delay":64}"#.to_owned()),
                            ("single_dead", _) => ("504 Gateway Timeout", "{}".to_owned()),
                            _ => unreachable!("unexpected probe {name} #{index}"),
                        }
                    }
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Default::default()
        })
        .unwrap();
        let mut streamed = Vec::new();
        let delays = api
            .delay_group_with("Proxy", |name, delay| {
                streamed.push((name.to_owned(), delay))
            })
            .await
            .unwrap();
        assert_eq!(
            delays,
            BTreeMap::from([
                ("dead_timeout".into(), 0),
                ("fast".into(), 31),
                ("flaky_timeout".into(), 88),
                ("refused".into(), 0),
            ])
        );
        // Primary pass emits non-timeout nodes before deferred timeout retries settle.
        assert_eq!(streamed.len(), 4);
        let fast_pos = streamed.iter().position(|(n, _)| n == "fast").unwrap();
        let refused_pos = streamed.iter().position(|(n, _)| n == "refused").unwrap();
        let flaky_pos = streamed
            .iter()
            .position(|(n, _)| n == "flaky_timeout")
            .unwrap();
        let dead_pos = streamed
            .iter()
            .position(|(n, _)| n == "dead_timeout")
            .unwrap();
        assert!(fast_pos < flaky_pos && fast_pos < dead_pos);
        assert!(refused_pos < flaky_pos && refused_pos < dead_pos);
        {
            let hits = hits.lock().unwrap();
            assert_eq!(hits["fast"], 1);
            assert_eq!(hits["refused"], 1);
            assert_eq!(hits["flaky_timeout"], 2);
            assert_eq!(hits["dead_timeout"], 2);
        }
        let report = api.measurement_diagnostics().pop().unwrap();
        assert_eq!(report.concurrency, PROBE_CONCURRENCY);
        assert_eq!((report.attempted, report.succeeded), (6, 2));
        assert_eq!(report.codes[&MeasurementCode::NodeTimeout], 3);
        assert_eq!(report.codes[&MeasurementCode::NodeFailed], 1);

        // Standalone single-node probes also retry HTTP 504 once.
        assert_eq!(api.delay("single_flaky").await.unwrap(), 64);
        assert_eq!(api.delay("single_dead").await.unwrap(), 0);
        {
            let hits = hits.lock().unwrap();
            assert_eq!(hits["single_flaky"], 2);
            assert_eq!(hits["single_dead"], 2);
        }

        // Unreachable confirmation already checks two targets and must not retry 504s.
        assert!(api.confirm_all_nodes_unreachable().await.unwrap());
        {
            let hits = hits.lock().unwrap();
            for node in ["fast", "refused", "flaky_timeout", "dead_timeout"] {
                assert_eq!(hits[&format!("confirm:{node}:gs")], 1);
                assert_eq!(hits[&format!("confirm:{node}:cf")], 1);
            }
        }
        server.abort();
    }

    #[tokio::test]
    async fn a_silent_controller_is_still_a_controller_failure() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0; 4096];
                    while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                        let Ok(n) = socket.read(&mut buffer).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        request.extend_from_slice(&buffer[..n]);
                    }
                    if !request.starts_with(b"GET /proxies HTTP") {
                        std::future::pending::<()>().await;
                    }
                    let body = r#"{"proxies":{"Proxy":{"type":"Selector","now":"a","all":["a","b"]},"a":{"type":"Socks5"},"b":{"type":"Socks5"}}}"#;
                    let _ = socket
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                });
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Default::default()
        })
        .unwrap();
        let mut streamed = Vec::new();
        let result = tokio::time::timeout(
            Duration::from_secs(8),
            api.delay_group_with("Proxy", |name, delay| {
                streamed.push((name.to_owned(), delay))
            }),
        )
        .await
        .unwrap();
        assert!(result.is_err());
        assert!(streamed.is_empty());
        let report = api.measurement_diagnostics().pop().unwrap();
        assert!(!report.completed);
        assert_eq!(report.codes[&MeasurementCode::ControllerTimeout], 2);
        server.abort();
    }

    #[test]
    fn delay_targets_match_group_auto_node_and_all_rules() {
        let proxies: Proxies = serde_json::from_str(
            r#"{"proxies":{"Proxy":{"type":"Selector","now":"Auto","all":["Auto","Sub","a","DIRECT","REJECT","PASS","COMPATIBLE"]},"Auto":{"type":"URLTest","now":"b","all":["b","DIRECT","REJECT"]},"Sub":{"type":"Selector","now":"c","all":["c"]},"a":{"type":"Shadowsocks"},"b":{"type":"Trojan"},"c":{"type":"VMess"},"DIRECT":{"type":"Direct"},"REJECT":{"type":"Reject"},"PASS":{"type":"Pass"},"COMPATIBLE":{"type":"Compatible"}}}"#,
        )
        .unwrap();
        let set = |items: &[&str]| {
            items
                .iter()
                .map(|item| (*item).to_owned())
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(
            delay_group_targets(&proxies, "Proxy"),
            set(&["Auto", "Sub", "a", "b", "DIRECT"])
        );
        assert_eq!(
            delay_group_targets(&proxies, "Auto"),
            set(&["Auto", "b", "DIRECT"])
        );
        assert_eq!(
            delay_node_targets(&proxies, "Auto"),
            set(&["Auto", "b", "DIRECT"])
        );
        assert_eq!(delay_node_targets(&proxies, "a"), set(&["a"]));
        assert_eq!(delay_node_targets(&proxies, ""), set(&[]));
        assert_eq!(delay_group_targets(&proxies, "Missing"), set(&[]));
        assert_eq!(delay_all_targets(&proxies), set(&["Auto", "a", "b", "c"]));
    }

    #[tokio::test]
    async fn reconfigured_same_endpoint_reuses_probe_gate_for_dedup() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (release, released) = tokio::sync::watch::channel(false);
        let hits = Arc::new(AtomicUsize::new(0));
        let counted = hits.clone();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 4096];
            while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                let n = socket.read(&mut buffer).await.unwrap();
                assert!(n > 0);
                request.extend_from_slice(&buffer[..n]);
            }
            counted.fetch_add(1, Ordering::SeqCst);
            let mut wait = released.clone();
            wait.wait_for(|open| *open).await.unwrap();
            let body = r#"{"delay":33}"#;
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        });
        let settings = Settings {
            controller_port: port,
            secret: "same-secret".into(),
            ..Default::default()
        };
        let api = Api::new(&settings).unwrap();
        let same = api.reconfigured(&settings).unwrap();
        let first = tokio::spawn(async move { api.delay("shared").await });
        tokio::time::timeout(Duration::from_secs(2), async {
            while hits.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let second = tokio::spawn(async move { same.delay("shared").await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        release.send(true).unwrap();
        assert_eq!(first.await.unwrap().unwrap(), 33);
        assert_eq!(second.await.unwrap().unwrap(), 33);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn single_stalled_group_member_checks_controller_liveness_before_failing_batch() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0; 4096];
                    while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                        let Ok(n) = socket.read(&mut buffer).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        request.extend_from_slice(&buffer[..n]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    let (status, body) = if request.starts_with("GET /proxies HTTP") {
                        (
                            "200 OK",
                            r#"{"proxies":{"Solo":{"type":"Selector","now":"stuck","all":["stuck"]},"stuck":{"type":"Socks5"}}}"#,
                        )
                    } else if request.starts_with("GET /version ") {
                        ("200 OK", r#"{"version":"fixture"}"#)
                    } else {
                        std::future::pending::<()>().await;
                        unreachable!()
                    };
                    let _ = socket
                        .write_all(
                            format!(
                                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                });
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Default::default()
        })
        .unwrap();
        let delays = tokio::time::timeout(Duration::from_secs(6), api.delay_group("Solo"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(delays, BTreeMap::from([("stuck".into(), 0)]));
        let report = api.measurement_diagnostics().pop().unwrap();
        assert!(report.completed);
        assert_eq!(report.codes[&MeasurementCode::NodeTimeout], 1);
        server.abort();
    }

    #[tokio::test]
    async fn nested_automatic_groups_refresh_inner_winner_before_measuring_outer() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let inner_refreshed = Arc::new(AtomicBool::new(false));
        let flag = inner_refreshed.clone();
        let server = tokio::spawn(async move {
            for _ in 0..8 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                    let n = socket.read(&mut buffer).await.unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&buffer[..n]);
                }
                let request = String::from_utf8(request).unwrap();
                let (status, body) = if request.starts_with("GET /proxies HTTP") {
                    (
                        "200 OK",
                        r#"{"proxies":{"AutoOuter":{"type":"URLTest","now":"AutoInner","all":["AutoInner","b"]},"AutoInner":{"type":"URLTest","now":"a","all":["a"]},"a":{"type":"Socks5"},"b":{"type":"Socks5"}}}"#,
                    )
                } else if request.starts_with("GET /proxies/a/delay?") {
                    ("200 OK", r#"{"delay":22}"#)
                } else if request.starts_with("DELETE /proxies/AutoInner HTTP") {
                    flag.store(true, Ordering::SeqCst);
                    ("204 No Content", "")
                } else if request.starts_with("GET /proxies/AutoInner HTTP") {
                    ("200 OK", r#"{"type":"URLTest","now":"a","all":["a"]}"#)
                } else if request.starts_with("GET /proxies/AutoInner/delay?") {
                    assert!(
                        flag.load(Ordering::SeqCst),
                        "Outer must measure AutoInner only after AutoInner refreshes its winner"
                    );
                    ("200 OK", r#"{"delay":25}"#)
                } else if request.starts_with("GET /proxies/b/delay?") {
                    ("200 OK", r#"{"delay":90}"#)
                } else if request.starts_with("DELETE /proxies/AutoOuter HTTP") {
                    ("204 No Content", "")
                } else {
                    assert!(request.starts_with("GET /proxies/AutoOuter HTTP"));
                    (
                        "200 OK",
                        r#"{"type":"URLTest","now":"AutoInner","all":["AutoInner","b"]}"#,
                    )
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
        });
        let api = Api::new(&Settings {
            controller_port: port,
            ..Default::default()
        })
        .unwrap();
        let delays = api.delay_group("AutoOuter").await.unwrap();
        assert_eq!(
            delays,
            BTreeMap::from([
                ("AutoInner".into(), 22),
                ("AutoOuter".into(), 25),
                ("a".into(), 22),
                ("b".into(), 90),
            ])
        );
        server.await.unwrap();
    }
}
