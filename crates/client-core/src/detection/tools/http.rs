use super::*;
use reqwest::{Client, Url};

pub(super) fn client(
    context: &Environment,
    seconds: u64,
    redirect: reqwest::redirect::Policy,
) -> Result<Client> {
    Ok(crate::network::client_builder()
        .no_proxy()
        .proxy(reqwest::Proxy::all(format!(
            "http://127.0.0.1:{}",
            proxy_port(context)?
        ))?)
        .connect_timeout(Duration::from_secs(seconds.min(5)))
        .timeout(Duration::from_secs(seconds))
        .redirect(redirect)
        .build()?)
}

pub(super) async fn dns(
    url: &Url,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    let host = url
        .host_str()
        .context("目标缺少域名")?
        .trim_matches(['[', ']']);
    if let Ok(address) = host.parse::<std::net::IpAddr>() {
        if matches!(options.record_type.as_str(), "ADDR" | "PTR") {
            let name = reverse_name(address);
            report.push(Entry::unknown(
                "反向查询",
                format!("{address} · {name}"),
                "information",
            ));
            report.extend(dns_records(&name, context, "PTR").await?);
        } else {
            report.push(
                Entry::unknown(
                    "DNS",
                    "目标是 IP 地址，只能反查域名，请选择 ADDR 或 PTR",
                    "literal_ip",
                )
                .with_english_detail(
                    "Target is an IP address; select ADDR or PTR for a reverse lookup",
                ),
            );
        }
        return Ok(());
    }
    let system = async {
        if context.protected {
            return Entry::unknown(
                "系统 DNS",
                "保护开启或状态未知，未单独查询系统解析器",
                "protection_restricted",
            );
        }
        match crate::probe::dns(host.to_owned()).await {
            Ok(addresses) => Entry::ok(
                "系统 DNS",
                addresses
                    .into_iter()
                    .take(16)
                    .collect::<Vec<_>>()
                    .join("、"),
            ),
            Err(_) => Entry::error("系统 DNS", "系统解析失败或超时", "dns_failed"),
        }
    };
    let core = async {
        if options.record_type != "ADDR" {
            return match dns_records(host, context, &options.record_type).await {
                Ok(entries) => entries,
                Err(error) => vec![error::entry("内核 DNS", &error)],
            };
        }
        vec![match resolve(url, context).await {
            Ok(addresses) => Entry::ok(
                "内核 DNS",
                addresses
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("、"),
            ),
            Err(error) => error::entry("内核 DNS", &error),
        }]
    };
    let (system, core) = tokio::join!(system, core);
    report.push(system);
    report.extend(core);
    report.push(Entry::unknown(
        "解析方式",
        "内核查询返回真实上游地址；两种解析结果不同不单独视为故障",
        "information",
    ));
    Ok(())
}

pub(super) fn reverse_name(address: std::net::IpAddr) -> String {
    match address {
        std::net::IpAddr::V4(address) => {
            let [a, b, c, d] = address.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa")
        }
        std::net::IpAddr::V6(address) => {
            let mut name = String::with_capacity(72);
            for byte in address.octets().into_iter().rev() {
                name.push_str(&format!("{:x}.{:x}.", byte & 15, byte >> 4));
            }
            name + "ip6.arpa"
        }
    }
}

fn dns_status(status: u64) -> (&'static str, &'static str) {
    match status {
        1 => ("查询格式错误", "malformed query"),
        2 => ("DNS 服务器处理失败", "server failure"),
        3 => ("域名不存在", "domain does not exist"),
        4 => ("服务器不支持此查询", "query not supported"),
        5 => ("DNS 服务器拒绝查询", "query refused"),
        _ => ("查询失败", "query failed"),
    }
}

fn dns_type(number: u64) -> Option<&'static str> {
    Some(match number {
        1 => "A",
        2 => "NS",
        5 => "CNAME",
        6 => "SOA",
        12 => "PTR",
        15 => "MX",
        16 => "TXT",
        28 => "AAAA",
        33 => "SRV",
        39 => "DNAME",
        43 => "DS",
        46 => "RRSIG",
        64 => "SVCB",
        65 => "HTTPS",
        257 => "CAA",
        _ => return None,
    })
}

