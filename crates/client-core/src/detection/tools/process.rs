use super::*;
use std::{
    net::IpAddr,
    process::Stdio,
    sync::atomic::{AtomicU8, Ordering},
};
use tokio::{io::AsyncReadExt, process::Command};

/// How often a trace asks each hop. Routers limit their replies, so a single
/// question misses many of them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Probes {
    Single,
    /// Only Linux sends them at the same time; elsewhere repeats take too long.
    Repeated,
    /// ICMP reaches routers that ignore UDP. Windows always uses it.
    Echo,
    /// `mtr` asks every hop with ICMP five times in about ten seconds.
    Cycles,
}

fn command(tool: Tool, address: IpAddr, options: &Options, probes: Probes) -> Command {
    let ipv6 = address.is_ipv6();
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new(if tool == Tool::Ping {
            "ping.exe"
        } else {
            "tracert.exe"
        });
        // `tracert` always asks each hop three times with ICMP.
        let _ = probes;
        command.creation_flags(0x08000000);
        command.arg(if ipv6 { "-6" } else { "-4" });
        if tool == Tool::Ping {
            command.args(["-n", &options.count.to_string(), "-w", "1000"]);
        } else {
            command.args(["-d", "-h", &options.max_hops.to_string(), "-w", "1000"]);
        }
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        #[cfg(target_os = "macos")]
        let name = match (tool, ipv6) {
            (Tool::Ping, true) => "/sbin/ping6",
            (Tool::Ping, false) => "/sbin/ping",
            (_, true) => "/usr/sbin/traceroute6",
            (_, false) => "/usr/sbin/traceroute",
        };
        #[cfg(target_os = "android")]
        let name = if tool == Tool::Ping {
            "/system/bin/ping"
        } else {
            "/system/bin/traceroute"
        };
        #[cfg(not(any(target_os = "macos", target_os = "android")))]
        let name = if tool == Tool::Ping {
            "ping"
        } else {
            "traceroute"
        };
        let mut command = Command::new(name);
        #[cfg(not(target_os = "macos"))]
        command.arg(if ipv6 { "-6" } else { "-4" });
        command.arg("-n");
        if tool == Tool::Ping {
            command.args(["-c", &options.count.to_string()]);
            if !(cfg!(target_os = "macos") && ipv6) {
                command.args([
                    "-W",
                    if cfg!(target_os = "macos") {
                        "1000"
                    } else {
                        "1"
                    },
                ]);
            }
        } else {
            let count = match probes {
                Probes::Echo => "3",
                Probes::Repeated if cfg!(target_os = "linux") => "3",
                _ => "1",
            };
            command.args(["-m", &options.max_hops.to_string(), "-q", count, "-w", "1"]);
            if probes == Probes::Echo {
                command.arg("-I");
            }
        }
        command
    };
    command.arg(address.to_string());
    command
}

fn mtr(address: IpAddr, options: &Options) -> Command {
    let hops = options.max_hops.to_string();
    let mut command = Command::new("mtr");
    command
        .arg(if address.is_ipv6() { "-6" } else { "-4" })
        // It otherwise gives up after five silent hops in a row.
        .args(["-n", "-r", "-c", "5", "-m", &hops, "-U", &hops])
        .arg(address.to_string());
    command
}

/// Distributions often ship tracepath without traceroute.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn tracepath(address: IpAddr, options: &Options) -> Command {
    let mut command = Command::new(if cfg!(target_os = "android") {
        "/system/bin/tracepath"
    } else {
        "tracepath"
    });
    command
        .arg(if address.is_ipv6() { "-6" } else { "-4" })
        .args(["-n", "-m", &options.max_hops.to_string()])
        .arg(address.to_string());
    command
}

pub(super) struct Output {
    pub(super) text: String,
    errors: String,
    /// `None` when the command was stopped at the time limit.
    success: Option<bool>,
}

type OnLine<'a> = &'a (dyn Fn(&str) + Send + Sync);

