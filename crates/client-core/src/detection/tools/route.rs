//! The path to the current node and the path back. The way out is traced from
//! this computer. The way back cannot be measured without access to the node,
//! so a public probe in the same network stands in for it.
use super::{networks::Operator, process::Probes, *};
use reqwest::Client;
use serde_json::{Value, json};
use std::{net::IpAddr, path::PathBuf};

pub(super) const SERVICES: [&str; 2] = ["https://ipinfo.io/json", "https://ipwho.is/"];
/// The ways to trace a node, tried in this order until a backbone is named.
/// Ubuntu ships `mtr` and `tracepath` but not `traceroute`.
pub(super) const PROBES: &[Probes] = if cfg!(target_os = "linux") {
    &[Probes::Cycles, Probes::Repeated, Probes::Echo]
} else if cfg!(target_os = "macos") {
    &[Probes::Repeated, Probes::Echo]
} else {
    &[Probes::Repeated]
};
const RESPONSE_LIMIT: usize = 256 * 1024;
const RETURN_TARGETS: [(&str, &str); 4] = [
    ("回程 · 电信", "219.141.140.10"),
    ("回程 · 联通", "202.106.195.68"),
    ("回程 · 移动", "221.179.155.161"),
    ("回程 · 教育网", "202.112.0.35"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carrier {
    Cn2,
    Telecom,
    TelecomGlobal,
    Unicom,
    UnicomPremium,
    UnicomGlobal,
    MobileGlobal,
    MobilePremium,
    Mobile,
    Education,
    Science,
}

impl Carrier {
    fn name(self, language: Language) -> &'static str {
        let (chinese, english) = match self {
            Self::Cn2 => ("电信 CN2（AS4809）", "Telecom CN2 (AS4809)"),
            Self::Telecom => ("电信 163（AS4134）", "Telecom 163 (AS4134)"),
            Self::TelecomGlobal => ("电信国际 CTGNet（AS23764）", "Telecom CTGNet (AS23764)"),
            Self::Unicom => ("联通 169（AS4837）", "Unicom 169 (AS4837)"),
            Self::UnicomPremium => ("联通 9929（AS9929）", "Unicom 9929 (AS9929)"),
            Self::UnicomGlobal => ("联通国际（AS10099）", "Unicom Global (AS10099)"),
            Self::MobileGlobal => ("移动国际 CMI（AS58453）", "Mobile CMI (AS58453)"),
            Self::MobilePremium => ("移动 CMIN2（AS58807）", "Mobile CMIN2 (AS58807)"),
            Self::Mobile => ("移动骨干（AS9808）", "Mobile backbone (AS9808)"),
            Self::Education => ("教育网 CERNET（AS4538）", "CERNET (AS4538)"),
            Self::Science => ("科技网 CSTNET（AS7497）", "CSTNET (AS7497)"),
        };
        language.text(chinese, english)
    }

    /// Backbone routers are recognized by address because several of them,
    /// CN2 in particular, use addresses that are not announced under any AS.
    fn find(address: Option<IpAddr>, networks: &[u64]) -> Option<Self> {
        if networks.contains(&58807) {
            return Some(Self::MobilePremium);
        }
        if let Some(IpAddr::V4(address)) = address {
            match address.octets() {
                [59, 43, ..] => return Some(Self::Cn2),
                [202, 97, ..] => return Some(Self::Telecom),
                // Registered to China Telecom's Hong Kong branch, mostly unannounced.
                [69, 194, 160..=175, _] | [183, 91, 32..=39, _] | [203, 22, 176..=179, _] => {
                    return Some(Self::TelecomGlobal);
                }
                [219, 158, ..] => return Some(Self::Unicom),
                [210, 51, ..] | [218, 105, ..] => return Some(Self::UnicomPremium),
                [223, 118..=121, ..] => return Some(Self::MobileGlobal),
                [221, 176 | 183, ..] => return Some(Self::Mobile),
                _ => {}
            }
        }
        networks.iter().find_map(|network| {
            Some(match network {
                4809 => Self::Cn2,
                4134 => Self::Telecom,
                23764 => Self::TelecomGlobal,
                4837 => Self::Unicom,
                9929 => Self::UnicomPremium,
                10099 => Self::UnicomGlobal,
                58453 => Self::MobileGlobal,
                9808 => Self::Mobile,
                4538 | 23910 => Self::Education,
                7497 => Self::Science,
                _ => return None,
            })
        })
    }
}

#[derive(Default)]
struct Hop {
    address: Option<IpAddr>,
    networks: Vec<u64>,
    operator: Option<Operator>,
}

/// Names the operator when its routers answered but none of them tells which
/// backbone was used.
fn operator(hops: &[Hop], language: Language) -> Option<String> {
    let mut names = Vec::new();
    for hop in hops {
        let found = hop.operator.or(match hop.address {
            // China Telecom's routers abroad, also seen behind its 163 backbone.
            Some(IpAddr::V4(address)) if matches!(address.octets(), [203, 215, 232..=239, _]) => {
                Some(Operator::Telecom)
            }
            _ => None,
        });
        let name = match found {
            Some(Operator::Telecom) => language.text("电信", "China Telecom"),
            Some(Operator::Unicom) => language.text("联通", "China Unicom"),
            Some(Operator::Mobile) => language.text("移动", "China Mobile"),
            None => continue,
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    (!names.is_empty()).then(|| {
        format!(
            "{}{}",
            names.join(" → "),
            language.text("，未确认具体骨干网", ", backbone not confirmed")
        )
    })
}

/// Tells silence from routers that belong to someone else.
fn unrecognized(hops: &[Hop], target: IpAddr, language: Language) -> &'static str {
    let public = |address: IpAddr| match address {
        IpAddr::V4(address) => {
            let [first, second, ..] = address.octets();
            !address.is_private() && !(first == 100 && second & 0xc0 == 64)
        }
        IpAddr::V6(address) => !address.is_unique_local() && !address.is_unicast_link_local(),
    };
    let answered = hops
        .iter()
        .filter_map(|hop| hop.address)
        .any(|address| address != target && public(address));
    if answered {
        language.text(
            "回应的路由器都不属于国内骨干网",
            "None of the routers that answered belong to a Chinese backbone",
        )
    } else {
        language.text(
            "途中路由器没有回应，无法判断线路",
            "No router on the way answered, so the route is unknown",
        )
    }
}

/// The backbones in travel order. Local access uses the same networks as the
/// ordinary backbones, so those only count when `access` is set.
fn carriers(hops: &[Hop], access: bool) -> Vec<Carrier> {
    const ACCESS: [u64; 3] = [4134, 4837, 9808];
    let mut found: Vec<Carrier> = Vec::new();
    for hop in hops {
        let networks: Vec<_> = hop
            .networks
            .iter()
            .copied()
            .filter(|network| access || !ACCESS.contains(network))
            .collect();
        if let Some(carrier) = Carrier::find(hop.address, &networks)
            && !found.contains(&carrier)
        {
            found.push(carrier);
        }
    }
    found
}

/// Names the backbones in travel order. `None` means none was recognized.
fn backbones(hops: &[Hop], language: Language) -> Option<String> {
    let mut found = carriers(hops, false);
    // A campus can hand over to an ordinary backbone, so these say nothing
    // about the rest of the path.
    let campus = |carrier: &Carrier| matches!(carrier, Carrier::Education | Carrier::Science);
    if found.iter().all(campus) {
        found = carriers(hops, true);
    }
    let mut text = found
        .iter()
        .map(|carrier| carrier.name(language))
        .collect::<Vec<_>>()
        .join(" → ");
    if found.contains(&Carrier::Cn2) {
        text.push_str(if found.contains(&Carrier::Telecom) {
            language.text("，疑似 CN2 GT", ", possibly CN2 GT")
        } else {
            language.text("，疑似 CN2 GIA", ", possibly CN2 GIA")
        });
    }
    (!text.is_empty()).then_some(text)
}

struct Exit {
    address: Option<IpAddr>,
    country: String,
    network: Option<u64>,
    owner: String,
}

/// Accepts both `ipinfo.io` and `ipwho.is`.
fn exit(record: &Value) -> Option<Exit> {
    let text = |value: &Value| bounded(value.as_str().unwrap_or_default().trim(), 96);
    let country = [&record["country_code"], &record["country"]]
        .into_iter()
        .map(text)
        .find(|value| value.len() == 2 && value.bytes().all(|byte| byte.is_ascii_uppercase()))?;
    let organization = text(&record["org"]);
    let (network, owner) = match organization
        .strip_prefix("AS")
        .and_then(|rest| rest.split_once(' '))
    {
        Some((number, owner)) => (number.parse().ok(), owner.to_owned()),
        None => (
            record["connection"]["asn"].as_u64(),
            text(&record["connection"]["org"]),
        ),
    };
    Some(Exit {
        address: record["ip"].as_str().and_then(|value| value.parse().ok()),
        country,
        network,
        owner,
    })
}

async fn json(mut response: reqwest::Response) -> Result<Value> {
    ensure!(response.status().is_success(), "HTTP {}", response.status());
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= RESPONSE_LIMIT, "响应过大");
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) async fn run(
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    let client = http::client(context, 10, reqwest::redirect::Policy::none())?;
    let mut found = None;
    let mut last_error = None;
    let mut route = None;
    for address in SERVICES {
        let response = match client.get(address).send().await {
            Ok(response) => response,
            Err(error) => {
                last_error = Some(error.without_url());
                continue;
            }
        };
        let mut observer = crate::update::RouteObserver::new(&response, context.api.clone());
        let (record, observed) = tokio::join!(json(response), observer.observation());
        let exit = record.ok().as_ref().and_then(exit);
        let complete = exit.is_some();
        // The two requests may use different nodes, so never combine them.
        if observed.is_some() || route.is_none() {
            (route, found) = (observed, exit);
        }
        if complete {
            break;
        }
    }
    if found.is_none()
        && route.is_none()
        && let Some(error) = last_error
    {
        return Err(error.into());
    }
    let Some(route) = route else {
        report.push(Entry::unknown(
            "当前节点",
            "未捕获到此请求的连接记录",
            "not_observed",
        ));
        return Ok(());
    };
    report.push(from_check(
        "当前节点",
        probe::route_check(&route.chain, &route.rule, &route.rule_payload),
    ));
    if goes_direct(
        route.chain.rsplit(" → ").next().unwrap_or_default(),
        context,
    )
    .await
    {
        report.push(
            Entry::unknown(
                "节点出口",
                "检测请求走了直连，没有经过代理节点；请改用全局模式或检查规则后重试",
                "route_direct",
            )
            .with_english_detail(
                "The test request went direct instead of through a node; use global mode or check the rules, then retry",
            ),
        );
        return Ok(());
    }
    match &found {
        Some(exit) => {
            let network = exit.network.map_or_else(String::new, |number| {
                format!(" · AS{number} {}", exit.owner)
            });
            report.push(Entry::ok("节点出口", format!("{}{network}", exit.country)));
        }
        None => report.push(
            Entry::unknown("节点出口", "未查到出口所在网络", "exit_unknown")
                .with_english_detail("The exit network could not be identified"),
        ),
    }
    let entry = entry_address(&route.remote, context).await;
    report.push(Entry::section("去程：本机到节点入口"));
    let back = async {
        match &found {
            Some(exit) => returning(&client, exit).await,
            None => Vec::new(),
        }
    };
    let (hops, back) = tokio::join!(outgoing(entry, context, options, report), back);
    if !back.is_empty() {
        returned(report, back, entry, found.and_then(|exit| exit.address));
    }
    // The hops only support the summary, so they never push the way back away.
    if !hops.is_empty() {
        report.push(Entry::section(
            "去程逐跳：没有列出的跳未回应探针，属于常见情况",
        ));
        report.extend(hops);
    }
    Ok(())
}

fn returned(report: &mut Report, back: Vec<Entry>, entry: Option<IpAddr>, exit: Option<IpAddr>) {
    report.push(Entry::section("回程参考：公共探针到国内三网和教育网"));
    report.extend(back);
    if let (Some(entry), Some(exit)) = (entry, exit)
        && entry.is_ipv4() == exit.is_ipv4()
        && entry != exit
    {
        report.push(
            Entry::unknown(
                "入口与出口",
                "两者地址不同，可能经过中转或专线；回程只代表出口一侧",
                "information",
            )
            .with_english_detail(
                "Their addresses differ, so traffic may be relayed; the return path only covers the exit side",
            ),
        );
    }
    report.push(
        Entry::unknown(
            "说明",
            "回程参考优先选用与出口同一网络的公共探针，无法保证同一机房。能登录节点服务器时，从服务器追踪自己的公网 IP 更准确",
            "information",
        )
        .with_english_detail(
            "Return traces prefer public probes on the same network. The data center may differ. For a more accurate result, trace your public IP from the node itself.",
        ),
    );
}

/// Direct outbounds may carry any name, and an empty group falls back to
/// `COMPATIBLE`. Their exit is the user's own connection, not a node.
async fn goes_direct(outbound: &str, context: &Environment) -> bool {
    if matches!(outbound, "DIRECT" | "COMPATIBLE" | "PASS") {
        return true;
    }
    let Some(api) = context.api.as_ref() else {
        return false;
    };
    let selection = tokio::time::timeout(Duration::from_secs(5), api.proxy_selection(outbound));
    matches!(
        selection.await,
        Ok(Ok(Some(proxy))) if matches!(proxy.kind.as_str(), "Direct" | "Compatible" | "Pass")
    )
}

/// The core reports the server a connection was dialed to.
async fn entry_address(remote: &str, context: &Environment) -> Option<IpAddr> {
    let address = match remote.trim_matches(['[', ']']).parse() {
        Ok(address) => address,
        Err(_) if remote.is_empty() => return None,
        Err(_) => {
            let addresses = context.api.as_ref()?.resolve_domain(remote);
            *tokio::time::timeout(Duration::from_secs(5), addresses)
                .await
                .ok()?
                .ok()?
                .first()?
        }
    };
    let private = match address {
        IpAddr::V4(address) => {
            address.is_private() || address.is_loopback() || address.is_unspecified()
        }
        IpAddr::V6(address) => address.is_loopback() || address.is_unspecified(),
    };
    (!private).then_some(address)
}

fn hop_entry(hop: &process::Hop, target: IpAddr, at: &Hop) -> Option<Entry> {
    hop.addresses.first()?;
    let carrier = Carrier::find(at.address, &at.networks);
    let detail = |language: Language| {
        let shown = hop
            .detail
            .split(' ')
            .map(|field| match process::address(field) {
                Some(address) if address == target => language.text("节点入口", "Node entry"),
                _ => field,
            })
            .collect::<Vec<_>>()
            .join(" ");
        match carrier {
            Some(carrier) => format!("{shown} · {}", carrier.name(language)),
            None => shown,
        }
    };
    Some(
        Entry::ok(
            &format!("第 {} 跳", hop.number),
            detail(Language::SimplifiedChinese),
        )
        .with_english_detail(detail(Language::English)),
    )
}

/// Many routers answer from addresses outside the known backbone ranges.
async fn located(hops: &[process::Hop], database: Option<PathBuf>) -> Vec<Hop> {
    let addresses: Vec<_> = hops.iter().map(|hop| hop.addresses.clone()).collect();
    let find = move || {
        let database = database.as_deref().and_then(networks::Networks::open);
        addresses
            .into_iter()
            .map(|addresses| {
                let mut routers = addresses.into_iter().map(|address| {
                    let network = database
                        .as_ref()
                        .and_then(|database| database.find(address));
                    Hop {
                        address: Some(address),
                        networks: network.iter().map(|network| network.number).collect(),
                        operator: network.and_then(|network| network.operator),
                    }
                });
                // Several routers can share a hop; keep the one that says most.
                let first = routers.next().unwrap_or_default();
                let named = |hop: &Hop| Carrier::find(hop.address, &hop.networks).is_some();
                if named(&first) {
                    return first;
                }
                routers.find(named).unwrap_or(first)
            })
            .collect()
    };
    tokio::task::spawn_blocking(find).await.unwrap_or_default()
}

/// Adds the routers that only answered this time.
fn merge(hops: &mut Vec<process::Hop>, again: Vec<process::Hop>) {
    for hop in again {
        match hops.iter_mut().find(|known| known.number == hop.number) {
            Some(known) if known.addresses.is_empty() => *known = hop,
            Some(known) => {
                let new = |address: &IpAddr| !known.addresses.contains(address);
                if hop.addresses.iter().any(new) {
                    known.addresses.extend(hop.addresses);
                    known.detail = format!("{} / {}", known.detail, hop.detail);
                }
            }
            None => hops.push(hop),
        }
    }
    hops.sort_by_key(|hop| hop.number);
}

/// Shows the hop being reached while the trace runs.
fn tracing_entry(hop: &process::Hop, target: IpAddr) -> Option<Entry> {
    let at = Hop {
        address: hop.addresses.first().copied(),
        ..Hop::default()
    };
    let found = hop_entry(hop, target, &at)?;
    let english = format!("Tracing · {}", found.line_in(Language::English));
    Some(
        Entry::unknown(
            "去程线路",
            format!("正在追踪 · {}", found.line_in(Language::SimplifiedChinese)),
            "progress",
        )
        .with_english_detail(english),
    )
}

/// Reports the path as a summary and returns its hops.
async fn outgoing(
    entry: Option<IpAddr>,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Vec<Entry> {
    if context.tun {
        report.push(
            Entry::unknown(
                "去程线路",
                if cfg!(target_os = "android") {
                    "VPN 会接管逐跳探针，手机上无法查看去程"
                } else {
                    "TUN 会接管逐跳探针，请改用系统代理后重试"
                },
                "route_tun",
            )
            .with_english_detail(if cfg!(target_os = "android") {
                "The VPN captures trace probes, so the outgoing path cannot be shown on a phone"
            } else {
                "TUN captures trace probes; switch to the system proxy and retry"
            }),
        );
        return Vec::new();
    }
    let Some(target) = entry else {
        report.push(
            Entry::unknown("去程线路", "未取得节点入口地址", "route_entry_unknown")
                .with_english_detail("The node's entry address is unknown"),
        );
        return Vec::new();
    };
    let max_hops = options.max_hops;
    let budget = Duration::from_secs(u64::from(max_hops) * 3 + 10);
    let (mut hops, mut path) = (Vec::new(), Vec::new());
    let mut failure = None;
    let mut echoed = false;
    // What one way of asking cannot see, another often can, so the next one
    // only runs while no backbone is known.
    for probes in PROBES {
        if echoed && *probes == Probes::Echo {
            continue;
        }
        if *probes == Probes::Cycles {
            // Its report only appears once it is done.
            progress::send(
                &Entry::unknown("去程线路", "正在追踪", "progress").with_english_detail("Tracing"),
            );
        }
        let announce = process::announcer(max_hops, |hop| tracing_entry(&hop, target));
        let found = match process::trace(target, options, *probes, budget, report, &announce).await
        {
            Ok(output) if *probes == Probes::Cycles => process::cycles(&output.text, max_hops),
            Ok(output) => process::hops(&output.text, max_hops),
            Err(error) => {
                if *probes == Probes::Repeated {
                    failure = Some(error);
                }
                continue;
            }
        };
        echoed |= *probes == Probes::Cycles && !found.is_empty();
        merge(&mut hops, found);
        path = located(&hops, context.networks.clone()).await;
        let complete = hops.iter().all(|hop| !hop.addresses.is_empty())
            && hops.iter().any(|hop| hop.addresses.contains(&target));
        if complete || !carriers(&path, false).is_empty() {
            break;
        }
    }
    if hops.is_empty()
        && let Some(error) = failure
    {
        report.push(if process::missing(&error) {
            process::trace_unavailable()
        } else {
            error::entry("系统探针", &error)
        });
        return Vec::new();
    }
    let reached = hops.iter().any(|hop| hop.addresses.contains(&target));
    let cut_short = hops
        .last()
        .is_some_and(|hop| hop.number == max_hops && !hop.addresses.is_empty());
    let detail = |language: Language| {
        let path = backbones(&path, language)
            .or_else(|| operator(&path, language))
            .unwrap_or_else(|| unrecognized(&path, target, language).into());
        let end = if reached {
            language.text("已到达节点入口", "reached the node entry")
        } else if cut_short {
            language.text(
                "达到跳数上限，尚未到节点入口，可调大最大跳数",
                "stopped at the hop limit before the node entry; raise the maximum hops to see more",
            )
        } else {
            language.text(
                "节点入口没有回应探针，不代表节点不可用",
                "the node entry did not answer probes, which does not mean it is down",
            )
        };
        format!("{path}{}{end}", language.text("；", "; "))
    };
    let code = if hops.is_empty() {
        "trace_destination_unconfirmed"
    } else {
        "ok"
    };
    let mut summary = Entry::new(
        "去程线路",
        detail(Language::SimplifiedChinese),
        (!hops.is_empty()).then_some(true),
        code,
    );
    summary.detail_english = Some(detail(Language::English));
    report.push(summary);
    hops.iter()
        .zip(&path)
        .filter_map(|(hop, at)| hop_entry(hop, target, at))
        .collect()
}

async fn returning(client: &Client, exit: &Exit) -> Vec<Entry> {
    let [telecom, unicom, mobile, education] = RETURN_TARGETS;
    let (telecom, unicom, mobile, education) = tokio::join!(
        measure(client, exit, telecom),
        measure(client, exit, unicom),
        measure(client, exit, mobile),
        measure(client, exit, education),
    );
    vec![telecom, unicom, mobile, education]
}

async fn measure(client: &Client, exit: &Exit, (label, target): (&str, &str)) -> Entry {
    match measurement(client, exit, target).await {
        Ok(record) => return_entry(label, exit, &record),
        Err(_) => Entry::unknown(
            label,
            "公共探针没有返回结果，请稍后重试",
            "return_unavailable",
        )
        .with_english_detail("The public probe returned no result; try again later"),
    }
}

async fn measurement(client: &Client, exit: &Exit, target: &str) -> Result<Value> {
    const SERVICE: &str = "https://api.globalping.io/v1/measurements";
    let mut locations = vec![json!({"country": exit.country})];
    if let Some(network) = exit.network {
        locations.insert(0, json!({"country": exit.country, "asn": network}));
    }
    let mut created = None;
    for location in locations {
        let response = client
            .post(SERVICE)
            .json(&json!({
                "type": "mtr", "target": target, "limit": 1, "locations": [location],
                "measurementOptions": {"packets": 3}
            }))
            .send()
            .await?;
        // The service answers 422 when no probe is online at this location.
        if response.status() != reqwest::StatusCode::UNPROCESSABLE_ENTITY {
            created = Some(json(response).await?);
            break;
        }
    }
    let created = created.context("没有可用的公共探针")?;
    let id = created["id"].as_str().context("探针服务未返回编号")?;
    ensure!(
        id.len() <= 64
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
        "探针编号无效"
    );
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let record = json(client.get(format!("{SERVICE}/{id}")).send().await?).await?;
        if record["status"] != "in-progress" {
            return Ok(record);
        }
    }
    bail!("公共探针超时")
}

fn return_entry(label: &str, exit: &Exit, record: &Value) -> Entry {
    let result = &record["results"][0];
    let (hops, delays): (Vec<Hop>, Vec<Option<f64>>) = result["result"]["hops"]
        .as_array()
        .into_iter()
        .flatten()
        .take(64)
        .map(|hop| {
            let place = Hop {
                address: hop["resolvedAddress"]
                    .as_str()
                    .and_then(|value| value.parse().ok()),
                networks: hop["asn"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .collect(),
                operator: None,
            };
            (
                place,
                hop["stats"]["avg"]
                    .as_f64()
                    .filter(|value| value.is_finite() && *value > 0.0),
            )
        })
        .unzip();
    if hops.iter().all(|hop| hop.address.is_none()) {
        return Entry::unknown(
            label,
            "公共探针没有返回结果，请稍后重试",
            "return_unavailable",
        )
        .with_english_detail("The public probe returned no result; try again later");
    }
    let mut networks: Vec<u64> = Vec::new();
    for network in hops.iter().filter_map(|hop| hop.networks.first()) {
        if networks.last() != Some(network) {
            networks.push(*network);
        }
    }
    // Silence at the destination tells us nothing about the remaining distance.
    let delay = delays.into_iter().rev().flatten().next();
    let other = exit
        .network
        .is_none_or(|network| result["probe"]["asn"].as_u64() != Some(network));
    let detail = |language: Language| {
        let mut parts = vec![backbones(&hops, language).unwrap_or_else(|| {
            language
                .text("未识别到国内骨干网", "No Chinese backbone recognized")
                .into()
        })];
        if let Some(delay) = delay {
            parts.push(format!(
                "{} {delay:.0} ms",
                language.text("最后一个响应点约", "last responding hop about")
            ));
        }
        if !networks.is_empty() {
            parts.push(format!(
                "{} {}",
                language.text("途经", "via"),
                networks
                    .iter()
                    .map(|network| format!("AS{network}"))
                    .collect::<Vec<_>>()
                    .join(" → ")
            ));
        }
        if other {
            parts.push(
                language
                    .text(
                        "未确认探针与出口属于同一网络，参考价值较低",
                        "the probe may be on a different network, so this is less reliable",
                    )
                    .into(),
            );
        }
        parts.join(" · ")
    };
    Entry::ok(label, detail(Language::SimplifiedChinese))
        .with_english_detail(detail(Language::English))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(hops: Value) -> Value {
        json!({"status":"finished","results":[{"probe":{"asn":64500,"country":"DE"},"result":{"hops":hops}}]})
    }

    fn hop(address: &str, networks: &[u64], delay: f64) -> Value {
        json!({"resolvedAddress":address,"asn":networks,"stats":{"avg":delay}})
    }

    fn origin() -> Exit {
        exit(&json!({"ip":"203.0.113.9","country":"DE","org":"AS64500 Example Hosting"})).unwrap()
    }

    #[test]
    fn exit_records_from_both_services_name_the_network() {
        let first = origin();
        assert_eq!(
            (first.network, first.owner.as_str()),
            (Some(64500), "Example Hosting")
        );
        let second = exit(&json!({
            "ip":"203.0.113.9","country":"Germany","country_code":"DE",
            "connection":{"asn":64500,"org":"Example Hosting"}
        }))
        .unwrap();
        assert_eq!(
            (second.country.as_str(), second.network),
            ("DE", Some(64500))
        );
        assert!(exit(&json!({"success":false,"message":"quota"})).is_none());
    }

    #[test]
    fn backbones_are_named_in_order_and_cn2_types_stay_a_guess() {
        let path = |addresses: &[(&str, u64)]| {
            let hops: Vec<_> = addresses
                .iter()
                .map(|(address, network)| Hop {
                    address: address.parse().ok(),
                    networks: (*network != 0).then_some(*network).into_iter().collect(),
                    operator: None,
                })
                .collect();
            backbones(&hops, Language::SimplifiedChinese)
        };
        assert_eq!(
            path(&[("192.0.2.1", 4134), ("59.43.1.1", 0), ("59.43.2.2", 0)]).unwrap(),
            "电信 CN2（AS4809），疑似 CN2 GIA"
        );
        assert_eq!(
            path(&[("202.97.1.1", 4134), ("59.43.1.1", 0)]).unwrap(),
            "电信 163（AS4134） → 电信 CN2（AS4809），疑似 CN2 GT"
        );
        assert_eq!(path(&[("192.0.2.1", 0)]), None);
        // Seen between Chinese probes and Oracle Cloud.
        assert_eq!(
            path(&[
                ("61.137.3.137", 4134),
                ("81.173.22.70", 4134),
                ("140.91.198.167", 31898)
            ])
            .unwrap(),
            "电信 163（AS4134）"
        );
        // The routers of CTGNet are missing from the network database.
        assert_eq!(
            path(&[
                ("192.0.2.1", 4134),
                ("69.194.166.249", 0),
                ("183.91.36.34", 0)
            ])
            .unwrap(),
            "电信国际 CTGNet（AS23764）"
        );
        // A campus network can go abroad without touching the three carriers.
        assert_eq!(
            path(&[
                ("10.0.0.1", 0),
                ("202.112.0.1", 4538),
                ("101.4.0.1", 4538),
                ("198.51.100.1", 2914)
            ])
            .unwrap(),
            "教育网 CERNET（AS4538）"
        );
        assert_eq!(
            path(&[("202.112.0.1", 4538), ("61.137.3.137", 4134)]).unwrap(),
            "教育网 CERNET（AS4538） → 电信 163（AS4134）"
        );
        assert_eq!(path(&[("69.194.0.1", 4213), ("203.22.180.1", 0)]), None);
        assert_eq!(Carrier::find(None, &[9929]), Some(Carrier::UnicomPremium));
        assert_eq!(
            Carrier::find("223.120.1.1".parse().ok(), &[58807]),
            Some(Carrier::MobilePremium)
        );
    }

    #[test]
    fn an_unnamed_backbone_still_says_what_is_known() {
        let target: IpAddr = "203.0.113.42".parse().unwrap();
        let hop = |address: &str, operator| Hop {
            address: address.parse().ok(),
            operator,
            ..Hop::default()
        };
        let chinese = Language::SimplifiedChinese;
        let provincial = [
            hop("192.168.1.1", None),
            hop("198.51.100.1", Some(Operator::Mobile)),
            hop("198.51.100.2", Some(Operator::Mobile)),
        ];
        assert_eq!(
            operator(&provincial, chinese).unwrap(),
            "移动，未确认具体骨干网"
        );
        assert_eq!(
            operator(&[hop("203.215.237.154", None)], chinese).unwrap(),
            "电信，未确认具体骨干网"
        );
        let silent = [
            hop("192.168.1.1", None),
            hop("100.64.0.1", None),
            hop("*", None),
            hop("203.0.113.42", None),
        ];
        assert_eq!(operator(&silent, chinese), None);
        assert_eq!(
            unrecognized(&silent, target, chinese),
            "途中路由器没有回应，无法判断线路"
        );
        assert_eq!(
            unrecognized(&[hop("198.51.100.1", None)], target, chinese),
            "回应的路由器都不属于国内骨干网"
        );
    }

    #[test]
    fn a_second_trace_adds_the_routers_that_were_silent() {
        let mut hops = process::hops(" 1  192.0.2.1  1 ms\n 2  * * *\n 3  * * *\n", 20);
        merge(
            &mut hops,
            process::hops(
                " 1  192.0.2.9  1 ms\n 2  202.97.1.1  5 ms\n 3  * * *\n 4  203.0.113.42  9 ms\n",
                20,
            ),
        );
        let shown: Vec<_> = hops
            .iter()
            .map(|hop| (hop.number, hop.addresses.last().map(IpAddr::to_string)))
            .collect();
        let address = |value: &str| Some(value.to_owned());
        assert_eq!(
            shown,
            [
                (1, address("192.0.2.9")),
                (2, address("202.97.1.1")),
                (3, None),
                (4, address("203.0.113.42"))
            ]
        );
    }

    #[test]
    fn a_return_path_lists_networks_delay_and_a_substitute_probe() {
        let target = "219.141.140.10";
        let hops = json!([
            {"resolvedAddress":null,"asn":[],"stats":{"avg":0}},
            hop("192.0.2.1", &[64500], 1.0),
            hop("59.43.1.1", &[], 150.0),
            hop("202.97.1.1", &[4134], 160.0),
            hop(target, &[4847], 168.4),
        ]);
        let entry = return_entry("回程 · 电信", &origin(), &record(hops.clone()));
        assert_eq!(entry.code, "ok");
        assert_eq!(
            entry.detail,
            "电信 CN2（AS4809） → 电信 163（AS4134），疑似 CN2 GT · 最后一个响应点约 168 ms · 途经 AS64500 → AS4134 → AS4847"
        );
        let other = Exit {
            network: Some(64501),
            ..origin()
        };
        assert!(
            return_entry("回程 · 电信", &other, &record(hops))
                .line_in(Language::English)
                .ends_with("so this is less reliable")
        );
        assert_eq!(
            return_entry("回程 · 电信", &origin(), &record(json!([]))).code,
            "return_unavailable"
        );
    }

    #[test]
    fn the_interface_names_the_backbones_before_the_details() {
        let hops = json!([
            hop("59.43.1.1", &[], 150.0),
            hop("202.97.1.1", &[4134], 160.0)
        ]);
        let entry = return_entry("回程 · 电信", &origin(), &record(hops));
        let row = entry.row_in(Language::SimplifiedChinese);
        assert_eq!(row.kind, RowKind::Headline);
        assert_eq!(row.label, "回程 · 电信");
        assert_eq!(
            row.value,
            "电信 CN2（AS4809） → 电信 163（AS4134），疑似 CN2 GT"
        );
        assert_eq!(row.note, "最后一个响应点约 160 ms · 途经 AS4134");
        let row = entry.row_in(Language::English);
        assert_eq!(
            row.value,
            "Telecom CN2 (AS4809) → Telecom 163 (AS4134), possibly CN2 GT"
        );
        let row = Entry::ok("去程线路", "电信 163（AS4134）；已到达节点入口")
            .row_in(Language::SimplifiedChinese);
        assert_eq!(
            (row.value.as_str(), row.note.as_str()),
            ("电信 163（AS4134）", "已到达节点入口")
        );
        let missing = Entry::unknown("去程线路", "未取得节点入口地址", "route_entry_unknown")
            .row_in(Language::SimplifiedChinese);
        assert_eq!(missing.kind, RowKind::Line);
        let section = Entry::section("去程：本机到节点入口");
        let row = section.row_in(Language::SimplifiedChinese);
        assert_eq!(
            (row.label.as_str(), row.note.as_str()),
            ("去程", "本机到节点入口")
        );
        let row = section.row_in(Language::English);
        assert_eq!(
            (row.label.as_str(), row.note.as_str()),
            ("Outgoing", "this device to the node entry")
        );
    }

    #[test]
    fn the_entry_address_never_appears_in_the_outgoing_path() {
        let target: IpAddr = "203.0.113.42".parse().unwrap();
        let hops = process::hops(" 1  192.0.2.1  1 ms\n 2  *\n 3  203.0.113.42  9 ms\n", 20);
        let entries: Vec<_> = hops
            .iter()
            .filter_map(|hop| hop_entry(hop, target, &Hop::default()))
            .collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].detail, "节点入口 9 ms");
        assert_eq!(
            entries[1].line_in(Language::English),
            "Hop 3 · Node entry 9 ms"
        );
        let near = process::hop(" 4  203.0.113.42  9 ms", 20).unwrap();
        let entry = hop_entry(&near, "203.0.113.4".parse().unwrap(), &Hop::default()).unwrap();
        assert_eq!(entry.detail, "203.0.113.42 9 ms");
    }
}