async fn dns_records(host: &str, context: &Environment, kind: &str) -> Result<Vec<Entry>> {
    let api = context
        .api
        .as_ref()
        .ok_or_else(|| error::failure("controller_unavailable", "内核解析接口不可用"))?;
    let mut url = api.url(&["dns", "query"])?;
    url.query_pairs_mut()
        .append_pair("name", host)
        .append_pair("type", kind);
    let response = api.request(reqwest::Method::GET, url).send().await?;
    let value = controller_json(response, 64 * 1024).await?;
    dns_entries(&value, kind)
}

pub(super) fn dns_entries(value: &serde_json::Value, kind: &str) -> Result<Vec<Entry>> {
    let status = value
        .get("Status")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| error::failure("dns_response_invalid", "DNS 响应缺少状态码"))?;
    if status != 0 {
        let (reason, english) = dns_status(status);
        return Ok(vec![
            Entry::error(
                "内核 DNS",
                format!("{kind} · {reason}（DNS 状态 {status}）"),
                "dns_failed",
            )
            .with_english_detail(format!("{kind} · {english} (DNS status {status})")),
        ]);
    }
    let answers = value.get("Answer").and_then(serde_json::Value::as_array);
    let mut entries = vec![Entry::ok(
        "DNS 响应",
        format!(
            "{kind} · {} 条回答 · AA={} · RA={}",
            answers.map_or(0, Vec::len),
            value
                .get("AA")
                .and_then(serde_json::Value::as_bool)
                .map_or("未提供", |flag| if flag { "是" } else { "否" }),
            value
                .get("RA")
                .and_then(serde_json::Value::as_bool)
                .map_or("未提供", |flag| if flag { "是" } else { "否" })
        ),
    )];
    if let Some(answers) = answers {
        entries.extend(answers.iter().take(16).map(dns_record));
        if answers.len() > 16 {
            entries.push(Entry::unknown(
                "回答上限",
                "仅显示前 16 条记录",
                "output_truncated",
            ));
        }
    }
    if answers.is_none_or(Vec::is_empty) {
        entries.push(Entry::unknown(
            "记录",
            "查询成功，但没有此类型的回答",
            "dns_no_record",
        ));
    }
    Ok(entries)
}

fn dns_record(answer: &serde_json::Value) -> Entry {
    let number = |key| answer.get(key).and_then(serde_json::Value::as_u64);
    let record_type = number("type")
        .map(|value| dns_type(value).map_or_else(|| value.to_string(), |name| name.to_owned()));
    let ttl = number("TTL").map(|value| value.to_string());
    let data = answer
        .get("data")
        .and_then(serde_json::Value::as_str)
        .map(|data| bounded(data, 256));
    let detail = |language: Language| {
        let unavailable = language.text("未提供", "unavailable");
        format!(
            "{} {} · TTL {} s · {}",
            language.text("类型", "Type"),
            record_type.as_deref().unwrap_or(unavailable),
            ttl.as_deref().unwrap_or(unavailable),
            data.as_deref().unwrap_or(unavailable),
        )
    };
    Entry::ok("记录", detail(Language::SimplifiedChinese))
        .with_english_detail(detail(Language::English))
}

