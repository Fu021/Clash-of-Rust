use super::*;
use anyhow::Context;
use clash_client_core::{
    api::{Api, Connection},
    connection, ip_check, proxy_order,
};
use clash_client_runtime::claude_check;
use std::{
    collections::{BTreeMap, VecDeque},
    hash::{Hash, Hasher},
    time::Instant,
};
mod catalog;
mod picker;

pub(super) async fn execute(args: &Args) -> Result<()> {
    match args.path.as_str() {
        "node list" | "node select" | "node test" => nodes(args).await,
        "connection list" | "connection show" | "connection close" => connections(args).await,
        "logs" | "logs clear" | "logs export" => logs(args).await,
        "diagnose" | "dns" => diagnose(args).await,
        "network check" => {
            let mut report = network_check(args, &args.positional[0]).await?;
            if !output::writes_json(args) {
                report.localize_route_for_display(args.language());
            }
            output::emit(args, serde_json::to_value(report)?)
        }
        "network explain" | "network rule" => {
            bail!("{}", args.language().text(
                "此独立工具已移除；请用 cor network check URL 查看真实命中规则与出口",
                "This tool has been removed; use cor network check URL to inspect the matched rule and exit",
            ))
        }
        "network config-diff" => {
            bail!("{}", args.language().text(
                "配置差异摘要已移除；请用 cor config get、cor config check 或 cor config effective 检查配置",
                "The configuration diff was removed; use cor config get, cor config check or cor config effective",
            ))
        }
        "network traffic" => {
            bail!("{}", args.language().text(
                "流量汇总已移除；请用 cor connection list 查看当前连接",
                "Traffic summary was removed; use cor connection list to inspect current connections",
            ))
        }
        "network performance" => {
            bail!(
                "{}",
                args.language().text(
                    "内核指标摘要已移除；请用 cor status 或 cor diagnose 查看状态与诊断",
                    "The core metrics summary was removed; use cor status or cor diagnose",
                )
            )
        }
        "network node" => {
            bail!(
                "{}",
                args.language().text(
                    "节点信息已移至代理页详情；命令行请用 cor node list 查看节点",
                    "Node information moved to proxy details; use cor node list",
                )
            )
        }
        path if path.starts_with("network ") => {
            use clash_client_core::network_tools::Tool;
            let tool = Tool::parse(path.trim_start_matches("network "))?;
            let options = network_options(args);
            let mut report = network_tool(
                args,
                tool,
                args.positional.first().map_or("", String::as_str),
                options,
                None,
            )
            .await?;
            if !output::writes_json(args) {
                report.localize_route_for_display(args.language());
            }
            let failed = matches!(report.status, "failed" | "unavailable");
            output::emit(args, serde_json::to_value(report)?)?;
            ensure!(
                !failed,
                "{}",
                args.language().text(
                    "网络检查未完成；请查看逐项结果或保存 --output 报告",
                    "Network check did not complete; inspect the results or save a report with --output",
                )
            );
            Ok(())
        }
        "ip-check" | "ip-check list" => ip(args).await,
        _ => claude(args).await,
    }
}

fn network_options(args: &Args) -> clash_client_core::network_tools::Options {
    use clash_client_core::network_tools::Options;
    let defaults = Options::default();
    let parse = || -> Result<Options> {
        Ok(Options {
            count: args.get("count").map_or(Ok(defaults.count), str::parse)?,
            interval_ms: args
                .get("interval-ms")
                .map_or(Ok(defaults.interval_ms), str::parse)?,
            seconds: args
                .get("seconds")
                .map_or(Ok(defaults.seconds), str::parse)?,
            max_bytes: args
                .get("max-bytes")
                .map_or(Ok(defaults.max_bytes), str::parse)?,
            max_hops: args
                .get("max-hops")
                .map_or(Ok(defaults.max_hops), str::parse)?,
            record_type: args.get("type").unwrap_or("ADDR").to_ascii_uppercase(),
            method: args.get("method").unwrap_or("HEAD").to_ascii_uppercase(),
        })
    };
    parse().unwrap_or(Options {
        count: 0,
        ..defaults
    })
}

pub(crate) async fn network_tool(
    args: &Args,
    tool: clash_client_core::network_tools::Tool,
    target: &str,
    options: clash_client_core::network_tools::Options,
    updates: Option<tokio::sync::mpsc::UnboundedSender<clash_client_core::network_tools::Entry>>,
) -> Result<clash_client_core::network_tools::Report> {
    if options.validate().is_err() {
        return clash_client_core::network_tools::run(
            tool,
            target,
            clash_client_core::network_tools::Environment {
                port: None,
                api: None,
                protected: true,
                udp_enabled: false,
                tun: false,
                networks: None,
            },
            options,
        )
        .await;
    }
    let poll = super::current_snapshot(args, Scope::Other, false).await?;
    let environment = match poll {
        Some(poll) => clash_client_core::network_tools::Environment {
            port: poll.meta.running.then_some(poll.meta.settings.mixed_port),
            api: poll
                .meta
                .running
                .then(|| Api::new(&poll.meta.settings))
                .transpose()?,
            protected: poll.meta.settings.claude_protection.is_some(),
            udp_enabled: poll.meta.settings.udp,
            tun: poll.meta.settings.proxy_mode == clash_client_core::model::ProxyMode::Tun,
            networks: Some(crate::backend::store(args)?.networks()),
        },
        None => clash_client_core::network_tools::Environment {
            port: None,
            api: None,
            protected: true,
            udp_enabled: false,
            tun: false,
            networks: None,
        },
    };
    match updates {
        Some(updates) => {
            clash_client_core::network_tools::run_streaming(
                tool,
                target,
                environment,
                options,
                updates,
            )
            .await
        }
        None => clash_client_core::network_tools::run(tool, target, environment, options).await,
    }
}

