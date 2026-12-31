mod datagram;
mod error;
mod http;
#[cfg(test)]
mod inspection_tests;
mod networks;
mod process;
mod progress;
mod route;
mod targets;
#[cfg(test)]
mod tests;
mod text;
mod transport;
mod website;

pub use progress::Progress;
pub use targets::{DOWNLOAD_SOURCES, Targets, UDP_SERVERS};

use crate::{api::Api, config::Language, messages, probe};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::{
    ops::RangeInclusive,
    path::PathBuf,
    time::{Duration, Instant},
};

pub const MEGABYTE: u64 = 1_000_000;
const COUNT: RangeInclusive<u16> = 1..=20;
const INTERVAL_MS: RangeInclusive<u64> = 100..=5000;
const SECONDS: RangeInclusive<u64> = 1..=60;
const MAX_BYTES: RangeInclusive<u64> = 1000..=1000 * MEGABYTE;
const MAX_HOPS: RangeInclusive<u8> = 1..=30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    Website,
    Dns,
    Phase,
    Family,
    Tls,
    Stability,
    Udp,
    Ping,
    Trace,
    Download,
    Tcp,
    Http,
    Route,
}

impl Tool {
    pub const ALL: [Self; 13] = [
        Self::Website,
        Self::Dns,
        Self::Phase,
        Self::Family,
        Self::Tls,
        Self::Stability,
        Self::Udp,
        Self::Ping,
        Self::Trace,
        Self::Download,
        Self::Tcp,
        Self::Http,
        Self::Route,
    ];

    /// The interfaces list these. The website check covers connection timing,
    /// both address families, the certificate and HTTP details, so those stay
    /// reachable only as separate commands.
    pub const MENU: [Self; 9] = [
        Self::Website,
        Self::Dns,
        Self::Tcp,
        Self::Udp,
        Self::Stability,
        Self::Download,
        Self::Trace,
        Self::Ping,
        Self::Route,
    ];

    pub fn parse(value: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|tool| tool.id() == value)
            .context("未知网络工具")
    }

    pub fn at(index: i32) -> Result<Self> {
        usize::try_from(index)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
            .context("未知网络工具")
    }

    pub fn index(self) -> i32 {
        Self::ALL.iter().position(|tool| *tool == self).unwrap() as i32
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Website => "check",
            Self::Dns => "dns",
            Self::Phase => "phase",
            Self::Family => "family",
            Self::Tls => "tls",
            Self::Stability => "stability",
            Self::Udp => "udp",
            Self::Ping => "ping",
            Self::Trace => "trace",
            Self::Download => "download",
            Self::Tcp => "tcp",
            Self::Http => "http",
            Self::Route => "route",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Website => "网站检查",
            Self::Dns => "DNS 查询",
            Self::Phase => "连接耗时",
            Self::Family => "IPv4 / IPv6",
            Self::Tls => "TLS 证书",
            Self::Stability => "稳定性",
            Self::Udp => "UDP 连通",
            Self::Ping => "Ping",
            Self::Trace => "路由追踪",
            Self::Download => "下载测速",
            Self::Tcp => "TCP 端口",
            Self::Http => "HTTP 检查",
            Self::Route => "节点线路",
        }
    }

    pub fn restricted(self) -> bool {
        matches!(self, Self::Udp | Self::Ping | Self::Trace | Self::Route)
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Website => "依次检查解析、响应、连接耗时、IPv4 / IPv6、证书和 HTTP",
            Self::Dns => "查询记录、TTL 和返回码，对照系统与内核解析",
            Self::Phase => "分段测量线路建连、TLS 与首字节；线路建连含解析与规则处理",
            Self::Family => "经当前代理分别访问目标 IPv4 / IPv6，不代表本机地址族能力",
            Self::Tls => "仅检查 TLS 握手和证书，不发送 HTTP 请求",
            Self::Stability => "连续请求同一地址，单列首次建连，再统计平均与抖动",
            Self::Udp => "经内核 UDP 中继向目标 DNS 服务器发送探针",
            Self::Ping => "系统 ICMP 往返与丢包，不代表代理节点延迟",
            Self::Trace => "系统逐跳探针，部分跳不响应属于常见情况",
            Self::Download => "经当前线路单连接测速，达到流量或时间上限即停止",
            Self::Tcp => "经当前线路连接指定端口，确认目标是否有回应",
            Self::Http => "分析状态、耗时、跳转和安全响应头；Cookie 和认证头不展示",
            Self::Route => "查看到当前节点的去程线路，参考出口所在国家或地区的公共探针回程",
        }
    }

    pub fn needs_target(self) -> bool {
        self != Self::Route
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub count: u16,
    pub interval_ms: u64,
    pub seconds: u64,
    pub max_bytes: u64,
    pub max_hops: u8,
    pub record_type: String,
    pub method: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            count: 5,
            interval_ms: 1000,
            seconds: 10,
            max_bytes: 100 * MEGABYTE,
            max_hops: 20,
            record_type: "ADDR".into(),
            method: "HEAD".into(),
        }
    }
}