async fn capture(
    mut stream: impl tokio::io::AsyncRead + Unpin,
    kept: &mut Vec<u8>,
    on_line: Option<OnLine<'_>>,
) -> std::io::Result<()> {
    let mut announced = 0;
    let mut buffer = [0; 2048];
    loop {
        let size = stream.read(&mut buffer).await?;
        if size == 0 {
            break;
        }
        let remaining = 8192 - kept.len();
        kept.extend_from_slice(&buffer[..size.min(remaining)]);
        if let Some(on_line) = on_line
            && let Some(end) = kept[announced..].iter().rposition(|byte| *byte == b'\n')
        {
            for line in String::from_utf8_lossy(&kept[announced..announced + end]).lines() {
                on_line(line);
            }
            announced += end + 1;
        }
    }
    Ok(())
}

async fn execute(
    mut command: Command,
    budget: Duration,
    report: &mut Report,
    on_line: Option<OnLine<'_>>,
) -> Result<Output> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.env("LC_ALL", "C");
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().context("无法读取探针输出")?;
    let stderr = child.stderr.take().context("无法读取探针错误")?;
    let (mut text, mut errors) = (Vec::with_capacity(4096), Vec::new());
    let collect = async {
        let (status, output, errors) = tokio::join!(
            child.wait(),
            capture(stdout, &mut text, on_line),
            capture(stderr, &mut errors, None)
        );
        output?;
        errors?;
        Ok::<_, anyhow::Error>(status?)
    };
    let success = match tokio::time::timeout(budget, collect).await {
        Ok(status) => Some(status?.success()),
        Err(_) => {
            child.kill().await?;
            report.push(Entry::error(
                "执行结果",
                "达到时限，已停止系统探针",
                "probe_timeout",
            ));
            None
        }
    };
    Ok(Output {
        text: String::from_utf8_lossy(&text).into_owned(),
        errors: String::from_utf8_lossy(&errors).into_owned(),
        success,
    })
}

/// Every system prints one `time=1.2 ms` (or localized `=1ms`, `<1ms`) per
/// reply, while its summary has none or several, so the wording is irrelevant.
fn reply_delays(output: &str) -> Vec<f64> {
    output
        .lines()
        .filter(|line| !line.contains("DUP!"))
        .filter_map(|line| {
            let mut values = line.match_indices("ms").filter_map(|(end, _)| {
                let before = line[..end].trim_end();
                let start = before
                    .rfind(|character: char| !character.is_ascii_digit() && character != '.')?;
                matches!(before.as_bytes()[start], b'=' | b'<')
                    .then(|| before[start + 1..].parse::<f64>().ok())
                    .flatten()
            });
            let value = values.next()?;
            values.next().is_none().then_some(value)
        })
        .collect()
}

fn ping_entries(output: &Output, sent: u16, report: &mut Report) {
    let delays = reply_delays(&output.text);
    let received = delays.len().min(usize::from(sent));
    let loss = 100.0 * (1.0 - received as f64 / f64::from(sent));
    let detail = format!("发送 {sent} · 收到 {received} · 丢包 {loss:.0}%");
    let english = format!("Sent {sent} · Received {received} · Loss {loss:.0}%");
    if received == 0 {
        report.push(Entry::error("丢包", detail, "ping_no_response").with_english_detail(english));
        process_output(output, report);
        return;
    }
    report.push(Entry::ok("丢包", detail).with_english_detail(english));
    let minimum = delays.iter().copied().fold(f64::INFINITY, f64::min);
    let maximum = delays.iter().copied().fold(0.0, f64::max);
    let average = delays.iter().sum::<f64>() / delays.len() as f64;
    report.push(
        Entry::ok(
            "往返延迟",
            format!("最低 {minimum:.1} · 平均 {average:.1} · 最高 {maximum:.1} ms"),
        )
        .with_english_detail(format!(
            "Min {minimum:.1} · Average {average:.1} · Max {maximum:.1} ms"
        )),
    );
}

