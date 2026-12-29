//! Release discovery and bounded, verified downloads for native hosts.
use anyhow::{Context, Result, bail, ensure};
use reqwest::Client;
use semver::Version;
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};
use tokio::io::AsyncWriteExt;
pub mod channel;
mod error;
pub mod metadata;
mod retry;
mod route;
pub mod schedule;
pub use error::{CheckErrorText, localize_check_error, localize_check_error_with};
pub use retry::check as retry_check;
pub use route::Observer as RouteObserver;
pub(crate) use route::{ObservedRoute, find as find_route};

use metadata::{API, CHECKSUM_LIMIT, Endpoints, PACKAGE_LIMIT, Release};

#[derive(Debug, Clone)]
pub struct Check<T> {
    pub available: Option<T>,
    pub preview_incomplete: bool,
}

impl<T> Check<T> {
    pub fn complete(available: Option<T>) -> Self {
        Self {
            available,
            preview_incomplete: false,
        }
    }

    pub fn require_available(self, language: crate::config::Language) -> Result<T> {
        self.available.context(if self.preview_incomplete {
            incomplete_preview(language)
        } else {
            language.text(
                "当前更新通道没有可安装的版本",
                "The current update channel has no installable version",
            )
        })
    }
}

pub fn incomplete_preview(language: crate::config::Language) -> &'static str {
    crate::messages::update_check_preview_incomplete(language)
}

#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub received: u64,
    pub total: u64,
    pub bytes_per_second: u64,
    pub route: &'static str,
    pub outbound: Option<std::sync::Arc<str>>,
}
impl Progress {
    pub fn routing(&self) -> String {
        self.routing_in(crate::config::Language::SimplifiedChinese)
    }

    pub fn routing_in(&self, language: crate::config::Language) -> String {
        use crate::messages;
        let route =
            crate::network::localized_route_label(self.route, language).unwrap_or(self.route);
        match self.outbound.as_deref() {
            Some(node) if node == "DIRECT" || node.starts_with("DIRECT → ") => {
                messages::download_route_progress_direct(language, node, route)
            }
            Some(node) => messages::download_route_progress_outbound(language, node, route),
            None => route.to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Package {
    pub version: String,
    pub preview: bool,
    pub name: String,
    pub size: u64,
    pub url: String,
    pub checksum_url: String,
    digest: Option<String>,
}
fn client(route: &crate::network::Route, timeout: Duration) -> Result<Client> {
    route
        .apply(
            crate::network::client_builder()
                .no_proxy()
                .user_agent(format!("Clash-of-Rust/{}", crate::VERSION))
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(30))
                .timeout(timeout)
                .redirect(metadata::installer_redirects()),
        )?
        .build()
        .context("无法创建更新连接")
}
async fn bounded(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    ensure!(
        response.status().is_success(),
        "更新服务器返回 HTTP {}",
        response.status()
    );
    crate::download::require_complete_response(&response)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= limit, "更新信息超过大小限制");
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
#[cfg(test)]
fn select(releases: Vec<Release>, current: &str, suffix: &str) -> Result<Option<Package>> {
    select_channel(releases, current, suffix, false)
}
fn select_channel(
    releases: Vec<Release>,
    current: &str,
    suffix: &str,
    include_prereleases: bool,
) -> Result<Option<Package>> {
    let current = Version::parse(current)?;
    ensure!(
        suffix
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c)),
        "安装包平台无效"
    );
    let release = channel::select(releases, &current, include_prereleases, |release| {
        (&release.tag_name, release.draft, release.prerelease)
    });
    if let Some((version, release)) = release {
        if suffix.starts_with("android-")
            && suffix.ends_with(".apk")
            && version.cmp_precedence(&current).is_lt()
        {
            return Ok(None);
        }
        let name = format!("Clash-of-Rust-{version}-{suffix}");
        let asset = release
            .installer_asset(&name)
            .with_context(|| format!("版本 {version} 缺少本平台安装包或校验文件（{suffix}）"))?;
        let url = release.installer_url(&name);
        return Ok(Some(Package {
            preview: release.prerelease || !version.pre.is_empty(),
            version: version.to_string(),
            name,
            size: asset.size,
            checksum_url: format!("{url}.sha256"),
            url: url.into(),
            digest: asset.digest.clone(),
        }));
    }
    Ok(None)
}
pub async fn check(
    current: &str,
    suffix: &str,
    port: Option<crate::network::DownloadPorts>,
) -> Result<Option<Package>> {
    Ok(check_with_prereleases(current, suffix, port, false)
        .await?
        .available)
}
pub async fn check_with_prereleases(
    current: &str,
    suffix: &str,
    port: Option<crate::network::DownloadPorts>,
    include_prereleases: bool,
) -> Result<Check<Package>> {
    // Validate local arguments once; retry only the remote discovery operation.
    Version::parse(current).context("当前客户端版本号无效")?;
    ensure!(
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c)),
        "安装包平台无效"
    );
    let routes = crate::network::download_routes(port, None);
    retry_check(|| check_once_channel(current, suffix, &routes, API, include_prereleases)).await
}