impl Options {
    /// Fields arrive as `count|interval|seconds|megabytes|hops[|type|method]`.
    /// An unreadable number becomes zero so validation names its own range.
    pub fn from_fields(fields: &str) -> Self {
        if fields.is_empty() {
            return Self::default();
        }
        let values: Vec<_> = fields.split('|').collect();
        if fields.len() > 128 || !matches!(values.len(), 5 | 7) {
            return Self {
                count: 0,
                ..Self::default()
            };
        }
        let number = |index: usize| values[index].trim();
        Self {
            count: number(0).parse().unwrap_or(0),
            interval_ms: number(1).parse().unwrap_or(0),
            seconds: number(2).parse().unwrap_or(0),
            max_bytes: number(3)
                .parse::<u64>()
                .unwrap_or(0)
                .saturating_mul(MEGABYTE),
            max_hops: number(4).parse().unwrap_or(0),
            record_type: values.get(5).copied().unwrap_or("ADDR").into(),
            method: values.get(6).copied().unwrap_or("HEAD").into(),
        }
    }

    fn budget(&self, tool: Tool) -> Duration {
        let seconds = match tool {
            Tool::Stability => 120,
            Tool::Family | Tool::Download => self.seconds * 2 + 10,
            Tool::Trace => u64::from(self.max_hops) * 3 + 16,
            Tool::Ping => u64::from(self.count) * 2 + 10,
            Tool::Route => {
                ((u64::from(self.max_hops) * 3 + 10) * route::PROBES.len() as u64).max(60) + 40
            }
            Tool::Website => 40 + self.seconds * 4,
            Tool::Dns => 40,
            _ => self.seconds + 10,
        };
        Duration::from_secs(seconds)
    }

    pub fn validate(&self) -> Result<()> {
        self.validate_for_language(Language::SimplifiedChinese)
    }

    pub fn validate_for_language(&self, language: Language) -> Result<()> {
        ensure!(
            COUNT.contains(&self.count),
            "{}",
            messages::network_tool_invalid_count(language)
        );
        ensure!(
            INTERVAL_MS.contains(&self.interval_ms),
            "{}",
            messages::network_tool_invalid_interval(language)
        );
        ensure!(
            SECONDS.contains(&self.seconds),
            "{}",
            messages::network_tool_invalid_timeout(language)
        );
        ensure!(
            MAX_BYTES.contains(&self.max_bytes),
            "{}",
            messages::network_tool_invalid_size_limit(language)
        );
        ensure!(
            MAX_HOPS.contains(&self.max_hops),
            "{}",
            messages::network_tool_invalid_hop_limit(language)
        );
        ensure!(
            matches!(
                self.record_type.as_str(),
                "ADDR" | "A" | "AAAA" | "CNAME" | "MX" | "TXT" | "NS" | "SOA" | "PTR" | "CAA"
            ),
            "{}",
            messages::network_tool_invalid_record_type(language)
        );
        ensure!(
            matches!(self.method.as_str(), "HEAD" | "GET" | "OPTIONS"),
            "{}",
            messages::network_tool_invalid_http_method(language)
        );
        Ok(())
    }
}