pub(crate) async fn network_check(
    args: &Args,
    target: &str,
) -> Result<clash_client_core::probe::NetworkReport> {
    let poll = super::current_snapshot(args, Scope::Other, false).await?;
    let (port, api, protected) = match poll {
        Some(poll) => {
            let port = poll.meta.running.then_some(poll.meta.settings.mixed_port);
            let api = if port.is_some() {
                Some(Api::new(&poll.meta.settings)?)
            } else {
                None
            };
            (port, api, poll.meta.settings.claude_protection.is_some())
        }
        None => (None, None, true),
    };
    clash_client_core::probe::diagnose(target, port, api, protected).await
}

async fn nodes(args: &Args) -> Result<()> {
    if args.path == "node select" {
        return select_node(args).await;
    }
    if args.path == "node test" {
        let count = usize::from(!args.positional.is_empty())
            + usize::from(args.flag("all"))
            + usize::from(args.get("group").is_some());
        ensure!(
            count == 1,
            "{}",
            args.language().text(
                "请选择 NODE、--group GROUP 或 --all 中的一项",
                "Choose one of NODE, --group GROUP or --all",
            )
        );
        let meta = backend::meta(args).await?;
        ensure!(
            meta.running || meta.settings.claude_protection.is_none(),
            "{}",
            args.language().text(
                "Claude 保护期间测速不会启动内核；请先执行 cor start",
                "Speed tests will not start the core while Claude protection is enabled; run cor start first",
            )
        );
        backend::live(args).await?;
        let value: Value = backend::request(
            args,
            Command::Delay {
                name: args
                    .get("group")
                    .map(str::to_owned)
                    .or_else(|| args.positional.first().cloned()),
                group: args.get("group").is_some(),
            },
        )
        .await?;
        return output::emit(args, value);
    }
    let poll = super::current_snapshot(args, Scope::Proxies, false).await?;
    let offline = poll.as_ref().is_none_or(|poll| !poll.meta.running);
    let proxies = if offline {
        catalog::saved(&clash_client_runtime::config::Store {
            root: backend::data_root(args)?,
        })?
    } else {
        poll.context(
            args.language()
                .text("后台状态已丢失", "Backend status is unavailable"),
        )?
        .snapshot
        .proxies
    };
    let filter = args.get("filter").unwrap_or("").to_lowercase();
    let sort = match args.get("sort").unwrap_or("name") {
        "name" => proxy_order::NodeSort::Name,
        "original" => proxy_order::NodeSort::Original,
        "latency" => {
            if args.flag("reverse") {
                proxy_order::NodeSort::LatencyDescending
            } else {
                proxy_order::NodeSort::LatencyAscending
            }
        }
        _ => bail!(
            "{}",
            args.language().text(
                "节点排序支持 name、latency、original",
                "Node sort supports name, latency or original"
            )
        ),
    };
    let names: Vec<_> = if let Some(group) = args.positional.first() {
        proxies
            .proxies
            .get(group.as_str())
            .context(
                args.language()
                    .text("未找到策略组", "Policy group not found"),
            )?
            .all
            .clone()
    } else {
        proxies.proxies.keys().cloned().collect()
    };
    let selected = args
        .positional
        .first()
        .and_then(|name| proxies.proxies.get(name.as_str()))
        .map(|p| &p.now);
    let latency_of = |name: &str| {
        proxy_order::entry_delay(name, &proxies, |entry| {
            proxies.proxies.get(entry).and_then(|p| p.delay)
        })
    };
    let mut indices = proxy_order::sorted_indices(&names, sort, latency_of, |name| {
        name.to_lowercase().contains(&filter)
    });
    if matches!(
        sort,
        proxy_order::NodeSort::Name | proxy_order::NodeSort::Original
    ) && args.flag("reverse")
    {
        indices.reverse();
    }
    let rows=indices.into_iter().map(|i|{
        let name=&names[i]; let proxy=proxies.proxies.get(name.as_str());
        json!({"name":name,"type":proxy.map(|p|&p.kind),"selected":selected==Some(name),"now":proxy.map(|p|&p.now),"latency_ms":latency_of(name.as_str()),"members":proxy.map_or(0,|p|p.all.len())})
    }).collect();
    let mut page = output::page(args, rows)?;
    page["offline"] = json!(offline);
    page["source"] = json!(if offline { "saved_profile" } else { "core" });
    output::emit(args, page)
}

