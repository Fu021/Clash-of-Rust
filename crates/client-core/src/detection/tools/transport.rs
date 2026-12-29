use super::*;
use std::{
    future::Future,
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use tokio_rustls::{TlsConnector, rustls};

pub(super) async fn socks(
    proxy: u16,
    target: &str,
    port: u16,
    command: u8,
) -> Result<(TcpStream, SocketAddr, u128, u128)> {
    let start = Instant::now();
    let mut stream = TcpStream::connect(("127.0.0.1", proxy)).await?;
    let connected = start.elapsed().as_millis();
    stream.write_all(&[5, 1, 0]).await?;
    let mut authentication = [0; 2];
    stream.read_exact(&mut authentication).await?;
    if authentication != [5, 0] {
        return Err(error::failure(
            "proxy_authentication",
            "本机代理拒绝无认证探针，未尝试其他出口",
        ));
    }
    let mut request = vec![5, command, 0];
    match target.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => {
            request.push(1);
            request.extend_from_slice(&address.octets());
        }
        Ok(IpAddr::V6(address)) => {
            request.push(4);
            request.extend_from_slice(&address.octets());
        }
        Err(_) => {
            ensure!(
                !target.is_empty() && target.len() <= 253,
                "目标域名长度无效"
            );
            request.extend_from_slice(&[3, u8::try_from(target.len())?]);
            request.extend_from_slice(target.as_bytes());
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    let target_start = Instant::now();
    stream.write_all(&request).await?;
    let mut header = [0; 4];
    stream.read_exact(&mut header).await?;
    if header[0] != 5 || header[2] != 0 {
        return Err(error::failure(
            "proxy_response_invalid",
            "SOCKS5 响应格式无效",
        ));
    }
    if header[1] != 0 {
        return Err(error::failure(
            match header[1] {
                2 => "proxy_rule_denied",
                3 | 4 => "proxy_target_unreachable",
                5 => "proxy_target_refused",
                7 => "proxy_command_unsupported",
                8 => "proxy_family_unsupported",
                _ => "proxy_target_failed",
            },
            "本机代理未能连接目标，请查看内核日志",
        ));
    }
    let address = match header[3] {
        1 => {
            let mut bytes = [0; 4];
            stream.read_exact(&mut bytes).await?;
            IpAddr::from(bytes)
        }
        4 => {
            let mut bytes = [0; 16];
            stream.read_exact(&mut bytes).await?;
            IpAddr::from(bytes)
        }
        3 => {
            let size = stream.read_u8().await?;
            let mut bytes = vec![0; usize::from(size)];
            stream.read_exact(&mut bytes).await?;
            std::str::from_utf8(&bytes)?
                .parse()
                .context("SOCKS5 中继未返回 IP 地址")?
        }
        _ => {
            return Err(error::failure(
                "proxy_response_invalid",
                "SOCKS5 响应地址类型无效",
            ));
        }
    };
    let bound_port = stream.read_u16().await?;
    Ok((
        stream,
        SocketAddr::new(address, bound_port),
        connected,
        target_start.elapsed().as_millis(),
    ))
}

pub(super) async fn tcp(
    url: &reqwest::Url,
    target: &str,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    if url.port() == Some(0)
        || target.trim().ends_with(':')
        || target.contains('/') && !target.contains("://")
    {
        return Err(error::failure(
            "invalid_target",
            "请输入主机和端口，端口应为 1～65535",
        ));
    }
    let host = url
        .host_str()
        .context("缺少主机名")?
        .trim_matches(['[', ']']);
    let port = url.port_or_known_default().context("缺少目标端口")?;
    let proxy = proxy_port(context)?;
    let limit = Duration::from_secs(options.seconds);
    let connector = tls()?;
    let check = async {
        let start = Instant::now();
        let (stream, _, local, _) = socks(proxy, host, port, 1).await?;
        report
            .entries
            .push(Entry::ok("本机代理 TCP", format!("{local} ms")));
        let early = speaks_first(host);
        let mut probe = Probe::Plain(stream);
        if early {
            probe = probe.speak(host, port, &connector).await?;
        }
        let link = connect(probe.stream()?, context, start, report).await?;
        if link.direct {
            report.entries.push(
                Entry::ok("目标端口", format!("端口 {port} 已连通"))
                    .with_english_detail(format!("Port {port} is reachable")),
            );
            return Ok(());
        }
        if !early {
            probe = probe.speak(host, port, &connector).await?;
        }
        confirm(probe, port, report).await
    };
    tokio::time::timeout(limit, check)
        .await
        .map_err(|_| error::failure("connection_timeout", "TCP 连接超时，目标未在时限内连通"))?
}

struct Link {
    route: Option<crate::update::ObservedRoute>,
    direct: bool,
}

/// The core accepts a SOCKS5 request before dialing, so its reply is no evidence
/// of a connection. Wait until the core lists the socket with its real route.
async fn connect(
    stream: &TcpStream,
    context: &Environment,
    start: Instant,
    report: &mut Report,
) -> Result<Link> {
    let unobserved = Link {
        route: None,
        direct: false,
    };
    let Some(api) = context.api.as_ref() else {
        return Ok(unobserved);
    };
    let local = stream.local_addr()?;
    let mut attempts = 0;
    let mut failures = 0;
    let mut responded = false;
    let route = loop {
        match tokio::time::timeout(
            Duration::from_secs(1),
            crate::update::find_route(api, local, None),
        )
        .await
        {
            Ok(Ok(Some(route))) => break route,
            Ok(Ok(None)) => failures = 0,
            _ => failures += 1,
        }
        if failures == 3 || responded {
            return Ok(unobserved);
        }
        attempts += 1;
        let wait = Duration::from_millis(if attempts <= 10 { 20 } else { 100 });
        match tokio::time::timeout(wait, stream.peek(&mut [0])).await {
            Ok(Ok(0)) => return Err(disconnected()),
            // Data proves the connection exists; look it up one last time.
            Ok(Ok(_)) => responded = true,
            Ok(Err(error)) => return Err(error.into()),
            Err(_) => {}
        }
    };
    let millis = start.elapsed().as_millis();
    report.entries.push(from_check(
        "实际线路",
        probe::route_check(&route.chain, &route.rule, &route.rule_payload),
    ));
    let outbound = route.chain.rsplit(" → ").next().unwrap_or_default();
    if matches!(outbound, "REJECT" | "REJECT-DROP") {
        return Err(error::failure(
            "proxy_rule_denied",
            "命中拒绝规则，未连接目标",
        ));
    }
    let direct = outbound == "DIRECT";
    report.entries.push(if direct {
        Entry::ok("线路建连", format!("直连目标 · {millis} ms"))
            .with_english_detail(format!("Connected directly to the target · {millis} ms"))
    } else {
        Entry::ok(
            "线路建连",
            format!("节点已接受请求 · {millis} ms；目标是否连通看后续结果"),
        )
        .with_english_detail(format!(
            "Accepted by the node · {millis} ms; later results show whether the target responded"
        ))
    });
    Ok(Link {
        route: Some(route),
        direct,
    })
}

fn disconnected() -> anyhow::Error {
    error::failure(
        "proxy_target_failed",
        "线路未连上目标：目标不可达、规则拒绝或目标立即断开",
    )
}

type Handshake = tokio_rustls::Connect<TcpStream>;

/// The core inspects the first bytes sent to a bare IP before dialing and waits
/// a second for them, so the client must speak before the connection is awaited.
/// A host name is dialed at once, which keeps connection and handshake apart.
fn speaks_first(destination: &str) -> bool {
    destination.parse::<IpAddr>().is_ok()
}

async fn begin(mut handshake: Handshake) -> Result<Handshake> {
    let first = std::future::poll_fn(|context| {
        std::task::Poll::Ready(std::pin::Pin::new(&mut handshake).poll(context))
    })
    .await;
    match first {
        std::task::Poll::Ready(Err(_)) => Err(disconnected()),
        _ => Ok(handshake),
    }
}

enum Probe {
    Tls(Box<Handshake>),
    Plain(TcpStream),
}

impl Probe {
    async fn speak(self, host: &str, port: u16, connector: &TlsConnector) -> Result<Self> {
        let Self::Plain(mut stream) = self else {
            return Ok(self);
        };
        if matches!(port, 443 | 8443) {
            let name = rustls::pki_types::ServerName::try_from(host.to_owned())?;
            let handshake = begin(connector.connect(name, stream)).await?;
            return Ok(Self::Tls(Box::new(handshake)));
        }
        if matches!(port, 80 | 8080..=8880) {
            stream
                .write_all(
                    format!("HEAD / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
                        .as_bytes(),
                )
                .await?;
        }
        Ok(Self::Plain(stream))
    }

    fn stream(&self) -> Result<&TcpStream> {
        match self {
            Self::Tls(handshake) => handshake.get_ref().context("TLS 握手已结束"),
            Self::Plain(stream) => Ok(stream),
        }
    }
}

/// A node reports success before it knows about the target. Only bytes from the
/// target prove that the port is open.
async fn confirm(probe: Probe, port: u16, report: &mut Report) -> Result<()> {
    match probe {
        Probe::Tls(handshake) => {
            if let Err(error) = handshake.await
                && !error
                    .get_ref()
                    .is_some_and(|cause| cause.is::<rustls::Error>())
            {
                return Err(disconnected());
            }
        }
        Probe::Plain(mut stream) => {
            match tokio::time::timeout(Duration::from_secs(3), stream.read(&mut [0])).await {
                Ok(Ok(0) | Err(_)) => return Err(disconnected()),
                Ok(Ok(_)) => {}
                Err(_) => {
                    report.entries.push(
                        Entry::unknown(
                            "目标端口",
                            format!("端口 {port} 没有主动回应，经节点访问时无法确认是否开放"),
                            "target_unconfirmed",
                        )
                        .with_english_detail(format!(
                            "Port {port} sent no data; its state cannot be confirmed through a node"
                        )),
                    );
                    return Ok(());
                }
            }
        }
    }
    report.entries.push(
        Entry::ok("目标端口", format!("端口 {port} 已连通，收到目标回应"))
            .with_english_detail(format!("Port {port} is reachable; the target responded")),
    );
    Ok(())
}

fn tls() -> Result<TlsConnector> {
    let mut roots = rustls::RootCertStore::empty();
    for certificate in webpki_root_certs::TLS_SERVER_ROOT_CERTS {
        roots.add(certificate.clone())?;
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let configuration = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let configuration = Arc::new(configuration);
    // The crypto library initializes itself for about 100 ms on first use.
    let name = rustls::pki_types::ServerName::try_from("localhost")?;
    rustls::ClientConnection::new(configuration.clone(), name)?;
    Ok(TlsConnector::from(configuration))
}

async fn exchange(
    url: &reqwest::Url,
    destination: &str,
    context: &Environment,
    report: &mut Report,
    handshake_only: bool,
    connector: &TlsConnector,
) -> Result<Option<crate::update::ObservedRoute>> {
    let host = url.host_str().context("缺少域名")?.trim_matches(['[', ']']);
    let port = url.port_or_known_default().context("目标端口未知")?;
    let start = Instant::now();
    let (mut stream, _, local, _) = socks(proxy_port(context)?, destination, port, 1).await?;
    report
        .entries
        .push(Entry::ok("本机代理 TCP", format!("{local} ms")));
    let mut path = url.path().to_owned();
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query);
    }
    let request = format!(
        "HEAD {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        url.authority()
    );
    if url.scheme() == "https" {
        let name = rustls::pki_types::ServerName::try_from(host.to_owned())?;
        let (handshake, link) = if speaks_first(destination) {
            let handshake = begin(connector.connect(name, stream)).await?;
            let stream = handshake.get_ref().context("TLS 握手已结束")?;
            let link = connect(stream, context, start, report).await?;
            (handshake, link)
        } else {
            let link = connect(&stream, context, start, report).await?;
            (connector.connect(name, stream), link)
        };
        let route = link.route;
        let start = Instant::now();
        let mut secure = handshake.await.map_err(tls_error)?;
        report.entries.push(Entry::ok(
            "TLS 握手",
            format!("{} ms", start.elapsed().as_millis()),
        ));
        let session = secure.get_ref().1;
        report.entries.push(Entry::ok(
            "TLS 协议",
            format!("{:?}", session.protocol_version().context("TLS 协议未知")?),
        ));
        if handshake_only && let Some(chain) = session.peer_certificates() {
            report.entries.push(Entry::ok(
                "证书验证",
                format!(
                    "域名、有效期和信任链验证通过 · 服务端提供 {} 张证书",
                    chain.len()
                ),
            ));
            if let Some(certificate) = chain.first()
                && certificate_entries(certificate.as_ref(), &mut report.entries).is_err()
            {
                report.entries.push(Entry::unknown(
                    "证书详情",
                    "握手已验证证书，但无法展示证书字段",
                    "certificate_display_invalid",
                ));
            }
        }
        if handshake_only {
            return Ok(route);
        }
        let start = Instant::now();
        secure.write_all(request.as_bytes()).await?;
        secure.flush().await?;
        let mut byte = [0];
        if secure.read(&mut byte).await? != 1 {
            return Err(error::failure("empty_response", "目标在响应前关闭连接"));
        }
        report.entries.push(Entry::ok(
            "等待首字节",
            format!("{} ms（请求写入后）", start.elapsed().as_millis()),
        ));
        Ok(route)
    } else {
        let early = speaks_first(destination);
        let mut sent = Instant::now();
        if early {
            stream.write_all(request.as_bytes()).await?;
        }
        let route = connect(&stream, context, start, report).await?.route;
        if !early {
            sent = Instant::now();
            stream.write_all(request.as_bytes()).await?;
        }
        let mut byte = [0];
        if stream.read(&mut byte).await? != 1 {
            return Err(error::failure("empty_response", "目标在响应前关闭连接"));
        }
        report.entries.push(Entry::ok(
            "等待首字节",
            format!("{} ms（请求写入后）", sent.elapsed().as_millis()),
        ));
        report.entries.push(Entry::unknown(
            "TLS",
            "HTTP 目标没有 TLS 握手",
            "not_applicable",
        ));
        Ok(route)
    }
}

pub(super) async fn run(
    tool: Tool,
    url: &reqwest::Url,
    context: &Environment,
    options: &Options,
    report: &mut Report,
) -> Result<()> {
    proxy_port(context)?;
    let connector = tls()?;
    if tool == Tool::Family {
        let addresses = resolve(url, context).await?;
        for (label, v6) in [("IPv4", false), ("IPv6", true)] {
            let Some(address) = addresses.iter().find(|address| address.is_ipv6() == v6) else {
                report.entries.push(Entry::unknown(
                    label,
                    "未返回此地址族的目标地址，未发起连接",
                    "family_no_address",
                ));
                continue;
            };
            let mut sample = Report {
                entries: Vec::new(),
                ..report.clone()
            };
            let start = Instant::now();
            match tokio::time::timeout(
                Duration::from_secs(options.seconds),
                exchange(
                    url,
                    &address.to_string(),
                    context,
                    &mut sample,
                    true,
                    &connector,
                ),
            )
            .await
            {
                Ok(Ok(route)) => {
                    let millis = start.elapsed().as_millis();
                    let route =
                        route.map_or_else(String::new, |route| format!(" · {}", route.chain));
                    report
                        .entries
                        .push(Entry::ok(label, format!("{address} · {millis} ms{route}")));
                }
                Ok(Err(error)) => report.entries.push(error::entry(label, &error)),
                Err(_) => report.entries.push(Entry::error(
                    label,
                    format!("{address} · 连接超时"),
                    "family_timeout",
                )),
            }
        }
        report.entries.push(
            Entry::unknown(
                "检查路径",
                "目标 IP 经本机 SOCKS5，IP 与域名可能匹配不同规则；HTTPS 校验证书，HTTP 等待首个响应。",
                "information",
            )
            .with_english_detail(
                "Target IP via local SOCKS5; IP and domain rules may differ; HTTPS validates the certificate, HTTP waits for the first response",
            ),
        );
        return Ok(());
    }
    let mut url = url.clone();
    if tool == Tool::Tls {
        url.set_scheme("https")
            .map_err(|_| anyhow::anyhow!("无法检查 TLS 地址"))?;
    }
    let host = url
        .host_str()
        .context("缺少域名")?
        .trim_matches(['[', ']'])
        .to_owned();
    if tool == Tool::Phase {
        let start = Instant::now();
        match resolve(&url, context).await {
            Ok(addresses) => report.entries.push(Entry::ok(
                "内核 DNS（独立查询）",
                format!(
                    "{} ms · {} 个地址；不计入目标 TCP 耗时",
                    start.elapsed().as_millis(),
                    addresses.len()
                ),
            )),
            Err(error) => report.entries.push(Entry::unknown(
                "内核 DNS（独立查询）",
                format!("{error:#}"),
                "dns_not_observed",
            )),
        }
    }
    tokio::time::timeout(
        Duration::from_secs(options.seconds),
        exchange(&url, &host, context, report, tool == Tool::Tls, &connector),
    )
    .await
    .map_err(|_| error::failure("connection_timeout", "本次连接达到时限，已停止检查"))??;
    report.entries.push(Entry::unknown(
        "路径",
        "经本机 SOCKS5 代理，不切换模式、节点或 DNS；分阶段值与独立的 DNS 查询不直接相加",
        "information",
    ));
    Ok(())
}

pub(super) fn tls_error(failure: std::io::Error) -> anyhow::Error {
    use rustls::CertificateError;
    let certificate = failure
        .get_ref()
        .and_then(|cause| cause.downcast_ref::<rustls::Error>());
    let (code, detail) = match certificate {
        Some(rustls::Error::InvalidCertificate(
            CertificateError::Expired | CertificateError::ExpiredContext { .. },
        )) => ("tls_certificate_expired", "证书已过期，未绕过验证"),
        Some(rustls::Error::InvalidCertificate(
            CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. },
        )) => (
            "tls_certificate_not_yet_valid",
            "证书尚未生效，请核对系统时间",
        ),
        Some(rustls::Error::InvalidCertificate(
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
        )) => ("tls_certificate_name", "证书与目标域名不匹配，未绕过验证"),
        Some(rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer)) => (
            "tls_certificate_issuer",
            "证书颁发机构不受信任或证书链不完整，未绕过验证",
        ),
        Some(rustls::Error::InvalidCertificate(_)) => {
            ("tls_certificate_invalid", "证书验证失败，未绕过验证")
        }
        None if matches!(
            failure.kind(),
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
        ) =>
        {
            (
                "tls_failed",
                "连接在 TLS 握手完成前断开，目标可能不可达或未提供 TLS",
            )
        }
        _ => ("tls_failed", "TLS 握手失败，未降级或绕过验证"),
    };
    error::failure(code, detail)
}