#[derive(Clone)]
pub struct Environment {
    pub port: Option<u16>,
    pub api: Option<Api>,
    pub protected: bool,
    pub udp_enabled: bool,
    /// System probes would be captured by the core instead of leaving directly.
    pub tun: bool,
    /// The bundled ASN database.
    pub networks: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub label: String,
    pub detail: String,
    pub success: Option<bool>,
    pub code: &'static str,
    #[serde(skip)]
    pub detail_english: Option<String>,
}

impl Entry {
    fn new(
        label: &str,
        detail: impl Into<String>,
        success: Option<bool>,
        code: &'static str,
    ) -> Self {
        Self {
            label: label.into(),
            detail: bounded(&detail.into(), 2048),
            success,
            code,
            detail_english: None,
        }
    }

    fn ok(label: &str, detail: impl Into<String>) -> Self {
        Self::new(label, detail, Some(true), "ok")
    }

    fn unknown(label: &str, detail: impl Into<String>, code: &'static str) -> Self {
        Self::new(label, detail, None, code)
    }

    fn error(label: &str, detail: impl Into<String>, code: &'static str) -> Self {
        Self::new(label, detail, Some(false), code)
    }

    /// Titles one part of a report that combines several checks.
    fn section(label: &str) -> Self {
        Self::new(label, "", None, "section")
    }

    pub fn line_in(&self, language: Language) -> String {
        let label = entry_label_in(&self.label, language);
        if self.code == "section" {
            return match language {
                Language::SimplifiedChinese => format!("【{label}】"),
                Language::English => format!("[{label}]"),
            };
        }
        format!("{label} · {}", self.line_detail(language))
    }

    fn row_in(&self, language: Language) -> Row {
        let label = entry_label_in(&self.label, language);
        if self.code == "section" {
            let (title, note) = label
                .split_once('：')
                .or_else(|| label.split_once(": "))
                .unwrap_or((&label, ""));
            return Row::new(RowKind::Section, title, "", note);
        }
        let detail = self.line_detail(language);
        if self.code == "information" && text::explains(&self.label) {
            return Row::new(RowKind::Note, "", detail, "");
        }
        let failed = self.success == Some(false);
        // Only a measured value deserves to stand out.
        let (kind, value, note) = if self.success.is_some() && text::headline(&self.label) {
            let (value, note) = text::split_headline(&self.label, &detail);
            (RowKind::Headline, value, note)
        } else {
            (RowKind::Line, detail.as_str(), "")
        };
        Row {
            failed,
            ..Row::new(kind, label, value, note)
        }
    }

    fn line_detail(&self, language: Language) -> String {
        match (&self.detail_english, language) {
            (Some(detail), Language::English) => detail.clone(),
            _ => entry_detail_in(&self.label, &self.detail, self.code, language),
        }
    }

    fn with_english_detail(mut self, detail: impl AsRef<str>) -> Self {
        self.detail_english = Some(bounded(detail.as_ref(), 2048));
        self
    }
}

/// How the graphical interfaces weigh one part of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Status,
    Section,
    Headline,
    Line,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub label: String,
    pub value: String,
    pub note: String,
    pub failed: bool,
}

impl Row {
    fn new(
        kind: RowKind,
        label: impl Into<String>,
        value: impl Into<String>,
        note: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            label: label.into(),
            value: value.into(),
            note: note.into(),
            failed: false,
        }
    }

    /// A message shown in place of a report, such as a cancelled check.
    pub fn status(text: impl Into<String>) -> Self {
        Self::new(RowKind::Status, "", text, "")
    }
}

fn rows(heading: [String; 2], entries: &[Entry], language: Language) -> Vec<Row> {
    heading
        .into_iter()
        .map(Row::status)
        .chain(entries.iter().map(|entry| entry.row_in(language)))
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub schema: u8,
    pub tool: Tool,
    pub target: String,
    pub elapsed_ms: u128,
    pub status: &'static str,
    pub entries: Vec<Entry>,
}

impl Report {
    fn push(&mut self, entry: Entry) {
        progress::send(&entry);
        self.entries.push(entry);
    }