pub(super) async fn controller_json(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<serde_json::Value> {
    if !response.status().is_success() {
        return Err(error::failure(
            "controller_query_failed",
            "内核未支持此查询或拒绝请求",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err(error::failure(
                "controller_response_limit",
                "控制接口响应超过本次上限",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| error::failure("controller_response_invalid", "控制接口响应格式无效"))
}

pub(super) fn header_entry(name: &str, value: &reqwest::header::HeaderValue) -> Entry {
    if name == "content-security-policy" {
        return Entry::ok(name, "已设置（策略正文已隐藏）")
            .with_english_detail("Set; policy content hidden");
    }
    match value.to_str() {
        Ok(value) => Entry::ok(name, bounded(value, 256)),
        Err(_) => Entry::ok(name, "无法显示").with_english_detail("Cannot display value"),
    }
}

pub(super) async fn inspect(
    url: &Url,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    let start = Instant::now();
    let mut response = client(context, options.seconds, reqwest::redirect::Policy::none())?
        .request(
            reqwest::Method::from_bytes(options.method.as_bytes())?,
            url.clone(),
        )
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;
    if probe::unreachable(&response) {
        return Err(transport::disconnected());
    }
    report.push(Entry::ok(
        "网站响应",
        format!(
            "{} · HTTP {} · {:?} · {} ms",
            options.method,
            response.status().as_u16(),
            response.version(),
            start.elapsed().as_millis()
        ),
    ));
    report.push(Entry::unknown(
        "业务状态",
        if response.status().is_client_error() || response.status().is_server_error() {
            "已收到 HTTP 错误响应；传输连通不代表业务可用"
        } else {
            "已收到响应；业务是否可用还取决于目标服务"
        },
        "information",
    ));
    for name in [
        "content-type",
        "content-length",
        "content-encoding",
        "cache-control",
        "allow",
        "strict-transport-security",
        "content-security-policy",
        "x-content-type-options",
        "referrer-policy",
    ] {
        if let Some(value) = response.headers().get(name) {
            report.push(header_entry(name, value));
        }
    }
    if response.status().is_redirection() {
        let destination = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| response.url().join(value).ok())
            .map(|url| url.origin().ascii_serialization());
        report.push(match destination {
            Some(origin) => Entry::unknown(
                "重定向",
                format!("跳转到 {origin}，未继续访问"),
                "information",
            )
            .with_english_detail(format!("Redirects to {origin}; not followed")),
            None => Entry::unknown("重定向", "没有可用的跳转地址", "information")
                .with_english_detail("No usable redirect address"),
        });
    }
    if options.method != "HEAD" {
        let mut size = 0usize;
        while size < 4096 {
            match response.chunk().await {
                Ok(Some(chunk)) => size += chunk.len().min(4096 - size),
                Ok(None) => break,
                Err(error) => {
                    report.push(error::entry("响应正文", &error.into()));
                    break;
                }
            }
        }
        report.push(Entry::unknown(
            "响应正文",
            format!("接收 {size} B（最多 4096 B），已丢弃"),
            if size == 4096 {
                "byte_limit"
            } else {
                "information"
            },
        ));
    }
    Ok(())
}

pub(super) async fn stability(
    url: &Url,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    let client = client(context, options.seconds, reqwest::redirect::Policy::none())?;
    let mut first = None;
    let mut delays = Vec::with_capacity(usize::from(options.count));
    let mut received = 0;
    let mut failed = 0;
    let mut statuses = std::collections::BTreeMap::<u16, usize>::new();
    for index in 0..options.count {
        let start = Instant::now();
        match client.get(url.clone()).send().await {
            Ok(response) if probe::unreachable(&response) => {
                failed += 1;
                report.push(error::entry(
                    &format!("请求 {}", index + 1),
                    &transport::disconnected(),
                ));
            }
            Ok(response) => {
                let millis = start.elapsed().as_millis();
                received += 1;
                if index == 0 {
                    first = Some(millis);
                } else {
                    delays.push(millis);
                }
                *statuses.entry(response.status().as_u16()).or_default() += 1;
                report.push(Entry::ok(
                    &format!("请求 {}", index + 1),
                    format!("HTTP {} · {millis} ms", response.status().as_u16()),
                ));
            }
            Err(error) => {
                failed += 1;
                report.push(error::entry(&format!("请求 {}", index + 1), &error.into()));
            }
        }
        if index + 1 < options.count {
            tokio::time::sleep(Duration::from_millis(options.interval_ms)).await;
        }
    }
    report.entries.insert(
        0,
        Entry::new(
            "请求结果",
            format!(
                "收到响应 {received} / {} · 传输失败 {failed}；HTTP 业务状态另列",
                options.count
            ),
            Some(failed == 0),
            if failed == 0 { "ok" } else { "http_failed" },
        ),
    );
    report.push(Entry::unknown(
        "HTTP 状态分布",
        if statuses.is_empty() {
            "未收到 HTTP 响应".into()
        } else {
            statuses
                .iter()
                .map(|(status, count)| format!("{status} × {count}"))
                .collect::<Vec<_>>()
                .join(" · ")
        },
        "information",
    ));
    if let Some(first) = first {
        report.push(
            Entry::ok("首次请求", format!("{first} ms，含建立连接"))
                .with_english_detail(format!("{first} ms, including connection setup")),
        );
    }
    if let Some((minimum, average, maximum, jitter)) = distribution(&delays) {
        report.push(
            Entry::ok(
                "后续请求耗时",
                format!("最低 {minimum} · 平均 {average} · 最高 {maximum} ms · 抖动 {jitter} ms"),
            )
            .with_english_detail(format!(
                "Min {minimum} · Average {average} · Max {maximum} ms · Jitter {jitter} ms"
            )),
        );
    }
    Ok(())
}

/// Jitter is the mean difference between neighbouring samples in request order.
pub(super) fn distribution(delays: &[u128]) -> Option<(u128, u128, u128, u128)> {
    let count = delays.len() as u128;
    let minimum = *delays.iter().min()?;
    let maximum = *delays.iter().max()?;
    let average = delays.iter().sum::<u128>() / count;
    let jitter = delays
        .windows(2)
        .map(|pair| pair[0].abs_diff(pair[1]))
        .sum::<u128>()
        / (count - 1).max(1);
    Some((minimum, average, maximum, jitter))
}

const CLOUDFLARE_REQUEST: u64 = 50 * MEGABYTE;

/// Cloudflare rejects one large request, so a bigger sample is fetched in parts.
fn next_part(url: &Url, remaining: u64) -> Option<Url> {
    (url.host_str() == Some("speed.cloudflare.com") && url.path() == "/__down").then(|| {
        let mut url = url.clone();
        url.set_query(Some(&format!(
            "bytes={}",
            remaining.min(CLOUDFLARE_REQUEST)
        )));
        url
    })
}

pub(super) fn size(bytes: u64) -> String {
    let value = bytes as f64;
    let (value, unit) = match bytes {
        0..1000 => return format!("{bytes} B"),
        1000..1_000_000 => (value / 1e3, "KB"),
        1_000_000..1_000_000_000 => (value / 1e6, "MB"),
        _ => (value / 1e9, "GB"),
    };
    let text = format!("{value:.1}");
    format!("{} {unit}", text.strip_suffix(".0").unwrap_or(&text))
}

pub(super) async fn download(
    url: &Url,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    let client = client(
        context,
        options.seconds * 2,
        reqwest::redirect::Policy::limited(5),
    )?;
    let limit = Duration::from_secs(options.seconds);
    let start = Instant::now();
    let first = next_part(url, options.max_bytes).unwrap_or_else(|| url.clone());
    let mut response = tokio::time::timeout(limit, client.get(first).send())
        .await
        .map_err(|_| error::failure("connection_timeout", "下载服务器未在时限内响应"))?
        .map_err(reqwest::Error::without_url)?;
    let waiting = start.elapsed().as_millis();
    let source = response.url().origin().ascii_serialization();
    if probe::unreachable(&response) {
        return Err(transport::disconnected());
    }
    if !response.status().is_success() {
        let status = response.status().as_u16();
        report.push(
            Entry::error(
                "网站响应",
                format!("{source} 返回 HTTP {status}，没有可下载的内容，请换一个地址"),
                "download_http_status",
            )
            .with_english_detail(format!(
                "{source} returned HTTP {status} with nothing to download; try another address"
            )),
        );
        return Ok(());
    }
    let mut observer = crate::update::RouteObserver::new(&response, context.api.clone());
    let transfer = Instant::now();
    let deadline = tokio::time::Instant::from_std(transfer) + limit;
    let mut bytes = 0u64;
    let mut part_start = 0;
    let mut reported = Instant::now();
    let reason = loop {
        if bytes >= options.max_bytes {
            break "byte_limit";
        }
        match tokio::time::timeout_at(deadline, response.chunk()).await {
            Err(_) => break "time_limit",
            Ok(Ok(Some(chunk))) => {
                bytes += (chunk.len() as u64).min(options.max_bytes - bytes);
                if reported.elapsed() >= Duration::from_millis(500) {
                    reported = Instant::now();
                    let speed = bytes as f64 / transfer.elapsed().as_secs_f64().max(0.001);
                    let detail = format!("{} · {}/s", size(bytes), size(speed as u64));
                    progress::update(
                        Entry::unknown("已接收", detail.clone(), "progress")
                            .with_english_detail(detail),
                    );
                }
            }
            Ok(Ok(None)) if bytes == part_start => break "completed",
            Ok(Ok(None)) => {
                part_start = bytes;
                let Some(part) = next_part(url, options.max_bytes - bytes) else {
                    break "completed";
                };
                match tokio::time::timeout_at(deadline, client.get(part).send()).await {
                    Err(_) => break "time_limit",
                    Ok(Ok(next)) if next.status().is_success() => response = next,
                    Ok(_) => break "source_limited",
                }
            }
            Ok(Err(error)) if error.is_timeout() => break "time_limit",
            Ok(Err(error)) => {
                report.push(error::entry("接收中断", &error.into()));
                break "interrupted";
            }
        }
    };
    let elapsed = transfer.elapsed().as_secs_f64();
    let speed = bytes as f64 / elapsed.max(0.001);
    let mut results = Vec::new();
    if bytes > 0 {
        results.push(
            Entry::ok(
                "下载速度",
                format!("{}/s（{:.1} Mbps）", size(speed as u64), speed * 8.0 / 1e6),
            )
            .with_english_detail(format!(
                "{}/s ({:.1} Mbps)",
                size(speed as u64),
                speed * 8.0 / 1e6
            )),
        );
    }
    let (received, maximum) = (size(bytes), size(options.max_bytes));
    results.push(
        Entry::new(
            "已接收",
            format!("{received} / 上限 {maximum} · 用时 {elapsed:.1} 秒"),
            Some(bytes > 0 && reason != "interrupted"),
            if bytes == 0 { "empty_response" } else { "ok" },
        )
        .with_english_detail(format!("{received} / {maximum} limit in {elapsed:.1} s")),
    );
    results.push(
        Entry::ok("建连与首次响应", format!("{waiting} ms，不计入下载速度"))
            .with_english_detail(format!("{waiting} ms, not included in the speed")),
    );
    results.push(match observer.observation().await {
        Some(route) => from_check(
            "实际线路",
            probe::route_check(&route.chain, &route.rule, &route.rule_payload),
        ),
        None => Entry::unknown("实际线路", "未捕获到此请求的连接记录", "not_observed"),
    });
    results.append(&mut report.entries);
    report.entries = results;
    report.push(Entry::ok("下载来源", source));
    report.push(Entry::unknown(
        "结束原因",
        match reason {
            "byte_limit" => "达到流量上限",
            "time_limit" => "达到时间上限",
            "completed" => "目标响应结束",
            "source_limited" => "下载服务器停止提供数据",
            _ => "连接中断",
        },
        reason,
    ));
    report.push(if bytes < MEGABYTE {
        Entry::unknown(
            "说明",
            "接收的数据不足 1 MB，速度没有参考价值，请换用更大的文件",
            "information",
        )
        .with_english_detail("Less than 1 MB received; use a larger file for a meaningful speed")
    } else {
        Entry::unknown(
            "说明",
            "单连接测速，内容即时丢弃，结果也受下载服务器影响",
            "information",
        )
        .with_english_detail(
            "Single connection; content is discarded, and the server also affects the result",
        )
    });
    Ok(())
}