fn process_output(output: &Output, report: &mut Report) {
    for (label, text) in [
        ("系统探针结果", &output.text),
        ("系统探针说明", &output.errors),
    ] {
        // Localized Windows tools do not write UTF-8; keep only legible lines.
        let legible = text
            .lines()
            .filter(|line| !line.contains('\u{fffd}'))
            .collect::<Vec<_>>()
            .join("\n");
        if !legible.trim().is_empty() {
            report.push(Entry::unknown(
                label,
                bounded(legible.trim(), 2048),
                "process_output",
            ));
        }
    }
}

pub(super) struct Hop {
    pub(super) number: u8,
    pub(super) addresses: Vec<IpAddr>,
    pub(super) detail: String,
}

/// The address a field stands for; some systems print it in brackets.
pub(super) fn address(field: &str) -> Option<IpAddr> {
    field.trim_matches(['(', ')', '[', ']']).parse().ok()
}

/// Reads one line of `traceroute`, `tracert` or `tracepath`.
pub(super) fn hop(line: &str, max_hops: u8) -> Option<Hop> {
    let mut fields = line.split_whitespace();
    let number = fields
        .next()
        .and_then(|value| value.trim_end_matches(':').parse::<u8>().ok())
        .filter(|hop| (1..=max_hops).contains(hop))?;
    let details: Vec<_> = fields.collect();
    let addresses: Vec<IpAddr> = details.iter().filter_map(|value| address(value)).collect();
    let unanswered = details.contains(&"*") || details.starts_with(&["no", "reply"]);
    (!addresses.is_empty() || unanswered).then(|| Hop {
        number,
        addresses,
        detail: bounded(&details.join(" "), 256),
    })
}

/// `tracepath` may answer more than once for the same hop.
pub(super) fn hops(output: &str, max_hops: u8) -> Vec<Hop> {
    let mut hops: Vec<Hop> = output
        .lines()
        .filter_map(|line| hop(line, max_hops))
        .collect();
    hops.dedup_by_key(|hop| hop.number);
    hops
}

/// Reads the report of `mtr`, which lists further routers of a hop below it.
pub(super) fn cycles(output: &str, max_hops: u8) -> Vec<Hop> {
    let mut hops: Vec<Hop> = Vec::new();
    for line in output.lines() {
        let Some((number, rest)) = line.split_once("|--") else {
            continue;
        };
        let fields: Vec<_> = rest.split_whitespace().collect();
        let found = fields.first().and_then(|field| address(field));
        let number = number.trim().trim_end_matches('.').parse::<u8>().ok();
        match (number, hops.last_mut()) {
            (Some(number), _) if (1..=max_hops).contains(&number) => hops.push(Hop {
                number,
                addresses: found.into_iter().collect(),
                detail: match (found, fields.get(4)) {
                    (Some(address), Some(average)) => {
                        bounded(&format!("{address} {average} ms"), 256)
                    }
                    _ => "*".into(),
                },
            }),
            (None, Some(hop)) => hop.addresses.extend(found),
            _ => {}
        }
    }
    hops
}

/// Shows each hop once, as soon as its first line is printed.
pub(super) fn announcer(
    max_hops: u8,
    entry: impl Fn(Hop) -> Option<Entry> + Send + Sync,
) -> impl Fn(&str) + Send + Sync {
    let last = AtomicU8::new(0);
    move |line| {
        if let Some(hop) = hop(line, max_hops)
            && last.swap(hop.number, Ordering::Relaxed) != hop.number
            && let Some(entry) = entry(hop)
        {
            progress::send(&entry);
        }
    }
}

const SILENT_HOP: &str = "未收到该跳响应（*）；可能未回包、被过滤或超过等待时间，不能据此判定断网";

pub(super) fn silent_hop(label: &str) -> Entry {
    Entry::unknown(label, SILENT_HOP, "information")
}

