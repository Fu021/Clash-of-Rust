use super::*;

/// These explain a single tool or repeat the summary above the sections.
const REPEATED: [&str; 5] = ["路径", "检查路径", "检查范围", "本机代理 TCP", "实际线路"];
const HANDSHAKE: [&str; 3] = ["线路建连", "TLS 握手", "TLS 协议"];

pub(super) async fn run(
    url: &reqwest::Url,
    target: &str,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    let result =
        probe::diagnose(target, context.port, context.api.clone(), context.protected).await?;
    let reachable = result.proxy.success == Some(true);
    let url = served(url, &result.target);
    // A certificate problem is why the check fell back to HTTP.
    let mut secure = url.clone();
    if result.https.success == Some(false) {
        let _ = secure.set_scheme("https");
    }
    for (label, check) in [
        ("系统 DNS", result.system_dns),
        ("内核 DNS", result.core_dns),
        ("本机代理", result.proxy),
        ("HTTPS", result.https),
        ("HTTP", result.http),
        ("采用协议", result.response),
        ("实际线路", result.route),
    ] {
        report.push(from_check(label, check));
    }
    if !reachable {
        return Ok(());
    }
    let options = Options {
        method: "HEAD".into(),
        ..options.clone()
    };
    // Nothing else runs during the timed connection.
    let mut phase = part(Tool::Phase, &url, context, &options, report).await;
    phase.retain(|entry| !REPEATED.contains(&entry.label.as_str()));
    let failure = phase
        .iter()
        .find(|entry| entry.success == Some(false))
        .map(|entry| entry.code);
    section(report, "连接耗时", phase);
    let (mut family, certificate, mut http) = tokio::join!(
        part(Tool::Family, &url, context, &options, report),
        async {
            if secure.scheme() == "https" {
                part(Tool::Tls, &secure, context, &options, report).await
            } else {
                Vec::new()
            }
        },
        part(Tool::Http, &url, context, &options, report),
    );
    family.retain(|entry| !REPEATED.contains(&entry.label.as_str()));
    // One working family is enough, so the other one is only worth noting.
    if family.iter().any(|entry| entry.success == Some(true)) {
        for entry in &mut family {
            if entry.success != Some(true) {
                entry.detail_english = Some(entry.line_detail(Language::English));
                entry.success = None;
                entry.code = "information";
            }
        }
    }
    section(report, "IPv4 / IPv6", family);
    let mut certificate = certificate;
    certificate.retain(|entry| {
        !REPEATED.contains(&entry.label.as_str()) && !HANDSHAKE.contains(&entry.label.as_str())
    });
    http.retain(|entry| entry.label != "业务状态");
    for (title, entries) in [("TLS 证书", certificate), ("HTTP 检查", http)] {
        // The timed connection already named this cause.
        if failure.is_none() || entries.iter().any(|entry| Some(entry.code) != failure) {
            section(report, title, entries);
        }
    }
    Ok(())
}

/// Continues with the protocol that answered.
fn served(url: &reqwest::Url, target: &str) -> reqwest::Url {
    let mut served = url.clone();
    if let Ok(origin) = reqwest::Url::parse(target) {
        let _ = served.set_scheme(origin.scheme());
        let _ = served.set_port(origin.port());
    }
    served
}

async fn part(
    tool: Tool,
    url: &reqwest::Url,
    context: &Environment,
    options: &Options,
    report: &Report,
) -> Vec<Entry> {
    let mut part = Report {
        tool,
        entries: Vec::new(),
        ..report.clone()
    };
    let work = async {
        match tool {
            Tool::Http => http::inspect(url, context, options, &mut part).await,
            _ => transport::run(tool, url, context, options, &mut part).await,
        }
    };
    if let Err(error) = progress::quiet(work).await {
        part.entries.push(error::entry("检查失败", &error));
    }
    part.entries
}

fn section(report: &mut Report, title: &str, entries: Vec<Entry>) {
    if !entries.is_empty() {
        report.push(Entry::section(title));
        report.extend(entries);
    }
}