async fn select_node(args: &Args) -> Result<()> {
    if args.positional.len() < 2 {
        use std::io::IsTerminal;
        picker::require_terminal(
            std::io::stdin().is_terminal(),
            args.flag("json") || args.flag("jsonl") || args.get("output").is_some(),
            args.language(),
        )?;
    } else {
        let meta = backend::meta(args).await?;
        ensure!(
            meta.settings.claude_protection.is_none(),
            "{}",
            args.language().text(
                "Claude 保护期间不能切换节点",
                "Nodes cannot be changed while Claude protection is enabled"
            )
        );
        backend::live(args).await?;
    }
    let poll = super::current_snapshot(args, Scope::Proxies, false)
        .await?
        .context(args.language().text(
            "后台未运行；请先执行 cor start，再选择节点",
            "The backend is not running; run cor start before selecting a node",
        ))?;
    ensure!(
        poll.meta.settings.claude_protection.is_none(),
        "{}",
        args.language().text(
            "Claude 保护期间不能切换节点",
            "Nodes cannot be changed while Claude protection is enabled"
        )
    );
    ensure!(
        poll.meta.running,
        "{}",
        args.language().text(
            "内核未运行；请先执行 cor start",
            "The core is not running; run cor start first"
        )
    );
    let proxies = poll.snapshot.proxies;
    let group = match args.positional.first() {
        Some(group) => group.clone(),
        None => {
            picker::choose(
                args.language().text("策略组", "Policy group"),
                proxies
                    .proxies
                    .iter()
                    .filter(|(_, proxy)| !proxy.all.is_empty())
                    .map(|(name, _)| name.to_string())
                    .collect(),
                args.language(),
            )
            .await?
        }
    };
    let members = &proxies
        .proxies
        .get(group.as_str())
        .context(
            args.language()
                .text("未找到策略组", "Policy group not found"),
        )?
        .all;
    ensure!(
        !members.is_empty(),
        "{}",
        args.language().text(
            "所选名称不是可切换的策略组",
            "The selected name is not a switchable policy group"
        )
    );
    let node = match args.positional.get(1) {
        Some(node) => node.clone(),
        None => {
            picker::choose(
                args.language().text("节点", "Node"),
                members.iter().map(ToString::to_string).collect(),
                args.language(),
            )
            .await?
        }
    };
    ensure!(
        members.iter().any(|member| member.as_str() == node),
        "{}",
        args.language().text(
            "节点不属于所选策略组",
            "The node does not belong to the selected policy group"
        )
    );
    let _: Value = backend::request(
        args,
        Command::Select {
            group: group.clone(),
            node: node.clone(),
        },
    )
    .await?;
    output::emit(args, json!({"group":group,"selected":node}))
}

fn connection_json(c: &Connection) -> Value {
    json!({"id":c.id,"name":connection::name(c),"host":c.metadata.host,"sniff_host":c.metadata.sniff_host,
        "ip":c.metadata.destination_ip,"port":c.metadata.destination_port,"network":c.metadata.network,
        "rule":c.rule,"rule_payload":c.rule_payload,"chain":c.chains,"upload":c.upload,"download":c.download,
        "upload_rate":c.rates.map(|r|r.upload),"download_rate":c.rates.map(|r|r.download),"start":c.start})
}
async fn sample(args: &Args) -> Result<Vec<Connection>> {
    let poll = super::current_snapshot(args, Scope::Connections, false)
        .await?
        .context(args.language().text(
            "后台已停止；连接查询不会启动内核",
            "The backend is stopped; inspecting connections will not start the core",
        ))?;
    ensure!(
        poll.meta.running,
        "{}",
        args.language().text(
            "内核已停止；连接查询不会重启内核",
            "The core is stopped; inspecting connections will not restart it"
        )
    );
    Ok(poll.snapshot.connections.connections)
}
async fn connections(args: &Args) -> Result<()> {
    let poll = super::current_snapshot(args, Scope::Connections, false).await?;
    let Some(poll) = poll.filter(|poll| poll.meta.running) else {
        ensure!(
            args.path == "connection list" && !args.flag("watch"),
            "{}",
            args.language().text(
                "内核未运行，没有活动连接；请先执行 cor start",
                "The core is not running and there are no active connections; run cor start first"
            )
        );
        let mut page = output::page(args, Vec::new())?;
        page["offline"] = json!(true);
        return output::emit(args, page);
    };
    let meta = poll.meta;
    if args.path == "connection close" {
        ensure!(
            args.flag("all") != !args.positional.is_empty(),
            "{}",
            args.language()
                .text("请选择 ID 或 --all", "Choose ID or --all")
        );
        if args.flag("all") {
            output::confirm(
                args,
                args.language()
                    .text("关闭全部现有连接？", "Close all active connections?"),
            )
            .await?;
        }
        let _: Value = backend::request(
            args,
            Command::Close {
                id: args.positional.first().cloned(),
            },
        )
        .await?;
        return output::emit(args, json!({"closed":true}));
    }
    if args.path == "connection show" {
        let entries = poll.snapshot.connections.connections;
        let c = entries
            .iter()
            .find(|c| c.id.as_ref() == args.positional[0])
            .context(args.language().text(
                "连接已关闭或 ID 不存在",
                "The connection is closed or the ID does not exist",
            ))?;
        let mut row = connection_json(c);
        if c.metadata.destination_ip.is_empty() && !connection::hostname(c).is_empty() {
            match connection::resolve_target(
                &Api::new(&meta.settings)?,
                connection::hostname(c),
                meta.settings.mixed_port,
            )
            .await
            {
                Ok(ip) => {
                    row["ip"] = json!(ip);
                    row["ip_source"] = json!("resolver");
                }
                Err(error) => row["resolution_error"] = json!(format!("{error:#}")),
            }
        }
        return output::emit(args, row);
    }
    let field = match args.get("sort") {
        None | Some("none") => None,
        Some("name") => Some(connection::Field::Name),
        Some("rule") => Some(connection::Field::Rule),
        Some("chain") => Some(connection::Field::Chain),
        Some("upload") => Some(connection::Field::UploadTotal),
        Some("download") => Some(connection::Field::DownloadTotal),
        Some("upload-rate") => Some(connection::Field::UploadRate),
        Some("download-rate") => Some(connection::Field::DownloadRate),
        Some("start") => Some(connection::Field::Start),
        _ => bail!(
            "{}",
            args.language()
                .text("未知连接排序字段", "Unknown connection sort field")
        ),
    };
    let sort = connection::Sort {
        field,
        descending: field.is_some_and(|f| {
            !matches!(
                f,
                connection::Field::Name | connection::Field::Rule | connection::Field::Chain
            )
        }) ^ args.flag("reverse"),
    };
    let filter = args.get("filter").unwrap_or("").to_lowercase();
    let mut previous = poll.snapshot.connections.connections;
    let mut sampled = Instant::now();
    slim(&mut previous);
    loop {
        tokio::time::sleep(args.interval()?).await;
        let mut current = sample(args).await?;
        let now = Instant::now();
        connection::sample_rates(&mut current, &previous, now.duration_since(sampled));
        sampled = now;
        let mut indices: Vec<_> = (0..current.len())
            .filter(|&i| {
                let c = &current[i];
                connection::matches_query(c, &filter) || c.id.contains(&filter)
            })
            .collect();
        indices.sort_by(|&a, &b| sort.compare(&current[a], &current[b]));
        let rows = indices
            .into_iter()
            .map(|i| connection_json(&current[i]))
            .collect();
        output::emit(args, output::page(args, rows)?)?;
        if !args.flag("watch") {
            break;
        }
        slim(&mut current);
        previous = current;
    }
    Ok(())
}
fn slim(connections: &mut [Connection]) {
    for c in connections {
        c.metadata = Default::default();
        c.chains = Vec::new();
        c.rule = Default::default();
        c.rule_payload = Default::default();
        c.rates = None;
    }
}

