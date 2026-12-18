//! Bounded subscription downloads using the same routes as client updates.
use crate::network::{Route, request_error};
use anyhow::{Context, Result, bail};
use reqwest::{Client, Url, header};
use std::time::Duration;
mod compatibility;
mod info;
pub mod schedule;
pub use info::{SummaryPart, summary, summary_parts};

const LIMIT: usize = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UpdateFailure {
    #[serde(default)]
    pub critical: bool,
    pub revision: u64,
    pub message: String,
}

pub fn scheduled_failure(stage: &'static str, error: &anyhow::Error) -> (String, bool) {
    use crate::config::documents::{FailureDetails, Recovery};
    if let Some(recovery) = error.downcast_ref::<Recovery>() {
        let detail = FailureDetails::from_error(error)
            .map(|e| e.to_string())
            .unwrap_or_else(|| "配置提交失败".into());
        return (
            format!("订阅定时更新失败：{detail} · {recovery}"),
            recovery.critical(),
        );
    }
    let detail = if let Some(format) = format_notice(error) {
        format
    } else if let Some(io) = error.downcast_ref::<std::io::Error>() {
        match io.kind() {
            std::io::ErrorKind::PermissionDenied => "文件访问被拒绝，请检查权限",
            std::io::ErrorKind::NotFound => "找不到订阅文件",
            std::io::ErrorKind::StorageFull => "磁盘空间不足",
            _ => "订阅文件读写失败",
        }
        .to_owned()
    } else if stage == "download" {
        // download_routes emits route summaries, never response bodies.
        error.to_string()
    } else if stage == "prepare" {
        "读取订阅文件失败".into()
    } else {
        "订阅校验失败，请检查配置".into()
    };
    (
        format!("订阅定时更新失败，已保留原配置与运行状态：{detail}"),
        false,
    )
}

/// A safe, actionable message without response contents or subscription URLs.
pub fn format_notice(error: &anyhow::Error) -> Option<String> {
    incompatible_format(error).map(|error| error.to_string())
}