#[cfg(test)]
async fn check_once(
    current: &str,
    suffix: &str,
    routes: &[crate::network::Route],
    endpoint: &str,
) -> Result<Option<Package>> {
    let endpoints = Endpoints {
        latest: endpoint,
        first_page: endpoint,
    };
    Ok(
        check_once_channel(current, suffix, routes, endpoints, false)
            .await?
            .available,
    )
}
async fn check_once_channel(
    current: &str,
    suffix: &str,
    routes: &[crate::network::Route],
    endpoints: Endpoints<'_>,
    include_prereleases: bool,
) -> Result<Check<Package>> {
    let stable = endpoints.stable(routes).await?;
    let (releases, preview_incomplete) = endpoints
        .candidates(routes, Some(stable), include_prereleases, false)
        .await?;
    Ok(Check {
        available: select_channel(releases, current, suffix, include_prereleases)?,
        preview_incomplete,
    })
}
fn checksum(bytes: &[u8], name: &str) -> Result<String> {
    metadata::sha256_sidecar(bytes, Some(name)).context("更新校验文件格式无效")
}
pub async fn download(
    package: &Package,
    port: Option<crate::network::DownloadPorts>,
    path: &Path,
    api: Option<&crate::api::Api>,
    progress: impl FnMut(Progress),
) -> Result<()> {
    let routes = crate::network::download_routes(port, None);
    download_via(package, &routes, path, api, progress).await
}