fn named_log_level(level: &str) -> Option<&'static str> {
    match level {
        "error" | "fatal" | "panic" => Some("error"),
        "warn" | "warning" => Some("warning"),
        "info" | "trace" => Some("info"),
        "debug" => Some("debug"),
        _ => None,
    }
}

fn source_log_level(line: &str) -> Option<&'static str> {
    if let Some((tag, _)) = line.strip_prefix('[').and_then(|line| line.split_once(']')) {
        return named_log_level(tag);
    }
    if line.starts_with('{') {
        let record: Value = serde_json::from_str(line).ok()?;
        return ["type", "level"]
            .into_iter()
            .filter_map(|field| record[field].as_str())
            .find_map(named_log_level);
    }
    if line.starts_with("time=") || line.starts_with("level=") {
        return line
            .split_ascii_whitespace()
            .take_while(|field| !field.starts_with("msg="))
            .filter_map(|field| field.strip_prefix("level="))
            .find_map(|level| named_log_level(level.trim_matches('"')));
    }
    None
}

fn log_level(line: &str) -> &'static str {
    let lower = line.to_lowercase();
    let core = lower.strip_prefix("[内核] ");
    if core.is_some_and(|line| line.starts_with("[客户端] ")) {
        return "info";
    }
    if let Some(level) = source_log_level(core.unwrap_or(&lower)) {
        return level;
    }
    if lower.contains("level=error")
        || lower.contains("\"type\":\"error\"")
        || lower.contains("失败")
    {
        "error"
    } else if lower.contains("level=warn") || lower.contains("\"type\":\"warning\"") {
        "warning"
    } else if lower.contains("level=debug") || lower.contains("\"type\":\"debug\"") {
        "debug"
    } else {
        "info"
    }
}
async fn logs(args: &Args) -> Result<()> {
    if args.path == "logs clear" {
        output::confirm(
            args,
            args.language()
                .text("清空客户端日志？", "Clear the client logs?"),
        )
        .await?;
        let _: Value = backend::request(args, Command::Logs { clear: true }).await?;
        return output::emit(args, json!({"cleared":true}));
    }
    if args.path == "logs export" {
        let path = args.get("output").context(
            args.language()
                .text("请提供 --output FILE", "Pass --output FILE"),
        )?;
        let lines: Vec<String> = backend::request(args, Command::Logs { clear: false }).await?;
        let secret = backend::meta(args).await?.settings.secret;
        clash_client_core::config::atomic_write(
            &backend::absolute(path)?,
            lines.join("\n").replace(&secret, "[密钥]").as_bytes(),
        )?;
        if !args.flag("quiet") {
            eprintln!("{}{path}", args.language().text("已保存：", "Saved: "));
        }
        if lines.iter().any(|line| log_level(line) == "error") {
            crate::diagnostics::failure_hint(Some(args));
        }
        return Ok(());
    }
    let level = args.get("level");
    ensure!(
        level.is_none_or(|v| matches!(v, "debug" | "info" | "warning" | "error" | "silent")),
        "{}",
        args.language().text(
            "日志等级应为 debug/info/warning/error/silent",
            "Log level must be debug/info/warning/error/silent"
        )
    );
    let filter = args.get("filter").unwrap_or("").to_lowercase();
    let limit = args.number("limit", 100, 10_000)?;
    let mut previous: Vec<u64> = Vec::new();
    loop {
        let lines: Vec<String> = backend::request(args, Command::Logs { clear: false }).await?;
        let hashes: Vec<_> = lines
            .iter()
            .map(|line| {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                line.hash(&mut h);
                h.finish()
            })
            .collect();
        // Match the longest surviving suffix; identical consecutive lines retain their multiplicity.
        let overlap = (1..=previous.len().min(hashes.len()))
            .rev()
            .find(|&n| previous[previous.len() - n..] == hashes[..n])
            .unwrap_or(0);
        let start = if previous.is_empty() {
            lines.len().saturating_sub(limit)
        } else {
            overlap
        };
        for line in &lines[start..] {
            let detected = log_level(line);
            let displayed = if output::writes_json(args) {
                std::borrow::Cow::Borrowed(line.as_str())
            } else {
                clash_client_core::runtime::logging::display(line, args.language())
            };
            if level.is_some_and(|level| level != detected)
                || !(line.to_lowercase().contains(&filter)
                    || displayed.to_lowercase().contains(&filter))
            {
                continue;
            }
            output::emit(
                args,
                if args.flag("json") || args.flag("jsonl") {
                    json!({"level":detected,"message":line})
                } else {
                    json!(displayed)
                },
            )?;
            if detected == "error" {
                crate::diagnostics::failure_hint(Some(args));
            }
        }
        previous = hashes;
        if !args.flag("follow") {
            break;
        }
        tokio::time::sleep(args.interval()?).await;
    }
    Ok(())
}