fn field<'a>(data: &mut &'a [u8]) -> Result<(u8, &'a [u8])> {
    ensure!(data.len() >= 2, "证书字段截断");
    let tag = data[0];
    let first = data[1];
    let (header, size) = if first & 0x80 == 0 {
        (2, usize::from(first))
    } else {
        let count = usize::from(first & 0x7f);
        ensure!(
            (1..=4).contains(&count) && data.len() >= count + 2,
            "证书字段长度无效"
        );
        let mut size = 0usize;
        for byte in &data[2..2 + count] {
            size = size
                .checked_mul(256)
                .and_then(|size| size.checked_add(usize::from(*byte)))
                .context("证书字段长度溢出")?;
        }
        (count + 2, size)
    };
    let end = header.checked_add(size).context("证书字段长度溢出")?;
    ensure!(end <= data.len(), "证书字段截断");
    let value = &data[header..end];
    *data = &data[end..];
    Ok((tag, value))
}

fn common_name(mut sequence: &[u8]) -> Result<Option<&[u8]>> {
    for _ in 0..32 {
        if sequence.is_empty() {
            break;
        }
        let (_, mut set) = field(&mut sequence)?;
        for _ in 0..16 {
            if set.is_empty() {
                break;
            }
            let (_, mut pair) = field(&mut set)?;
            let (tag, identifier) = field(&mut pair)?;
            if tag == 6 && identifier == [0x55, 4, 3] {
                let (tag, value) = field(&mut pair)?;
                if matches!(tag, 12 | 19 | 20 | 22) {
                    return Ok(Some(value));
                }
            }
        }
    }
    Ok(None)
}