async fn download_via(
    package: &Package,
    routes: &[crate::network::Route],
    path: &Path,
    api: Option<&crate::api::Api>,
    mut progress: impl FnMut(Progress),
) -> Result<()> {
    ensure!(
        (1..=PACKAGE_LIMIT).contains(&package.size),
        "安装包大小无效"
    );
    let parent = path.parent().context("更新缓存路径无效")?;
    tokio::fs::create_dir_all(parent).await?;
    let mut errors = Vec::new();
    for (index, route) in routes.iter().enumerate() {
        let has_fallback = index + 1 < routes.len();
        for attempt in 0..2 {
            progress(Progress {
                total: package.size,
                route: route.label,
                ..Progress::default()
            });
            let result = async {
                let client = client(route, Duration::from_secs(30 * 60))?;
                let expected = checksum(
                    &bounded(
                        client
                            .get(&package.checksum_url)
                            .timeout(Duration::from_secs(30))
                            .send()
                            .await?,
                        CHECKSUM_LIMIT,
                    )
                    .await?,
                    &package.name,
                )?;
                if let Some(digest) = &package.digest {
                    ensure!(
                        digest == &format!("sha256:{expected}"),
                        "发布元数据与校验文件不一致"
                    );
                }
                let mut response = crate::download::response(client.get(&package.url)).await?;
                ensure!(
                    response.status().is_success(),
                    "安装包下载返回 HTTP {}",
                    response.status()
                );
                ensure!(
                    response
                        .content_length()
                        .is_none_or(|size| size == package.size),
                    "安装包大小与发布信息不一致"
                );
                let observer = RouteObserver::new(&response, api.cloned());
                let temporary = tempfile::NamedTempFile::new_in(parent)?;
                let file = tokio::fs::File::from_std(temporary.reopen()?);
                let mut file =
                    tokio::io::BufWriter::with_capacity(crate::download::BUFFER_CAPACITY, file);
                let mut watchdog = crate::download::Watchdog::new(crate::download::monitor_slow(
                    has_fallback,
                    attempt,
                ));
                let mut count = 0u64;
                let mut hash = Sha256::new();
                let mut last = std::time::Instant::now();
                let mut rate_started = last;
                let mut rate_received = 0;
                while let Some(chunk) = watchdog.chunk(&mut response).await? {
                    let chunk = chunk.as_ref();
                    count += chunk.len() as u64;
                    ensure!(
                        count <= package.size && count <= PACKAGE_LIMIT,
                        "安装包超过预期大小"
                    );
                    file.write_all(chunk).await?;
                    hash.update(chunk);
                    if count == chunk.len() as u64 || last.elapsed() >= Duration::from_millis(250) {
                        let elapsed = rate_started.elapsed().as_secs_f64();
                        progress(Progress {
                            received: count,
                            total: package.size,
                            bytes_per_second: ((count - rate_received) as f64 / elapsed.max(0.001))
                                as u64,
                            route: route.label,
                            outbound: observer.outbound(),
                        });
                        if elapsed >= 1.0 {
                            rate_started = std::time::Instant::now();
                            rate_received = count;
                        }
                        last = std::time::Instant::now();
                    }
                }
                ensure!(
                    count == package.size && crate::file_hash::hex(hash.finalize()) == expected,
                    "安装包大小或 SHA256 校验失败"
                );
                file.flush().await?;
                file.into_inner().sync_all().await?;
                crate::config::persist_file(temporary, path)?;
                progress(Progress {
                    received: count,
                    total: package.size,
                    bytes_per_second: ((count - rate_received) as f64
                        / rate_started.elapsed().as_secs_f64().max(0.001))
                        as u64,
                    route: route.label,
                    outbound: observer.outbound(),
                });
                Ok::<(), anyhow::Error>(())
            }
            .await;
            match result {
                Ok(()) => return Ok(()),
                Err(e) => {
                    let reconnect = crate::download::retry_same_route(&e, attempt);
                    errors.push(format!("{}：{e}", route.label));
                    if !reconnect {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    bail!("下载更新失败：{}", errors.join("；"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_download_routes_preserve_node_names_and_unknown_labels() {
        let mut progress = Progress {
            route: "内核代理",
            outbound: Some("东京 Node A".into()),
            ..Progress::default()
        };
        assert_eq!(progress.routing(), "内核代理 · 东京 Node A");
        assert_eq!(
            progress.routing_in(crate::config::Language::English),
            "Core proxy · 东京 Node A"
        );
        progress.outbound = Some("DIRECT".into());
        assert_eq!(
            progress.routing_in(crate::config::Language::English),
            "Core proxy · Direct (DIRECT)"
        );
        progress.route = "custom route";
        progress.outbound = None;
        assert_eq!(
            progress.routing_in(crate::config::Language::English),
            "custom route"
        );
    }
    #[tokio::test]
    async fn buffered_download_reconnects_after_interruption_and_flushes_verified_bytes() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let body = vec![42; 128 * 1024 + 3];
        let expected = crate::file_hash::hex(Sha256::digest(&body));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let sent = body.clone();
        let sidecar = expected.clone();
        let server = tokio::spawn(async move {
            for attempt in 0..2 {
                for (suffix, bytes) in [(".sha256", sidecar.as_bytes()), ("", sent.as_slice())] {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut request = [0; 8192];
                    let mut count = 0;
                    while !request[..count].ends_with(b"\r\n\r\n") {
                        let n = socket.read(&mut request[count..]).await.unwrap();
                        assert!(n > 0);
                        count += n;
                    }
                    assert!(
                        String::from_utf8_lossy(&request[..count])
                            .starts_with(&format!("GET /update.apk{suffix} HTTP/1.1"))
                    );
                    socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            bytes.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                    let bytes = if suffix.is_empty() && attempt == 0 {
                        &bytes[..1]
                    } else {
                        bytes
                    };
                    for part in bytes.chunks(1024) {
                        socket.write_all(part).await.unwrap();
                    }
                    socket.shutdown().await.unwrap();
                }
            }
        });
        let package = Package {
            version: "0.6.2".into(),
            preview: false,
            name: "update.apk".into(),
            size: body.len() as u64,
            url: format!("{base}/update.apk"),
            checksum_url: format!("{base}/update.apk.sha256"),
            digest: Some(format!("sha256:{expected}")),
        };
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("update.apk");
        let mut progress = Vec::new();
        download(&package, None, &path, None, |value| progress.push(value))
            .await
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert!(!path.with_extension("partial").exists());
        assert_eq!(progress.first().unwrap().received, 0);
        assert_eq!(
            progress.iter().filter(|value| value.received == 0).count(),
            2
        );
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
        let last = progress.last().unwrap();
        assert_eq!(last.received, package.size);
        assert_eq!(last.route, "系统网络");
        assert!(last.bytes_per_second > 0);
        server.await.unwrap();
    }
    #[test]
    fn stable_updates_match_platform_and_require_a_checksum() {
        let data = serde_json::json!([
            {"tag_name":"v0.6.0","draft":false,"prerelease":true,"assets":[]},
            {"tag_name":"v0.5.13","draft":false,"prerelease":false,"assets":[
                {"name":"Clash-of-Rust-0.5.13-android-arm64.apk","size":42,"digest":null},
                {"name":"Clash-of-Rust-0.5.13-android-arm64.apk.sha256","size":64,"digest":null}]}
        ]);
        let parse = || serde_json::from_value::<Vec<Release>>(data.clone()).unwrap();
        assert_eq!(
            select(parse(), "0.5.12-dev.1", "android-arm64.apk")
                .unwrap()
                .unwrap()
                .version,
            "0.5.13"
        );
        // A newer stable release with incomplete assets is retryable, not
        // evidence that the installed client is already up to date.
        assert!(select(parse(), "0.5.12", "android-x64.apk").is_err());
        assert!(
            select(parse(), "0.5.13", "android-arm64.apk")
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn android_channels_offer_newer_versions_without_returning_to_older_stable_packages() {
        let releases = serde_json::json!([
            {"tag_name":"v0.6.4-dev.2","draft":false,"prerelease":true,"assets":[
                {"name":"Clash-of-Rust-0.6.4-dev.2-android-arm64.apk","size":42},
                {"name":"Clash-of-Rust-0.6.4-dev.2-android-arm64.apk.sha256","size":64}]},
            {"tag_name":"v0.6.3","draft":false,"prerelease":false,"assets":[
                {"name":"Clash-of-Rust-0.6.3-android-arm64.apk","size":42},
                {"name":"Clash-of-Rust-0.6.3-android-arm64.apk.sha256","size":64}]},
            {"tag_name":"v0.6.2","draft":false,"prerelease":false,"assets":[
                {"name":"Clash-of-Rust-0.6.2-android-arm64.apk","size":42},
                {"name":"Clash-of-Rust-0.6.2-android-arm64.apk.sha256","size":64}]}
        ]);
        let parse = || serde_json::from_value::<Vec<Release>>(releases.clone()).unwrap();
        let preview = select_channel(parse(), "0.6.3", "android-arm64.apk", true)
            .unwrap()
            .unwrap();
        assert_eq!(preview.version, "0.6.4-dev.2");
        assert!(preview.preview);
        let stable = select_channel(parse(), "0.6.3-dev.1", "android-arm64.apk", false)
            .unwrap()
            .unwrap();
        assert_eq!(stable.version, "0.6.3");
        assert!(!stable.preview);
        for current in ["0.6.4-dev.1", "0.999.0", "0.999.0-fix.1.local"] {
            for suffix in ["android-arm64.apk", "android-armv7.apk", "android-x64.apk"] {
                assert!(
                    select_channel(parse(), current, suffix, false)
                        .unwrap()
                        .is_none()
                );
            }
        }
        for current in ["0.999.0", "0.999.0-fix.1.local"] {
            assert!(
                select_channel(parse(), current, "android-arm64.apk", true)
                    .unwrap()
                    .is_none()
            );
        }
        assert!(select_channel(parse(), "0.6.2", "android-x64.apk", false).is_err());
        assert!(
            select_channel(parse(), "0.6.3", "android-arm64.apk", false)
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn checksum_sidecars_accept_our_formats_but_not_another_filename() {
        let digest = "a".repeat(64);
        for text in [digest.clone(), format!("{digest}  update.apk\n")] {
            assert_eq!(checksum(text.as_bytes(), "update.apk").unwrap(), digest);
        }
        assert!(checksum(format!("{digest}  other.apk").as_bytes(), "update.apk").is_err());
        assert!(checksum(b"not a digest", "update.apk").is_err());
    }

    #[tokio::test]
    async fn partial_checksum_restarts_the_download_on_the_next_route() {
        use crate::download::tests::serve_responses;

        let body = "verified APK fixture";
        let expected = crate::file_hash::hex(Sha256::digest(body.as_bytes()));
        let full_checksum = format!("{expected}  update.apk\n");
        let package_wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes();
        let partial_checksum = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 64\r\nContent-Range: bytes 0-63/{}\r\nConnection: close\r\n\r\n{expected}",
            full_checksum.len()
        )
        .into_bytes();
        let (proxy, proxy_task) =
            serve_responses(vec![partial_checksum, package_wire.clone()]).await;
        let (origin, origin_task) = serve_responses(vec![
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{full_checksum}",
                full_checksum.len()
            )
            .into_bytes(),
            package_wire,
        ])
        .await;
        let package = Package {
            version: "0.6.3".into(),
            preview: false,
            name: "update.apk".into(),
            size: body.len() as u64,
            url: format!("{origin}/update.apk"),
            checksum_url: format!("{origin}/update.apk.sha256"),
            digest: Some(format!("sha256:{expected}")),
        };
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(&package.name);
        let routes = crate::network::routes(None, Some(proxy));
        let mut attempts = Vec::new();
        download_via(&package, &routes, &path, None, |progress| {
            if progress.received == 0 {
                attempts.push(progress.route);
            }
        })
        .await
        .unwrap();
        assert_eq!(attempts, [routes[0].label, routes[1].label]);
        assert_eq!(std::fs::read_to_string(path).unwrap(), body);
        origin_task.await.unwrap();
        proxy_task.abort();
        assert!(proxy_task.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn partial_android_latest_response_does_not_hide_an_update_on_the_next_route() {
        use crate::download::tests::serve_responses;

        let name = "Clash-of-Rust-0.6.3-android-arm64.apk";
        let body = serde_json::json!({
            "tag_name": "v0.6.3", "draft": false, "prerelease": false,
            "assets": [
                {"name": name, "size": 42},
                {"name": format!("{name}.sha256"), "size": 64}
            ]
        })
        .to_string();
        let (proxy, proxy_task) = serve_responses(vec![
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 2\r\nContent-Range: bytes 0-1/{}\r\n\r\n[]",
                body.len()
            )
            .into_bytes(),
        ])
        .await;
        let (endpoint, origin_task) = serve_responses(vec![
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes(),
        ])
        .await;
        let routes = crate::network::routes(None, Some(proxy));
        let package = check_once("0.6.2", "android-arm64.apk", &routes, &endpoint)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(package.version, "0.6.3");
        assert_eq!(package.name, name);
        proxy_task.await.unwrap();
        origin_task.await.unwrap();
    }

    #[tokio::test]
    async fn checks_one_preview_page_before_offering_an_android_update() {
        use crate::download::tests::serve_responses;

        let release = |version: &str, prerelease: bool, draft: bool| {
            let name = format!("Clash-of-Rust-{version}-android-arm64.apk");
            serde_json::json!({
                "tag_name": format!("v{version}"), "draft": draft, "prerelease": prerelease,
                "assets": [
                    {"name": name, "size": 42},
                    {"name": format!("{name}.sha256"), "size": 64}
                ]
            })
        };
        let wire = |body: serde_json::Value| {
            let body = body.to_string();
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\nLink: <http://127.0.0.1:1/releases?page=2>; rel=\"next\"\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
        };
        let page = wire(serde_json::json!([
            release("0.7.0-dev.3", true, false),
            release("0.7.0-dev.10", false, false),
            release("0.9.0-dev.1", true, true),
            release("0.8.0", false, false)
        ]));
        let oversized = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            metadata::RESPONSE_LIMIT + 1
        )
        .into_bytes();
        for (current, extra, expected, incomplete) in [
            ("0.6.2", None, Some(("0.6.3", false)), false),
            ("0.6.2", Some(oversized.clone()), None, true),
            (
                "0.6.2",
                Some(page.clone()),
                Some(("0.7.0-dev.10", true)),
                false,
            ),
            ("0.7.0-dev.10", Some(page), None, false),
            (
                "0.6.2",
                Some(wire(serde_json::json!([]))),
                Some(("0.6.3", false)),
                false,
            ),
            ("0.6.3", Some(oversized), None, true),
        ] {
            let include_prereleases = extra.is_some();
            let responses = std::iter::once(wire(release("0.6.3", false, false)))
                .chain(extra)
                .collect();
            let (origin, server) = serve_responses(responses).await;
            let check = check_once_channel(
                current,
                "android-arm64.apk",
                &crate::network::routes(None, None),
                Endpoints {
                    latest: &format!("{origin}/releases/latest"),
                    first_page: &format!("{origin}/releases?per_page=10"),
                },
                include_prereleases,
            )
            .await
            .unwrap();
            assert_eq!(check.preview_incomplete, incomplete);
            assert_eq!(
                check
                    .available
                    .as_ref()
                    .map(|package| (package.version.as_str(), package.preview)),
                expected
            );
            server.await.unwrap();
        }
    }

    #[tokio::test]
    async fn check_refetches_after_http_errors_and_incomplete_newest_assets() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/releases", listener.local_addr().unwrap());
        let name = "Clash-of-Rust-0.6.3-android-arm64.apk";
        let package = serde_json::json!({"name":name,"size":42});
        let sidecar = serde_json::json!({"name":format!("{name}.sha256"),"size":64});
        let bodies = [vec![], vec![package.clone()], vec![package, sidecar]].map(|assets| {
            serde_json::json!({
                "tag_name":"v0.6.3","draft":false,"prerelease":false,"assets":assets
            })
            .to_string()
        });
        let server = tokio::spawn(async move {
            for (status, body) in [
                ("503 Service Unavailable", String::new()),
                ("200 OK", bodies[0].clone()),
                ("200 OK", bodies[1].clone()),
                ("200 OK", bodies[2].clone()),
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = [0; 8192];
                let mut count = 0;
                while !bytes[..count].ends_with(b"\r\n\r\n") {
                    let n = socket.read(&mut bytes[count..]).await.unwrap();
                    assert!(n > 0);
                    count += n;
                }
                let request = String::from_utf8_lossy(&bytes[..count]).to_ascii_lowercase();
                assert!(request.starts_with("get /releases http/1.1"));
                assert!(request.contains("cache-control: no-cache"));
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
        let routes = crate::network::routes(None, None);
        let package = retry_check(|| check_once("0.6.1", "android-arm64.apk", &routes, &endpoint))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(package.version, "0.6.3");
        assert_eq!(package.name, name);
        assert_eq!(package.checksum_url, format!("{}.sha256", package.url));
        server.await.unwrap();
    }

    #[test]
    fn incomplete_newest_release_does_not_fall_back_to_an_older_installer() {
        let name = "Clash-of-Rust-0.6.3-android-arm64.apk";
        for assets in [
            serde_json::json!([]),
            serde_json::json!([{"name":name,"size":42}]),
            serde_json::json!([
                {"name":name,"size":42},
                {"name":name,"size":42},
                {"name":format!("{name}.sha256"),"size":64}
            ]),
        ] {
            let releases = serde_json::json!([
                {"tag_name":"v0.6.3","draft":false,"prerelease":false,"assets":assets},
                {"tag_name":"v0.6.2","draft":false,"prerelease":false,"assets":[
                    {"name":"Clash-of-Rust-0.6.2-android-arm64.apk","size":42},
                    {"name":"Clash-of-Rust-0.6.2-android-arm64.apk.sha256","size":64}
                ]}
            ]);
            let result = select(
                serde_json::from_value(releases).unwrap(),
                "0.6.1",
                "android-arm64.apk",
            );
            assert!(result.unwrap_err().to_string().contains("0.6.3"));
        }
    }
}