async fn diagnose(args: &Args) -> Result<()> {
    if args.path == "diagnose" {
        crate::diagnostics::validate_output(args)?;
        if args.flag("offline") {
            let (report, routes) = tokio::join!(
                crate::diagnostics::collect(args),
                crate::host_network::diagnose(args)
            );
            let mut report = report?;
            report["offline"] = json!(true);
            report["connection_paths"] = clash_client_core::api::connection_paths(None).await;
            report["outbound_dial_failures"] = clash_client_core::api::dial_attempts(None);
            report["host_routes"] = routes;
            return output::emit(args, report);
        }
    }
    if args.path == "dns" && args.flag("system") {
        return output::emit(
            args,
            json!({"source":"system","answers":clash_client_core::probe::dns(args.positional[0].clone()).await?}),
        );
    }
    if args.path == "dns" {
        let meta = backend::live(args).await?;
        let api = Api::new(&meta.settings)?;
        let answers = api.resolve_domain(&args.positional[0]).await?;
        return output::emit(args, json!({"source":"core/proxy","answers":answers}));
    }
    let host = args.get("host").unwrap_or("github.com");
    let url = args
        .get("url")
        .unwrap_or("https://www.cloudflare.com/cdn-cgi/trace");
    let display = |r: Result<clash_client_core::probe::ProbeResult>| match r {
        Ok(p) => json!({"url":p.url,"status":p.status,"millis":p.millis,"detail":p.detail}),
        Err(e) => json!({"error":format!("{e:#}")}),
    };
    let backend_probes = async {
        let (remote, meta): (_, Meta) =
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                let remote = backend::connect(args, false)
                    .await?
                    .context("当前用户后台未运行")?;
                let meta = remote.request(Command::Meta).await?;
                Ok::<_, anyhow::Error>((remote, meta))
            })
            .await
            .context("连接当前用户后台超过 5 秒；可用 --offline 保存本地现场")??;
        let logs = async {
            let not_sampled = clash_client_core::api::dial_attempts(None);
            if args.get("output").is_none() {
                return (json!({"state":"not_requested"}), not_sampled);
            }
            match tokio::time::timeout(
                std::time::Duration::from_secs(5),
                remote.request::<Vec<String>>(Command::Logs { clear: false }),
            )
            .await
            {
                Ok(Ok(lines)) => {
                    let attempts = clash_client_core::api::dial_attempts(Some(&lines));
                    (crate::diagnostics::core_logs(lines, &meta), attempts)
                }
                Ok(Err(error)) => (
                    json!({"state":"unavailable","error":format!("{error:#}")}),
                    not_sampled,
                ),
                Err(_) => (
                    json!({"state":"unavailable","error":"读取内核日志超过 5 秒"}),
                    not_sampled,
                ),
            }
        };
        let backend_diagnostics = async {
            if args.get("output").is_none() {
                return json!({"state":"not_requested"});
            }
            match tokio::time::timeout(
                std::time::Duration::from_secs(5),
                remote.request::<Value>(Command::RuntimeDiagnostics),
            )
            .await
            {
                Ok(Ok(value)) => value,
                Ok(Err(_)) => json!({"state":"unavailable"}),
                Err(_) => json!({"state":"unavailable","reason":"timeout"}),
            }
        };
        let proxy_state = clash_client_core::support::proxy_settings_summary(&meta.settings);
        if !meta.running {
            let ((logs, failures), diagnostics) = tokio::join!(logs, backend_diagnostics);
            return Ok(
                json!({"backend_error":"当前用户内核未运行","proxy_state":proxy_state,"core_logs":logs,
            "connection_paths":clash_client_core::api::connection_paths(None).await,
            "outbound_dial_failures":failures,"measurements":meta.measurements,"runtime_diagnostics":diagnostics}),
            );
        }
        let api = Api::new(&meta.settings)?;
        let (core, http, v4, v6, paths, (core_logs, dial_failures), diagnostics) = tokio::join!(
            bounded_probe(api.resolve_domain(host)),
            bounded_probe(clash_client_core::probe::website(
                url.into(),
                meta.settings.mixed_port,
                false
            )),
            bounded_probe(clash_client_core::probe::website(
                "https://api.ipify.org?format=json".into(),
                meta.settings.mixed_port,
                true
            )),
            bounded_probe(clash_client_core::probe::website(
                "https://api6.ipify.org?format=json".into(),
                meta.settings.mixed_port,
                true
            )),
            clash_client_core::api::connection_paths(Some(&api)),
            logs,
            backend_diagnostics
        );
        Ok::<_, anyhow::Error>(json!({"runtime_diagnostics":diagnostics,
            "proxy_state":proxy_state,
            "core_dns":core.map_err(|error|format!("{error:#}")),
            "http":display(http),
            "ipv4":display(v4),
            "ipv6":display(v6),
            "core_logs":core_logs,
            "connection_paths":paths,
            "outbound_dial_failures":dial_failures,
            "measurements":meta.measurements
        }))
    };
    let local = async {
        if args.get("output").is_some() {
            crate::diagnostics::collect(args).await
        } else {
            Ok(json!({}))
        }
    };
    let (system, system_http, backend_result, routes, local) = tokio::join!(
        bounded_probe(clash_client_core::probe::dns(host.into())),
        bounded_probe(clash_client_core::probe::website_system_route(url.into())),
        backend_probes,
        crate::host_network::diagnose(args),
        local
    );
    let (backend, backend_error) = match backend_result {
        Ok(value) => {
            let error = value["backend_error"].as_str().map(str::to_owned);
            (value, error)
        }
        Err(error) => (
            json!({
                "core_logs":{"state":"unavailable"},
                "connection_paths":clash_client_core::api::connection_paths(None).await,
                "outbound_dial_failures":clash_client_core::api::dial_attempts(None)
            }),
            Some(format!("{error:#}")),
        ),
    };
    let mut report = json!({
        "client_tasks":clash_client_core::runtime::diagnostics::snapshot()["tasks"],
        "dns_host":host,
        "system_dns":system.map_err(|e|format!("{e:#}")),
        "core_dns":backend["core_dns"],
        "http":backend["http"],
        "system_route_http":display(system_http),
        "host_routes":routes,
        "proxy_environment":{
            "http":proxy_environment_set("http_proxy"),
            "https":proxy_environment_set("https_proxy"),
            "all":proxy_environment_set("all_proxy"),
            "no_proxy":proxy_environment_set("no_proxy")
        },
        "proxy_state":backend["proxy_state"],
        "ipv4":backend["ipv4"],
        "ipv6":backend["ipv6"],
        "core_logs":backend["core_logs"],"runtime_diagnostics":backend["runtime_diagnostics"],
        "connection_paths":backend["connection_paths"],
        "outbound_dial_failures":backend["outbound_dial_failures"],
        "measurements":backend["measurements"],
        "backend_error":backend_error
    });
    match local {
        Ok(Value::Object(fields)) => report.as_object_mut().unwrap().extend(fields),
        Ok(_) => {}
        Err(error) => report["local_evidence_error"] = json!(format!("{error:#}")),
    }
    output::emit(args, report)
}