    fn extend(&mut self, entries: impl IntoIterator<Item = Entry>) {
        entries.into_iter().for_each(|entry| self.push(entry));
    }

    pub fn localize_route_for_display(&mut self, language: Language) {
        if language == Language::English {
            for entry in &mut self.entries {
                if let Some(detail) = &entry.detail_english {
                    entry.detail.clone_from(detail);
                }
            }
        }
    }

    pub fn lines(&self) -> Vec<String> {
        self.lines_in(Language::SimplifiedChinese)
    }

    pub fn lines_in(&self, language: Language) -> Vec<String> {
        self.heading(language)
            .into_iter()
            .chain(self.entries.iter().map(|entry| entry.line_in(language)))
            .collect()
    }

    pub fn rows_in(&self, language: Language) -> Vec<Row> {
        rows(self.heading(language), &self.entries, language)
    }

    fn heading(&self, language: Language) -> [String; 2] {
        [
            messages::network_tool_report_status(
                language,
                self.elapsed_ms,
                match self.status {
                    "complete" => messages::network_tool_status_complete(language),
                    "partial" => messages::network_tool_status_partial(language),
                    "failed" => messages::network_tool_status_failed(language),
                    "unavailable" => messages::network_tool_status_unavailable(language),
                    _ => messages::network_tool_status_unknown(language),
                },
            ),
            messages::network_tool_report_target(
                language,
                if self.target == "未检查"
                    && self
                        .entries
                        .iter()
                        .any(|entry| matches!(entry.code, "invalid_options" | "invalid_target"))
                {
                    messages::network_tool_target_not_checked(language)
                } else if self.tool == Tool::Route {
                    language.text("当前节点", "Current node")
                } else {
                    &self.target
                },
            ),
        ]
    }

    fn finish(&mut self, start: Instant) {
        self.elapsed_ms = start.elapsed().as_millis();
        self.entries.truncate(48);
        let success = self.entries.iter().any(|entry| entry.success == Some(true));
        let failure = self
            .entries
            .iter()
            .any(|entry| entry.success == Some(false));
        let incomplete = self.entries.iter().any(|entry| {
            entry.success.is_none()
                && !matches!(
                    entry.code,
                    "information"
                        | "not_applicable"
                        | "literal_ip"
                        | "process_output"
                        | "output_truncated"
                        | "byte_limit"
                        | "time_limit"
                        | "completed"
                        | "section"
                )
        });
        self.status = match (success, failure) {
            (true, true) => "partial",
            (true, false) if incomplete => "partial",
            (true, false) => "complete",
            (false, true) => "failed",
            (false, false) => "unavailable",
        };
    }
}

pub fn entry_label_in(label: &str, language: Language) -> String {
    text::label(label, language)
}

pub fn entry_detail_in(label: &str, detail: &str, code: &str, language: Language) -> String {
    text::detail(label, detail, code, language)
}

/// Paths, queries and credentials never leave the input field.
fn target_name(tool: Tool, target: &str) -> Option<String> {
    if !tool.needs_target() {
        return Some("当前节点".into());
    }
    Some(
        probe::diagnostic_url(target)
            .ok()?
            .origin()
            .ascii_serialization(),
    )
}

fn bounded(value: &str, limit: usize) -> String {
    value
        .chars()
        .filter(|character| !character.is_control() || *character == '\n')
        .take(limit)
        .collect()
}

/// Reports every finding as soon as it is known. The returned report stays the
/// complete and final result.
pub async fn run_streaming(
    tool: Tool,
    target: &str,
    context: Environment,
    options: Options,
    updates: tokio::sync::mpsc::UnboundedSender<Entry>,
) -> Result<Report> {
    progress::stream(updates, run(tool, target, context, options)).await
}