fn trace_entries(output: &str, target: IpAddr, max_hops: u8, report: &mut Report) {
    let hops = hops(output, max_hops);
    let observed = hops.len();
    let reached = hops.iter().any(|hop| hop.addresses.contains(&target));
    let mut silent = None;
    // Each hop was already delivered while the command was printing it.
    for Hop {
        number: hop,
        addresses,
        detail,
    } in hops
    {
        if !addresses.is_empty() {
            silent = None;
            report
                .entries
                .push(Entry::ok(&format!("第 {hop} 跳"), detail));
            continue;
        }
        // One line covers a run of silent hops.
        let label = match silent {
            Some(first) => {
                report.entries.pop();
                format!("第 {first}～{hop} 跳")
            }
            None => format!("第 {hop} 跳"),
        };
        silent.get_or_insert(hop);
        report.entries.push(silent_hop(&label));
    }
    report.entries.push(if reached {
        Entry::ok("追踪结果", "已观察到目标地址响应；中间跳的 * 不影响此结论")
    } else {
        Entry::unknown(
            "追踪结果",
            if observed == 0 {
                "未识别到逐跳结果；请查看系统探针说明，无法确认到达目标"
            } else {
                "本次未确认到达目标，可能达到跳数上限或后续不回包；不等于网站或代理不可用"
            },
            "trace_destination_unconfirmed",
        )
    });
    if observed == 0 && !output.is_empty() {
        report.entries.push(Entry::unknown(
            "系统探针原文",
            bounded(output, 2048),
            "process_output",
        ));
    }
    report.entries.push(Entry::unknown(
        "探针设置",
        format!("最多 {max_hops} 跳，每个响应等待 1 秒；星号表示等待期间未收到响应。可调整跳数后重试，网络设备也可能限制逐跳响应"),
        "information",
    ));
}

pub(super) fn missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

/// Runs the system trace command, or `tracepath` where it is missing.
pub(super) async fn trace(
    address: IpAddr,
    options: &Options,
    probes: Probes,
    budget: Duration,
    report: &mut Report,
    on_line: OnLine<'_>,
) -> Result<Output> {
    if probes == Probes::Cycles {
        return execute(mtr(address, options), budget, report, None).await;
    }
    let output = execute(
        command(Tool::Trace, address, options, probes),
        budget,
        report,
        Some(on_line),
    )
    .await;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let output = match output {
        Err(error) if missing(&error) && probes != Probes::Echo => {
            execute(tracepath(address, options), budget, report, Some(on_line)).await
        }
        output => output,
    };
    output
}

pub(super) fn trace_unavailable() -> Entry {
    Entry::error(
        "系统探针",
        if cfg!(target_os = "android") {
            "此手机系统没有提供路由追踪命令，无法执行"
        } else {
            "系统没有路由追踪命令，请安装 traceroute 后重试"
        },
        "trace_unavailable",
    )
}