async fn bounded_probe<T>(probe: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(std::time::Duration::from_secs(15), probe)
        .await
        .context("单项检测超过 15 秒")?
}

fn proxy_environment_set(name: &str) -> bool {
    [name.to_owned(), name.to_ascii_uppercase()]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|value| !value.is_empty()))
}

async fn ip(args: &Args) -> Result<()> {
    use clash_client_core::ip_report::{Counts, Status};
    let category = args.get("category");
    let filter = args.get("filter").unwrap_or("").to_lowercase();
    let services: Vec<_> = ip_check::services()
        .iter()
        .filter(|s| {
            category.is_none_or(|c| s.group.eq_ignore_ascii_case(c))
                && args.positional.first().is_none_or(|id| &s.id == id)
                && (s.name.to_lowercase().contains(&filter)
                    || s.id.to_lowercase().contains(&filter))
        })
        .collect();
    ensure!(
        !services.is_empty(),
        "{}",
        args.language().text(
            "未找到检测项目；使用 cor ip-check list 查看 ID 与分类",
            "No check found; use cor ip-check list to view IDs and categories",
        )
    );
    if args.path == "ip-check list" {
        return output::emit(
            args,
            json!(
                services
                    .iter()
                    .map(|s| json!({"id":s.id,"name":s.name,"category":s.group,"url":s.url}))
                    .collect::<Vec<_>>()
            ),
        );
    }
    let meta = backend::live(args).await?;
    let port = meta.settings.mixed_port;
    let mut waiting: VecDeque<_> = services.into_iter().collect();
    let mut tasks = tokio::task::JoinSet::new();
    let mut results = Vec::new();
    let mut counts = BTreeMap::<String, usize>::new();
    let mut totals = Counts::default();
    let mut categories = BTreeMap::<String, Counts>::new();
    loop {
        while tasks.len() < 3 {
            let Some(service) = waiting.pop_front() else {
                break;
            };
            tasks.spawn(async move {
                let outcome = ip_check::check(&service.id, port)
                    .await
                    .map_err(|error| format!("{error:#}"));
                let status = Status::of(Some(&outcome));
                let mut row = match &outcome {
                    Ok(result) => clash_client_core::support::ip_result(result),
                    Err(error) => json!({"state":"Failed","detail":error}),
                };
                row["id"] = json!(service.id);
                row["name"] = json!(service.name);
                row["category"] = json!(service.group);
                if ip_check::target_host(service).is_some() {
                    row["target_exit"] = json!(
                        outcome
                            .as_ref()
                            .ok()
                            .and_then(|result| result.target_exit.as_ref())
                    );
                }
                (row, status)
            });
        }
        let Some(row) = tasks.join_next().await else {
            break;
        };
        let (row, status) = row?;
        totals.0[status as usize] += 1;
        categories
            .entry(row["category"].as_str().unwrap_or("其他").into())
            .or_default()
            .0[status as usize] += 1;
        *counts
            .entry(row["state"].as_str().unwrap_or("Failed").into())
            .or_default() += 1;
        if args.flag("jsonl") && args.get("output").is_none() {
            output::emit(args, json!({"event":"result","result":row}))?;
        } else if !args.flag("quiet") {
            let name = row["name"].as_str().unwrap_or("");
            match args.language() {
                clash_client_core::config::Language::SimplifiedChinese => {
                    eprintln!("已完成 {}：{name}", results.len() + 1)
                }
                _ => {
                    eprintln!("Completed {}: {name}", results.len() + 1)
                }
            }
        }
        results.push(row);
    }
    results.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let categories:Vec<_>=categories.into_iter().map(|(name,counts)|json!({"name":name,"total":counts.total(),"completed":counts.completed(),"non_red":counts.non_red(),"confirmed_available":counts.count(Status::Available)})).collect();
    output::emit(
        args,
        json!({"event":"report","total":results.len(),"non_red":totals.non_red(),"confirmed_available":totals.count(Status::Available),"counts":counts,"categories":categories,"results":results}),
    )
}