pub async fn run(
    tool: Tool,
    target: &str,
    context: Environment,
    mut options: Options,
) -> Result<Report> {
    options.record_type.make_ascii_uppercase();
    options.method.make_ascii_uppercase();
    let start = Instant::now();
    let mut report = Report {
        schema: 1,
        tool,
        target: "未检查".into(),
        elapsed_ms: 0,
        status: "unavailable",
        entries: Vec::new(),
    };
    if let Err(error) = options.validate() {
        let english = options.validate_for_language(Language::English);
        report.push(
            Entry::error("检查参数", error.to_string(), "invalid_options").with_english_detail(
                english.map_or_else(|error| error.to_string(), |()| String::new()),
            ),
        );
        report.finish(start);
        return Ok(report);
    }
    let address = if tool.needs_target() {
        target
    } else {
        route::SERVICES[0]
    };
    let url = match probe::diagnostic_url(address) {
        Ok(url) => url,
        Err(_) => {
            report.push(Entry::error(
                "目标地址",
                "请输入域名、IP 或 HTTP/HTTPS 地址；不支持嵌入账号密码",
                "invalid_target",
            ));
            report.finish(start);
            return Ok(report);
        }
    };
    report.target = target_name(tool, target).unwrap_or_default();
    if context.protected && tool.restricted() {
        report.push(Entry::unknown(
            "当前工具",
            "Claude 保护开启或状态未知，无法确认探针的受保护出口，未发起请求",
            "protection_restricted",
        ));
    } else if tool == Tool::Udp && !context.udp_enabled {
        report.push(Entry::unknown(
            "UDP 探针",
            "设置中已关闭 UDP，未发送探针",
            "udp_disabled",
        ));
    } else {
        let operation = async {
            match tool {
                Tool::Website => website::run(&url, target, &context, &options, &mut report).await,
                Tool::Dns => http::dns(&url, &context, &options, &mut report).await,
                Tool::Tcp => transport::tcp(&url, target, &context, &options, &mut report).await,
                Tool::Http => http::inspect(&url, &context, &options, &mut report).await,
                Tool::Stability => http::stability(&url, &context, &options, &mut report).await,
                Tool::Download => http::download(&url, &context, &options, &mut report).await,
                Tool::Phase | Tool::Tls | Tool::Family => {
                    transport::run(tool, &url, &context, &options, &mut report).await
                }
                Tool::Route => route::run(&context, &options, &mut report).await,
                Tool::Udp => datagram::run(&url, target, &context, &options, &mut report).await,
                Tool::Ping | Tool::Trace => {
                    process::run(tool, &url, &context, &options, &mut report).await
                }
            }
        };
        match tokio::time::timeout(options.budget(tool), operation).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => report.push(error::entry("检查失败", &error)),
            Err(_) => report.push(Entry::error(
                "检查停止",
                "已达到本次检查时限",
                "probe_timeout",
            )),
        }
    }
    report.finish(start);
    Ok(report)
}

fn from_check(label: &str, check: probe::DiagnosticCheck) -> Entry {
    let mut entry = Entry::new(
        label,
        check.detail,
        check.success,
        match check.success {
            Some(true) => "ok",
            Some(false) => "probe_failed",
            None => "not_observed",
        },
    );
    entry.detail_english = check.detail_english.map(|detail| bounded(&detail, 2048));
    entry
}

fn proxy_port(context: &Environment) -> Result<u16> {
    context.port.filter(|port| *port != 0).ok_or_else(|| {
        error::failure(
            "core_unavailable",
            "内核未运行或代理端口不可用；请先启动内核",
        )
    })
}

async fn resolve(url: &reqwest::Url, context: &Environment) -> Result<Vec<std::net::IpAddr>> {
    let host = url
        .host_str()
        .context("目标缺少主机名")?
        .trim_matches(['[', ']']);
    if let Ok(address) = host.parse() {
        return Ok(vec![address]);
    }
    let api = context
        .api
        .as_ref()
        .ok_or_else(|| error::failure("controller_unavailable", "内核解析接口不可用"))?;
    let mut addresses = tokio::time::timeout(Duration::from_secs(5), api.resolve_domain(host))
        .await
        .map_err(|_| error::failure("dns_timeout", "内核解析超时"))?
        .map_err(|_| error::failure("dns_failed", "内核解析失败，请检查内核日志"))?;
    addresses.sort();
    addresses.dedup();
    addresses.truncate(16);
    if addresses.is_empty() {
        return Err(error::failure("dns_no_address", "内核未返回目标地址"));
    }
    Ok(addresses)
}