pub async fn download_routes(url: &Url, routes: &[Route]) -> Result<(String, Option<String>)> {
    let mut errors = Vec::new();
    let mut format_error = None;
    for (index, route) in routes.iter().enumerate() {
        let has_fallback = index + 1 < routes.len();
        for attempt in 0..2 {
            if attempt > 0 {
                crate::runtime::diagnostics::retry();
            }
            let retry_slow = crate::download::monitor_slow(has_fallback, attempt);
            match download_route(url, route, retry_slow).await {
                Ok(subscription) => return Ok(subscription),
                Err(error) => {
                    let reconnect = crate::download::retry_same_route(&error, attempt);
                    format_error = incompatible_format(&error).or(format_error);
                    errors.push(format!("{}：{error}", route.label));
                    if !reconnect {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    if let Some(error) = format_error {
        return Err(error.into());
    }
    bail!("{}（已尝试可用代理和直连）", errors.join("；"));
}

fn incompatible_format(error: &anyhow::Error) -> Option<compatibility::Incompatible> {
    error.downcast_ref::<compatibility::Incompatible>().copied()
}

async fn download_route(
    url: &Url,
    route: &Route,
    retry_slow: bool,
) -> Result<(String, Option<String>)> {
    let client = route
        .apply(
            crate::network::client_builder()
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(30)),
        )?
        .build()
        .context("无法创建订阅下载连接")?;
    tokio::time::timeout(
        Duration::from_secs(30),
        download_agent(&client, url, retry_slow),
    )
    .await
    .context("订阅下载超时")?
}

async fn download_agent(
    client: &Client,
    url: &Url,
    retry_slow: bool,
) -> Result<(String, Option<String>)> {
    let mut response = client
        .get(url.clone())
        .header(header::USER_AGENT, compatibility::USER_AGENT)
        .header(
            header::ACCEPT,
            "application/yaml, text/yaml, text/x-yaml, */*;q=0.1",
        )
        .send()
        .await
        .map_err(|error| request_error(error, "订阅下载"))?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let message = format!("订阅服务器返回 HTTP {status}");
        bail!(message);
    }
    crate::download::require_complete_response(&response)?;
    if response
        .content_length()
        .is_some_and(|size| size > LIMIT as u64)
    {
        bail!("订阅超过 10 MiB 限制");
    }
    let usage = response
        .headers()
        .get("subscription-userinfo")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let mut bytes = Vec::new();
    let mut watchdog = crate::download::Watchdog::new(retry_slow);
    while let Some(chunk) = watchdog
        .chunk(&mut response)
        .await
        .context("订阅下载失败")?
    {
        let chunk = chunk.as_ref();
        if chunk.len() > LIMIT.saturating_sub(bytes.len()) {
            bail!("订阅超过 10 MiB 限制");
        }
        bytes.extend_from_slice(chunk);
    }
    let raw = String::from_utf8(bytes).map_err(|_| compatibility::Incompatible::Format)?;
    // Captive portals and error pages can return HTTP 200. Try the next route
    // before allowing any caller to replace its cached subscription.
    compatibility::validate(&raw)?;
    Ok((raw, usage))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::routes;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn scheduled_rollback_reports_each_failed_target_without_provider_content() {
        use crate::config::{
            Language,
            documents::{ApplyStage, Recovery},
        };
        for (disk, runtime, reason) in [
            (false, true, "配置文件恢复失败"),
            (true, false, "原运行配置恢复失败"),
            (false, false, "均恢复失败"),
            (true, true, "已恢复旧配置"),
        ] {
            let error = anyhow::anyhow!("provider-secret")
                .context(ApplyStage::Reload)
                .context(Recovery::after_attempt(disk, runtime));
            let (message, critical) = scheduled_failure("apply", &error);
            assert_eq!(critical, !(disk && runtime));
            assert!(message.contains(reason), "{message}");
            assert!(!message.contains("provider-secret"));
            assert!(!message.contains("已保留"));
            assert!(crate::error_message::localize(&message, Language::English).is_ascii());
        }
    }

    async fn server(wire: Vec<u8>) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut chunk = [0; 1024];
                let count = socket.read(&mut chunk).await.unwrap();
                assert!(count > 0 && request.len() + count <= 8192);
                request.extend_from_slice(&chunk[..count]);
            }
            socket.write_all(&wire).await.unwrap();
            String::from_utf8(request).unwrap()
        });
        (url, task)
    }

    fn response() -> Vec<u8> {
        b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nsubscription-userinfo: upload=1; download=2; total=3\r\n\r\nproxies: []\n".to_vec()
    }

    fn response_body(body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    fn agent(request: &str) -> &str {
        request
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("user-agent")
                    .then(|| value.trim())
            })
            .unwrap()
    }

    #[tokio::test]
    async fn subscription_request_uses_unversioned_mihomo_aliases() {
        let (url, task) = server(response()).await;
        let url = Url::parse(&format!("{url}/private-subscription?token=secret")).unwrap();
        let (raw, usage) = download_routes(&url, &routes(None, None)).await.unwrap();
        assert_eq!(raw, "proxies: []\n");
        assert_eq!(usage.as_deref(), Some("upload=1; download=2; total=3"));
        let request = task.await.unwrap();
        assert!(request.starts_with("GET /private-subscription?token=secret HTTP/1.1"));
        assert_eq!(
            agent(&request),
            "clash.meta mihomo ClashMeta clash-verge ClashVerge ClashMetaForAndroid clash-of-rust"
        );
        assert!(request.contains("application/yaml"));
    }

    #[tokio::test]
    async fn partial_responses_keep_the_safe_cause_when_all_routes_fail() {
        let wire = b"HTTP/1.1 206 Partial Content\r\nContent-Length: 12\r\nContent-Range: bytes 0-11/29\r\n\r\nproxies: []\n";
        let (proxy, proxy_task) = server(wire.to_vec()).await;
        let (origin, origin_task) = server(wire.to_vec()).await;
        let url = Url::parse(&format!("{origin}/private-subscription?token=fixture")).unwrap();
        let error = download_routes(&url, &routes(None, Some(proxy)))
            .await
            .unwrap_err();
        let message = error.to_string();
        assert_eq!(message.matches("下载响应不完整（HTTP 206）").count(), 2);
        assert!(!message.contains("private-subscription"));
        assert!(!message.contains("token=fixture"));
        assert_eq!(
            crate::error_message::localize(&message, crate::config::Language::English),
            "System proxy: Incomplete download response (HTTP 206); Direct: Incomplete download response (HTTP 206) (tried available proxies and direct connections)"
        );
        assert_eq!(
            crate::error_message::localize(&message, crate::config::Language::SimplifiedChinese),
            message
        );
        proxy_task.await.unwrap();
        origin_task.await.unwrap();
    }

    #[tokio::test]
    async fn interrupted_subscription_reconnects_and_returns_only_the_complete_result() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for attempt in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 4096];
                assert!(socket.read(&mut request).await.unwrap() > 0);
                if attempt == 0 {
                    socket
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\npro")
                        .await
                        .unwrap();
                } else {
                    socket.write_all(&response()).await.unwrap();
                }
                socket.shutdown().await.unwrap();
            }
        });
        let url = Url::parse(&format!("http://{address}/config")).unwrap();
        let (raw, usage) = download_routes(&url, &routes(None, None)).await.unwrap();
        assert_eq!(raw, "proxies: []\n");
        assert_eq!(usage.as_deref(), Some("upload=1; download=2; total=3"));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn dummy_help_nodes_are_rejected_without_exposing_credentials() {
        let hints = "proxies: [{name: 当前Clash客户端不支持本机场协议, type: ss, server: 127.0.0.1, port: 1, cipher: aes-128-gcm, password: placeholder}]\n";
        let (url, task) = server(response_body(hints)).await;
        let url = Url::parse(&format!("{url}/private-subscription?token=secret")).unwrap();
        let error = download_routes(&url, &routes(None, None))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("兼容提示节点"));
        for secret in ["private-subscription", "secret", "placeholder"] {
            assert!(!error.contains(secret));
        }
        task.await.unwrap();
    }

    #[tokio::test]
    async fn authentication_rate_limits_and_server_errors_do_not_retry_the_agent() {
        for status in [400, 401, 403, 404, 406, 415, 422, 429, 500, 503] {
            let wire = format!("HTTP/1.1 {status} Test\r\nContent-Length: 0\r\n\r\n");
            let (url, task) = server(wire.into_bytes()).await;
            let error = download_routes(&Url::parse(&url).unwrap(), &routes(None, None))
                .await
                .unwrap_err()
                .to_string();
            assert!(error.contains(&format!("HTTP {status}")));
            assert!(!error.contains("Mihomo 兼容请求"));
            task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn unsupported_formats_return_one_safe_actionable_notice() {
        for body in [
            "vless://private-uuid@example.test:443#private-node",
            "dmxlc3M6Ly9maXh0dXJl",
            r#"{"outbounds":[{"type":"vless","password":"private-password"}]}"#,
            "proxies: [\npassword: private-password",
            "proxies: not-a-list",
            "proxy-providers: []",
        ] {
            let (url, task) = server(response_body(body)).await;
            let url = Url::parse(&format!("{url}/private-subscription?token=secret")).unwrap();
            let error = download_routes(&url, &routes(None, None))
                .await
                .unwrap_err();
            let notice = format_notice(&error.context("订阅更新失败，已保留原配置与运行状态"))
                .expect("format classification must survive the update context");
            assert!(notice.contains("Mihomo/Clash Meta YAML"));
            assert!(notice.contains("订阅格式不兼容"));
            for secret in ["private-", "token", "secret", "example.test"] {
                assert!(!notice.contains(secret), "{notice}");
            }
            task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn http_failure_is_not_reported_as_an_unsupported_format() {
        let (url, task) =
            server(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
        let error = download_routes(&Url::parse(&url).unwrap(), &routes(None, None))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("HTTP 403"));
        assert!(format_notice(&error).is_none());
        task.await.unwrap();
    }

    #[tokio::test]
    async fn unavailable_core_falls_back_to_system_proxy_with_usage_metadata() {
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        let (proxy, task) = server(response()).await;
        let url = Url::parse("http://subscription.invalid/config").unwrap();
        let (raw, usage) = download_routes(&url, &routes(Some(port), Some(proxy)))
            .await
            .unwrap();
        assert_eq!(raw, "proxies: []\n");
        assert_eq!(usage.as_deref(), Some("upload=1; download=2; total=3"));
        assert!(
            task.await
                .unwrap()
                .starts_with("GET http://subscription.invalid/config HTTP/1.1")
        );
    }

    #[tokio::test]
    async fn failed_proxy_falls_back_to_direct() {
        let (proxy, proxy_task) =
            server(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
        let (origin, origin_task) = server(response()).await;
        let url = Url::parse(&format!("{origin}/config")).unwrap();
        assert_eq!(
            download_routes(&url, &routes(None, Some(proxy)))
                .await
                .unwrap()
                .0,
            "proxies: []\n"
        );
        assert!(
            proxy_task
                .await
                .unwrap()
                .starts_with(&format!("GET {origin}/config HTTP/1.1"))
        );
        assert!(
            origin_task
                .await
                .unwrap()
                .starts_with("GET /config HTTP/1.1")
        );
    }

    #[tokio::test]
    async fn a_failed_node_can_fall_back_to_the_managed_direct_listener() {
        let (failed_proxy, failed_task) = server(
            b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        )
        .await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direct = listener.local_addr().unwrap().port();
        let direct_task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut greeting = [0; 2];
            socket.read_exact(&mut greeting).await.unwrap();
            assert_eq!(greeting[0], 5);
            let mut methods = vec![0; usize::from(greeting[1])];
            socket.read_exact(&mut methods).await.unwrap();
            assert!(methods.contains(&0));
            socket.write_all(&[5, 0]).await.unwrap();
            let mut header = [0; 5];
            socket.read_exact(&mut header).await.unwrap();
            assert_eq!(&header[..4], &[5, 1, 0, 3]);
            let mut destination = vec![0; usize::from(header[4])];
            socket.read_exact(&mut destination).await.unwrap();
            assert_eq!(destination.as_slice(), b"unreachable-origin.invalid");
            let mut port = [0; 2];
            socket.read_exact(&mut port).await.unwrap();
            assert_eq!(u16::from_be_bytes(port), 80);
            socket
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
                .await
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                socket.read_exact(&mut byte).await.unwrap();
                request.push(byte[0]);
                assert!(request.len() <= 8192);
            }
            socket.write_all(&response()).await.unwrap();
            String::from_utf8(request).unwrap()
        });
        let mixed = Url::parse(&failed_proxy).unwrap().port().unwrap();
        let routes = crate::network::download_routes(
            Some(crate::network::DownloadPorts { mixed, direct }),
            None,
        );
        let url = Url::parse("http://unreachable-origin.invalid/subscription").unwrap();
        let (raw, _) = download_routes(&url, &routes).await.unwrap();
        assert_eq!(raw, "proxies: []\n");
        assert!(
            failed_task
                .await
                .unwrap()
                .contains("unreachable-origin.invalid")
        );
        let request = direct_task.await.unwrap();
        assert!(request.starts_with("GET /subscription HTTP/1.1\r\n"));
        assert!(
            request
                .to_ascii_lowercase()
                .contains("host: unreachable-origin.invalid\r\n")
        );
    }

    #[tokio::test]
    async fn incomplete_oversized_and_non_utf8_subscriptions_are_rejected() {
        for (wire, incompatible) in [
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\npartial".to_vec(),
                false,
            ),
            (
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", LIMIT + 1).into_bytes(),
                false,
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n\xff".to_vec(),
                true,
            ),
        ] {
            let (url, task) = server(wire).await;
            let error = download_routes(&Url::parse(&url).unwrap(), &routes(None, None))
                .await
                .unwrap_err();
            assert_eq!(format_notice(&error).is_some(), incompatible);
            if !incompatible {
                assert!(error.to_string().contains("直连"));
            }
            task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn invalid_success_response_falls_back_to_a_valid_route() {
        for raw in ["", "<html>Sign in</html>", "proxies: ["] {
            let wire = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{raw}",
                raw.len()
            );
            let (proxy, proxy_task) = server(wire.into_bytes()).await;
            let (origin, origin_task) = server(response()).await;
            let (raw, usage) =
                download_routes(&Url::parse(&origin).unwrap(), &routes(None, Some(proxy)))
                    .await
                    .unwrap();
            assert_eq!(raw, "proxies: []\n");
            assert_eq!(usage.as_deref(), Some("upload=1; download=2; total=3"));
            proxy_task.await.unwrap();
            origin_task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn all_failed_routes_return_an_error_without_including_the_subscription_url() {
        let (proxy, proxy_task) =
            server(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
        let (origin, origin_task) =
            server(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
        let url = Url::parse(&format!("{origin}/private-subscription?token=secret")).unwrap();
        let error = download_routes(&url, &routes(None, Some(proxy)))
            .await
            .unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("订阅格式不兼容"));
        assert!(message.contains("Mihomo/Clash Meta YAML"));
        assert!(!message.contains("private-subscription") && !message.contains("secret"));
        proxy_task.await.unwrap();
        origin_task.await.unwrap();
    }
}