async fn claude(args: &Args) -> Result<()> {
    if args.path == "claude protect" {
        if let Some(value) = args.positional.first() {
            let enabled = output::on_off(value, args.language())?;
            if enabled {
                output::confirm(
                    args,
                    args.language().text(
                        "Claude 保护会启用 TUN、覆盖 DNS 和广泛规则，锁定节点并关闭已有内核连接，可能影响其他服务。继续？",
                        "Claude protection enables TUN, overrides DNS and routing rules, locks the node and closes existing core connections. Other services may be affected. Continue?",
                    ),
                ).await?;
                super::maintenance::authorize_tun(args).await?;
            }
            let _: Value = backend::request(args, Command::Protect { enabled }).await?;
        }
        let meta = backend::meta(args).await?;
        return output::emit(
            args,
            json!({"enabled":meta.settings.claude_protection.is_some(),"protection":meta.settings.claude_protection}),
        );
    }
    if args.path == "claude watch" {
        let meta = backend::live(args).await?;
        let mut identity = (meta.settings.controller_port, meta.settings.secret.clone());
        let mut observer = claude_check::observe::Session::start(Api::new(&meta.settings)?);
        let mut revision = 0;
        let mut observed = Value::Null;
        loop {
            let poll: Poll = backend::request(
                args,
                Command::Snapshot {
                    scope: Scope::Claude,
                    header: false,
                },
            )
            .await?;
            let next = (
                poll.meta.settings.controller_port,
                poll.meta.settings.secret.clone(),
            );
            if next != identity {
                observer = claude_check::observe::Session::start(Api::new(&poll.meta.settings)?);
                identity = next;
                revision = 0;
            }
            if let Some(snapshot) = observer.after(revision) {
                revision = snapshot.revision;
                observed = json!({"connected":snapshot.connected,"total":snapshot.total,"failures":snapshot.failures,"routes":snapshot.routes});
            }
            output::emit(
                args,
                json!({"running":poll.meta.running,"enabled":poll.meta.settings.claude_protection.is_some(),"protection_status":poll.snapshot.protection_status,"guard":poll.snapshot.claude_guard,"observed":observed}),
            )?;
            tokio::time::sleep(args.interval()?).await;
        }
    }
    if args.path == "claude audit" && args.flag("offline") {
        let cancel = AuditScan(claude_check::audit::Scan::default());
        let worker = cancel.0.clone();
        let audit =
            tokio::task::spawn_blocking(move || claude_check::audit::local(0, &worker)).await?;
        let report = claude_check::system::code(true).await?;
        return output::emit(args, json!({"terminal":report,"projects":audit}));
    }
    let meta = backend::live(args).await?;
    if args.path == "claude audit" {
        let cancel = AuditScan(claude_check::audit::Scan::default());
        let worker = cancel.0.clone();
        let port = meta.settings.mixed_port;
        let task = tokio::task::spawn_blocking(move || claude_check::audit::local(port, &worker));
        let report = claude_check::system::code(false).await?;
        return output::emit(args, json!({"terminal":report,"projects":task.await?}));
    }
    let client = claude_check::client(Some(meta.settings.mixed_port))?;
    if args.path == "claude browser" {
        let session = claude_check::browser::Session::start(client).await?;
        // URL goes to stderr as well so machine-readable output remains a report stream.
        eprintln!(
            "{}{}",
            args.language().text(
                "请在需要检测的浏览器中打开：",
                "Open in the browser to check: "
            ),
            session.url
        );
        if args.flag("open") {
            clash_client_runtime::platform::open_diagnostic(&session.url)?;
        }
        let deadline = tokio::time::Instant::now() + backend::timeout(args)?;
        loop {
            if let Some(report) = session.next_report() {
                return output::emit(args, serde_json::to_value(report)?);
            }
            ensure!(
                tokio::time::Instant::now() < deadline && !session.finished(),
                "{}",
                args.language().text(
                    "等待浏览器采样超时或入口已关闭",
                    "Browser sampling timed out or its page was closed"
                )
            );
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
    }
    let mut report = claude_check::system::local(claude_check::Environment::Core).await;
    claude_check::network(&client, &mut report, "内核代理").await;
    claude_check::enhanced::extend(&client, &mut report).await;
    if let Ok(observed) = Api::new(&meta.settings)?
        .get::<claude_check::ObservedConnections>("connections")
        .await
    {
        report.routes = observed.connections;
    }
    let (normal, risk, clues) = report.counts();
    output::emit(
        args,
        json!({"normal":normal,"risk":risk,"clues":clues,"report":report}),
    )
}

struct AuditScan(claude_check::audit::Scan);
impl Drop for AuditScan {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_levels_prefer_structured_source_over_message_text() {
        for (line, expected) in [
            ("[WARN] 连接失败 level=error", "warning"),
            ("[info] 连接失败 level=error", "info"),
            ("[debug] 连接失败", "debug"),
            ("[trace] 连接失败", "info"),
            ("[fatal] connection terminated", "error"),
            ("[内核] [warning] 连接失败", "warning"),
            ("[info] [客户端] 操作失败：level=error", "info"),
            (
                r#"[内核] time="2026-11-22T01:02:03Z" level=warning msg="连接失败 level=error""#,
                "warning",
            ),
            (r#"level="info" msg="连接失败 level=error""#, "info"),
            (
                r#"{"type": "warning", "payload":"连接失败 level=error"}"#,
                "warning",
            ),
            (r#"{"level":"info","msg":"连接失败 level=error"}"#, "info"),
        ] {
            assert_eq!(log_level(line), expected, "{line}");
        }
    }

    #[test]
    fn log_levels_keep_legacy_fallbacks_and_treat_guarded_client_prefix_as_core_text() {
        for (line, expected) in [
            ("[内核] [客户端] 操作失败：level=error", "info"),
            ("[客户端] 操作失败：原始详情", "error"),
            ("未知格式：订阅失败", "error"),
            ("legacy source LEVEL=error", "error"),
            ("legacy source level=warning", "warning"),
            (r#"legacy source "type":"debug""#, "debug"),
            ("[vendor] other text", "info"),
        ] {
            assert_eq!(log_level(line), expected, "{line}");
        }
    }

    #[test]
    fn connection_json_does_not_report_an_original_domain_as_a_sniffed_result() {
        let mut connection = Connection::default();
        connection.metadata.host = "original.test".into();
        let value = connection_json(&connection);
        assert_eq!(value["name"], "original.test");
        assert_eq!(value["host"], "original.test");
        assert_eq!(value["sniff_host"], "");
        connection.metadata.sniff_host = "sniffed.test".into();
        let value = connection_json(&connection);
        assert_eq!(value["name"], "sniffed.test");
        assert_eq!(value["host"], "original.test");
        assert_eq!(value["sniff_host"], "sniffed.test");
    }

    #[tokio::test]
    async fn network_option_errors_still_produce_machine_readable_reports() {
        for (tool, option, value) in [
            ("stability", "--count", "0"),
            ("stability", "--count", "999999999999999999999999"),
            ("stability", "--seconds", "61"),
            ("stability", "--seconds", "not-a-number"),
            ("stability", "--interval-ms", "99"),
            ("download", "--max-bytes", "0"),
            ("trace", "--max-hops", "31"),
        ] {
            let args = crate::args::parse(
                ["network", tool, "example.test", option, value]
                    .into_iter()
                    .map(str::to_owned),
            )
            .unwrap();
            let report = network_tool(
                &args,
                clash_client_core::network_tools::Tool::parse(tool).unwrap(),
                "example.test",
                network_options(&args),
                None,
            )
            .await
            .unwrap();
            assert_eq!(report.status, "failed");
            assert_eq!(report.entries[0].code, "invalid_options");
        }
    }

    #[test]
    fn slimming_keeps_only_rate_baseline_and_restart_invalidates_it() {
        let mut previous = vec![Connection {
            id: "1".into(),
            start: "a".into(),
            upload: 100,
            download: 200,
            ..Default::default()
        }];
        slim(&mut previous);
        let mut current = vec![Connection {
            id: "1".into(),
            start: "a".into(),
            upload: 150,
            download: 300,
            ..Default::default()
        }];
        connection::sample_rates(&mut current, &previous, std::time::Duration::from_secs(2));
        assert_eq!(current[0].rates.unwrap().download, 50);
        current[0].start = "b".into();
        connection::sample_rates(&mut current, &previous, std::time::Duration::from_secs(2));
        assert!(current[0].rates.is_none());
    }
}