pub(super) async fn run(
    tool: Tool,
    url: &reqwest::Url,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    ensure!(!context.protected, "Claude 保护期间不发送 ICMP 或逐跳探针");
    let addresses = resolve(url, context).await?;
    let address = *addresses.first().context("目标没有可用 IP")?;
    let budget = options.budget(tool).saturating_sub(Duration::from_secs(6));
    report.push(Entry::unknown(
        "目标 IP",
        address.to_string(),
        "information",
    ));
    let announce = announcer(options.max_hops, |hop| {
        let label = format!("第 {} 跳", hop.number);
        Some(if hop.addresses.is_empty() {
            silent_hop(&label)
        } else {
            Entry::ok(&label, hop.detail)
        })
    });
    let output = if tool == Tool::Trace {
        trace(address, options, Probes::Single, budget, report, &announce).await
    } else {
        execute(
            command(tool, address, options, Probes::Single),
            budget,
            report,
            None,
        )
        .await
    };
    match output {
        Ok(output) if tool == Tool::Ping => {
            // Loss cannot be judged from a run that was cut short.
            if output.success.is_some() {
                ping_entries(&output, options.count, report);
            }
        }
        Ok(output) => {
            trace_entries(&output.text, address, options.max_hops, report);
            if output.success == Some(false) {
                report.push(Entry::error(
                    "执行结果",
                    "系统探针未正常结束",
                    "process_failed",
                ));
                process_output(
                    &Output {
                        text: String::new(),
                        ..output
                    },
                    report,
                );
            }
        }
        Err(error) if tool == Tool::Trace && missing(&error) => report.push(trace_unavailable()),
        Err(error) => report.push(error::entry("系统探针", &error)),
    }
    report.push(Entry::unknown(
        "路径",
        "系统 ICMP / 逐跳探针，绕过系统代理；TUN 是否接管取决于系统路由。",
        "information",
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report {
            schema: 1,
            tool: Tool::Ping,
            target: "127.0.0.1".into(),
            elapsed_ms: 0,
            status: "unavailable",
            entries: Vec::new(),
        }
    }

    #[test]
    fn trace_stars_do_not_hide_destination_or_claim_an_outage() {
        let target: IpAddr = "203.0.113.42".parse().unwrap();
        for output in [
            " 1 192.0.2.1 1.1 ms\n 2 *\n 3 203.0.113.42 23.0 ms\n",
            " 1 1 ms <1 ms 1 ms 192.0.2.1\n 2 * * * Request timed out.\n 3 20 ms 21 ms 22 ms 203.0.113.42\n",
        ] {
            let mut result = report();
            result.tool = Tool::Trace;
            trace_entries(output, target, 8, &mut result);
            result.finish(Instant::now());
            assert_eq!(result.status, "complete", "{result:?}");
            assert!(
                result
                    .entries
                    .iter()
                    .any(|entry| entry.label == "第 2 跳" && entry.success.is_none())
            );
            assert!(
                result
                    .entries
                    .iter()
                    .any(|entry| entry.label == "追踪结果" && entry.success == Some(true))
            );
            let lines = result.lines_in(Language::English);
            assert!(
                lines
                    .iter()
                    .any(|line| line == "Hop 2 · No response from this hop (*)")
            );
            assert!(
                lines
                    .iter()
                    .any(|line| line == "Trace result · Target responded")
            );
            assert!(lines.iter().any(|line| {
                line == "Probe settings · Up to 8 hops, 1 second per response; * indicates no response"
            }));
        }
        let mut result = report();
        result.tool = Tool::Trace;
        trace_entries(" 1 192.0.2.1 1 ms\n 2 *\n", target, 2, &mut result);
        result.finish(Instant::now());
        assert_eq!(result.status, "partial");
        assert!(
            result
                .entries
                .iter()
                .any(|entry| entry.code == "trace_destination_unconfirmed")
        );
        let mut result = report();
        result.tool = Tool::Trace;
        result.entries.push(Entry::ok("执行结果", "系统命令已结束"));
        trace_entries("", target, 8, &mut result);
        result.finish(Instant::now());
        assert_eq!(result.status, "partial");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_trace_stopped_at_the_limit_keeps_the_hops_it_printed() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo ' 1  192.0.2.1  1 ms'; exec sleep 30"]);
        let mut result = report();
        let output = execute(command, Duration::from_secs(2), &mut result, None)
            .await
            .unwrap();
        assert_eq!(output.success, None);
        assert_eq!(hops(&output.text, 8).len(), 1);
        assert_eq!(result.entries.len(), 1);
        assert_eq!(result.entries[0].code, "probe_timeout");
    }

    #[tokio::test]
    async fn a_hop_printed_twice_is_announced_once() {
        let (updates, mut received) = tokio::sync::mpsc::unbounded_channel();
        progress::stream(updates, async {
            let announce = announcer(8, |hop| Some(Entry::ok("跳", hop.number.to_string())));
            for line in [
                " 1:  192.0.2.1  1 ms",
                " 1:  192.0.2.1  2 ms",
                " 2:  no reply",
            ] {
                announce(line);
            }
        })
        .await;
        let mut shown = Vec::new();
        while let Ok(entry) = received.try_recv() {
            shown.push(entry.detail);
        }
        assert_eq!(shown, ["1", "2"]);
    }

    #[test]
    fn ping_statistics_ignore_the_system_language_and_encoding() {
        let output = |text: &str| Output {
            text: text.into(),
            errors: String::new(),
            success: Some(true),
        };
        let windows = b"\xd5\xfd\xd4\xda Ping 1.1.1.1 \xbe\xdf\xd3\xd0 32 \xd7\xd6\xbd\xda\r\n\xc0\xb4\xd7\xd4 1.1.1.1: \xca\xb1\xbc\xe4<1ms TTL=57\r\n\xc0\xb4\xd7\xd4 1.1.1.1: \xca\xb1\xbc\xe4=3ms TTL=57\r\n\xd7\xee\xb6\xcc = 1ms\xa3\xac\xd7\xee\xb3\xa4 = 3ms\xa3\xac\xc6\xbd\xbe\xf9 = 2ms\r\n";
        for (text, sent, loss, delay) in [
            (
                "64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=1.20 ms\n64 bytes from 1.1.1.1: icmp_seq=2 ttl=57 time=3.60 ms\n\n2 packets transmitted, 2 received, 0% packet loss, time 1001ms\nrtt min/avg/max/mdev = 1.200/2.400/3.600/1.200 ms\n",
                2,
                "发送 2 · 收到 2 · 丢包 0%",
                "最低 1.2 · 平均 2.4 · 最高 3.6 ms",
            ),
            (
                &String::from_utf8_lossy(windows),
                4,
                "发送 4 · 收到 2 · 丢包 50%",
                "最低 1.0 · 平均 2.0 · 最高 3.0 ms",
            ),
            (
                "Reply from ::1: time=5ms\nReply from ::1: time=7 ms\n    Minimum = 5ms, Maximum = 7ms, Average = 6ms\n",
                2,
                "发送 2 · 收到 2 · 丢包 0%",
                "最低 5.0 · 平均 6.0 · 最高 7.0 ms",
            ),
        ] {
            let mut result = report();
            ping_entries(&output(text), sent, &mut result);
            assert_eq!(result.entries[0].detail, loss);
            assert_eq!(result.entries[1].detail, delay);
            assert_eq!(result.entries.len(), 2);
        }
        let mut result = report();
        ping_entries(
            &output("5 packets transmitted, 0 received, 100% packet loss, time 4096ms\n"),
            5,
            &mut result,
        );
        result.finish(Instant::now());
        assert_eq!(result.status, "failed");
        assert_eq!(result.entries[0].code, "ping_no_response");
        assert_eq!(result.entries[1].code, "process_output");

        let mut result = report();
        ping_entries(
            &output(&String::from_utf8_lossy(
                b"\xc7\xeb\xc7\xf3\xb3\xac\xca\xb1\xa1\xa3\r\n",
            )),
            1,
            &mut result,
        );
        assert_eq!(result.entries.len(), 1, "{result:?}");
    }

    #[test]
    fn consecutive_silent_hops_share_one_line() {
        let mut result = report();
        result.tool = Tool::Trace;
        trace_entries(
            " 1  192.0.2.1  1 ms\n 2  * * *\n 3  192.0.2.3  2 ms\n 4  * * *\n 5  * * *\n 6  * * *\n",
            "203.0.113.42".parse().unwrap(),
            6,
            &mut result,
        );
        let labels = result
            .entries
            .iter()
            .map(|entry| entry.label.as_str())
            .filter(|label| label.starts_with("第 "))
            .collect::<Vec<_>>();
        assert_eq!(labels, ["第 1 跳", "第 2 跳", "第 3 跳", "第 4～6 跳"]);
        assert_eq!(
            super::super::entry_label_in("第 4～6 跳", crate::config::Language::English),
            "Hops 4–6"
        );
    }

    #[test]
    fn mtr_reports_are_read_hop_by_hop() {
        let hops = cycles(
            "Start: 2026-12-31T12:06:28+0000\nHOST: example           Loss%   Snt   Last   Avg  Best  Wrst StDev\n  1.|-- 192.0.2.1        66.7%     5  107.2 107.3 107.2 107.2   0.0\n        |  `|-- 192.0.2.2\n  2.|-- ???             100.0     5    0.0   0.0   0.0   0.0   0.0\n 10.|-- 2001:db8::1       0.0%     5    9.1   9.2   9.0   9.9   0.1\n",
            20,
        );
        let shown: Vec<_> = hops
            .iter()
            .map(|hop| (hop.number, hop.addresses.len(), hop.detail.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (1, 2, "192.0.2.1 107.3 ms"),
                (2, 0, "*"),
                (10, 1, "2001:db8::1 9.2 ms")
            ]
        );
        assert!(cycles("mtr: unable to get raw sockets.\n", 20).is_empty());
    }

    #[test]
    fn tracepath_output_is_read_like_traceroute() {
        let mut result = report();
        result.tool = Tool::Trace;
        trace_entries(
            " 1?: [LOCALHOST]                      pmtu 1500\n 1:  192.0.2.1    0.512ms \n 1:  192.0.2.1    0.498ms \n 2:  no reply\n 3:  203.0.113.42  4.2ms reached\n     Resume: pmtu 1500 hops 3 back 3 \n",
            "203.0.113.42".parse().unwrap(),
            20,
            &mut result,
        );
        result.finish(Instant::now());
        assert_eq!(result.status, "complete", "{result:?}");
        assert_eq!(
            result
                .entries
                .iter()
                .filter(|entry| entry.label.starts_with("第 "))
                .count(),
            3
        );
    }

    #[tokio::test]
    async fn missing_component_is_an_explicit_failure() {
        let directory = tempfile::tempdir().unwrap();
        let failure = execute(
            Command::new(directory.path().join("missing-probe")),
            Duration::from_secs(1),
            &mut report(),
            None,
        )
        .await
        .err()
        .unwrap();
        assert!(missing(&failure));
        assert_eq!(error::entry("探针", &failure).code, "component_unavailable");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_unexecutable_probe_reports_permission_denied() {
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("probe");
        std::fs::write(&executable, b"not an executable").unwrap();
        let failure = execute(
            Command::new(executable),
            Duration::from_secs(1),
            &mut report(),
            None,
        )
        .await
        .err()
        .unwrap();
        assert_eq!(error::entry("探针", &failure).code, "permission_denied");
    }

    #[tokio::test]
    async fn process_output_is_drained_but_retained_with_a_limit() {
        use tokio::io::AsyncWriteExt;
        let (mut writer, reader) = tokio::io::duplex(128);
        let writing = async move {
            writer.write_all(&vec![b'x'; 20_000]).await.unwrap();
        };
        let mut bytes = Vec::new();
        let ((), output) = tokio::join!(writing, capture(reader, &mut bytes, None));
        output.unwrap();
        assert_eq!(bytes.len(), 8192);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancellation_kills_the_owned_probe_and_timeout_is_reported() {
        let directory = tempfile::tempdir().unwrap();
        let pid_file = directory.path().join("pid");
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "printf '%s' $$ > \"$1\"; exec sleep 30", "probe"])
            .arg(&pid_file);
        let task = tokio::spawn(async move {
            let mut result = report();
            execute(command, Duration::from_secs(40), &mut result, None).await
        });
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        let pid: i32 = loop {
            if let Ok(text) = tokio::fs::read_to_string(&pid_file).await
                && let Ok(pid) = text.parse()
            {
                break pid;
            }
            assert!(tokio::time::Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        task.abort();
        let _ = task.await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(
                tokio::time::Instant::now() < deadline,
                "cancelled probe is still alive"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exec sleep 30"]);
        let mut result = report();
        assert!(
            execute(command, Duration::from_millis(30), &mut result, None)
                .await
                .unwrap()
                .success
                .is_none()
        );
        assert_eq!(result.entries[0].code, "probe_timeout");
    }
}