fn certificate_name_entry(label: &str, sequence: &[u8]) -> Result<Entry> {
    let name = common_name(sequence)?.map(std::str::from_utf8).transpose();
    let (detail, english) = match name {
        Ok(Some(name)) => return Ok(Entry::ok(label, bounded(name, 160))),
        Ok(None) => text::CERTIFICATE_NAME_MISSING,
        Err(_) => text::CERTIFICATE_NAME_UNDECODABLE,
    };
    let mut entry = Entry::ok(label, detail);
    entry.detail_english = Some(english.into());
    Ok(entry)
}

fn certificate_time((tag, value): (u8, &[u8])) -> Option<chrono::NaiveDateTime> {
    let format = match tag {
        0x17 => "%y%m%d%H%M%SZ",
        0x18 => "%Y%m%d%H%M%SZ",
        _ => return None,
    };
    chrono::NaiveDateTime::parse_from_str(std::str::from_utf8(value).ok()?, format).ok()
}

/// `body` starts at the public key, which precedes the optional extensions.
fn alternative_names(mut body: &[u8]) -> Option<Vec<String>> {
    let mut extensions = loop {
        let (tag, value) = field(&mut body).ok()?;
        if tag == 0xa3 {
            break field(&mut { value }).ok()?.1;
        }
    };
    while !extensions.is_empty() {
        let (_, mut extension) = field(&mut extensions).ok()?;
        let (_, identifier) = field(&mut extension).ok()?;
        if identifier != [0x55, 0x1d, 0x11] {
            continue;
        }
        let mut value = field(&mut extension).ok()?;
        if value.0 == 1 {
            value = field(&mut extension).ok()?;
        }
        let (_, mut names) = field(&mut { value.1 }).ok()?;
        let mut domains = Vec::new();
        while !names.is_empty() && domains.len() < 1000 {
            let (tag, name) = field(&mut names).ok()?;
            match (tag, name.len()) {
                (0x82, _) => domains.push(String::from_utf8_lossy(name).into_owned()),
                (0x87, 4) => {
                    domains.push(IpAddr::from(<[u8; 4]>::try_from(name).ok()?).to_string())
                }
                (0x87, 16) => {
                    domains.push(IpAddr::from(<[u8; 16]>::try_from(name).ok()?).to_string())
                }
                _ => {}
            }
        }
        return Some(domains);
    }
    None
}

pub(super) fn certificate_entries(der: &[u8], entries: &mut Vec<Entry>) -> Result<()> {
    use sha2::{Digest, Sha256};
    ensure!(der.len() <= 128 * 1024, "证书数据过大");
    let mut remaining = der;
    let (tag, mut certificate) = field(&mut remaining)?;
    ensure!(tag == 0x30 && remaining.is_empty(), "证书外层格式无效");
    let (_, mut body) = field(&mut certificate)?;
    let mut serial = field(&mut body)?;
    if serial.0 == 0xa0 {
        serial = field(&mut body)?;
    }
    ensure!(serial.0 == 2, "证书序列号格式无效");
    let _ = field(&mut body)?;
    let (_, issuer) = field(&mut body)?;
    let (_, mut validity) = field(&mut body)?;
    let before = field(&mut validity)?;
    let after = field(&mut validity)?;
    let (_, subject) = field(&mut body)?;
    entries.push(certificate_name_entry("证书主体", subject)?);
    entries.push(certificate_name_entry("签发者", issuer)?);
    if let Some(names) = alternative_names(body)
        && !names.is_empty()
    {
        let shown = names
            .iter()
            .take(8)
            .map(|name| bounded(name, 160))
            .collect::<Vec<_>>();
        let total = names.len();
        entries.push(if total > shown.len() {
            Entry::ok("适用域名", format!("{}（共 {total} 个）", shown.join("、")))
                .with_english_detail(format!("{} ({total} in total)", shown.join(", ")))
        } else {
            Entry::ok("适用域名", shown.join("、")).with_english_detail(shown.join(", "))
        });
    }
    entries.push(match (certificate_time(before), certificate_time(after)) {
        (Some(before), Some(after)) => {
            let period = format!(
                "{} ～ {}",
                before.format("%Y-%m-%d"),
                after.format("%Y-%m-%d")
            );
            let days = (after - chrono::Utc::now().naive_utc()).num_days();
            if days < 0 {
                Entry::ok("有效期（UTC）", format!("{period} · 已过期"))
                    .with_english_detail(format!("{period} · Expired"))
            } else {
                Entry::ok("有效期（UTC）", format!("{period} · 剩余 {days} 天"))
                    .with_english_detail(format!("{period} · {days} days left"))
            }
        }
        _ => Entry::ok(
            "有效期（UTC）",
            format!(
                "{} ～ {}",
                bounded(std::str::from_utf8(before.1)?, 32),
                bounded(std::str::from_utf8(after.1)?, 32)
            ),
        ),
    });
    entries.push(Entry::ok(
        "证书 SHA256",
        crate::file_hash::hex(Sha256::digest(der)),
    ));
    Ok(())
}
