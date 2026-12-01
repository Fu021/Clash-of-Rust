//! Release discovery tolerates unavailable API domains and stale proxy routes.
use super::*;
#[cfg(test)]
use crate::network::routes;
use crate::network::{Route, available_routes, request_error};
use clash_client_core::update::metadata::{self, API, Endpoints, REQUEST_TIMEOUT};

const LATEST_URL: &str = "https://github.com/Fu021/Clash-of-Rust/releases/latest";

pub(super) async fn check(
    port: Option<crate::network::DownloadPorts>,
    include_prereleases: bool,
) -> Result<Check<Available>> {
    // Reading settings does not change the desktop proxy, and an unavailable
    // desktop settings service must not prevent the other routes from working.
    let routes = available_routes(port, "https");
    let source = UpdateSource::installed();
    clash_client_core::update::retry_check(|| {
        check_once_channel(
            &routes,
            API,
            LATEST_URL,
            crate::VERSION,
            include_prereleases,
            source,
        )
    })
    .await
}

#[cfg(test)]
async fn check_once(
    routes: &[Route],
    api: &str,
    latest: &str,
    current: &str,
) -> Result<Option<Available>> {
    let endpoints = Endpoints {
        latest: api,
        first_page: api,
    };
    Ok(check_once_channel(
        routes,
        endpoints,
        latest,
        current,
        false,
        UpdateSource::Standard,
    )
    .await?
    .available)
}
async fn check_once_channel(
    routes: &[Route],
    endpoints: Endpoints<'_>,
    latest: &str,
    current: &str,
    include_prereleases: bool,
    source: UpdateSource,
) -> Result<Check<Available>> {
    let (stable, latest_route) = tokio::time::timeout(
        Duration::from_secs(42),
        discover_stable(routes, endpoints, latest),
    )
    .await
    .context("更新检查超时，请检查代理或稍后重试")??;
    let arch_missing = source == UpdateSource::ArchRelease
        && latest_route.is_none()
        && stable
            .as_ref()
            .is_some_and(|release| !has_arch_package(release));
    let (mut releases, preview_incomplete) = endpoints
        .candidates(routes, stable, include_prereleases, arch_missing)
        .await?;
    if source == UpdateSource::ArchRelease {
        releases.retain(|release| {
            (latest_route.is_some() && !release.is_preview()) || has_arch_package(release)
        });
    }
    let Some(mut available) = newest_channel(releases, current, include_prereleases, source)?
    else {
        return Ok(Check {
            available: None,
            preview_incomplete,
        });
    };
    if let Some(route) = latest_route
        && !available.preview
        && source.package_name(&available.version).is_some()
    {
        // A redirect only identifies the version. Probe both required assets
        // before publishing a downloadable update to the UI.
        available.package =
            tokio::time::timeout(REQUEST_TIMEOUT, latest_package(&available, &route, source))
                .await
                .context("安装包信息查询超时")??;
    }
    if source == UpdateSource::ArchRelease && available.package.is_none() {
        return Ok(Check {
            available: None,
            preview_incomplete,
        });
    }
    if source.package_name(&available.version).is_some() && available.package.is_none() {
        bail!(
            "版本 {} 缺少本平台安装包或校验文件，请稍后重试或访问 {}",
            available.version,
            available.url
        );
    }
    Ok(Check {
        available: Some(available),
        preview_incomplete,
    })
}

fn has_arch_package(release: &Release) -> bool {
    release.version().is_ok_and(|version| {
        package(release, &version.to_string(), UpdateSource::ArchRelease).is_some()
    })
}

#[cfg(test)]
async fn discover(
    routes: &[Route],
    api: &str,
    latest: &str,
    current: &str,
) -> Result<(Option<Available>, Option<Route>)> {
    let (stable, route) = discover_stable(
        routes,
        Endpoints {
            latest: api,
            first_page: api,
        },
        latest,
    )
    .await?;
    Ok((
        newest_channel(stable, current, false, UpdateSource::Standard)?,
        route,
    ))
}
async fn discover_stable(
    routes: &[Route],
    endpoints: Endpoints<'_>,
    latest: &str,
) -> Result<(Option<Release>, Option<Route>)> {
    let api_error = match endpoints.stable(routes).await {
        Ok(release) => return Ok((Some(release), None)),
        Err(error) => error,
    };
    let mut latest_error = None;
    for route in routes {
        let result = async {
            let response = metadata::client(route)?
                .get(latest)
                .header(reqwest::header::CACHE_CONTROL, "no-cache")
                .send()
                .await
                .map_err(|error| request_error(error, "Release 订阅"))?;
            latest_response(response).await
        }
        .await;
        match result {
            Ok(available) => return Ok((available, Some(route.clone()))),
            Err(error) => {
                if latest_error.is_none() {
                    latest_error = Some(error.to_string());
                }
            }
        }
    }
    bail!(
        "{}；{}（已尝试可用代理和直连）",
        api_error,
        latest_error.unwrap_or_default()
    );
}

// GitHub's /releases/latest excludes drafts and prereleases. Atom entries do
// not expose the prerelease flag, so they cannot safely select stable updates.
async fn latest_response(response: reqwest::Response) -> Result<Option<Release>> {
    if !response.status().is_redirection() {
        metadata::read(response).await?;
        bail!("Release 订阅格式无效");
    }
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .context("Release 订阅格式无效")?;
    release_from_redirect(location)
}

fn release_from_redirect(location: &str) -> Result<Option<Release>> {
    let base = Url::parse(RELEASES_URL).expect("constant release URL");
    let url = base.join(location).context("Release 订阅格式无效")?;
    // With no stable release, GitHub can redirect back to the release list.
    if url.as_str() == RELEASES_URL {
        return Ok(None);
    }
    let prefix = format!("{RELEASES_URL}/tag/");
    let tag = url
        .as_str()
        .strip_prefix(&prefix)
        .context("Release 订阅格式无效")?;
    let release = Release {
        tag_name: tag.to_owned(),
        draft: false,
        prerelease: false,
        assets: Vec::new(),
    };
    Ok((!release.is_preview()).then_some(release))
}

async fn latest_package(
    available: &Available,
    route: &Route,
    source: UpdateSource,
) -> Result<Option<Package>> {
    let Some(name) = source.package_name(&available.version) else {
        return Ok(None);
    };
    let tag = available
        .url
        .strip_prefix(&format!("{RELEASES_URL}/tag/"))
        .context("Release 地址无效")?;
    let base = format!("{RELEASES_URL}/download/{tag}/{name}");
    let client = download_client_via(route.proxy.as_deref(), REQUEST_TIMEOUT)?;
    let optional = source == UpdateSource::ArchRelease;
    let sidecar = format!("{base}.sha256");
    let Some(size) = asset_size(&client, &base, PACKAGE_LIMIT, optional).await? else {
        return Ok(None);
    };
    if asset_size(&client, &sidecar, CHECKSUM_LIMIT as u64, optional)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    Ok(Some(Package {
        asset: Asset {
            name,
            size,
            digest: None,
        },
        url: base,
        checksum_url: sidecar,
    }))
}

async fn asset_size(client: &Client, url: &str, limit: u64, optional: bool) -> Result<Option<u64>> {
    // Read one byte (or only headers when a server ignores Range), never the
    // installer body. Redirects retain the download client's host restrictions.
    let response = client
        .get(url)
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await
        .map_err(|error| request_error(error, "安装包信息"))?;
    let size = match response.status() {
        StatusCode::NOT_FOUND if optional => return Ok(None),
        StatusCode::OK => response.content_length(),
        StatusCode::PARTIAL_CONTENT => response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("bytes 0-0/"))
            .and_then(|total| total.parse().ok()),
        status => bail!("安装包信息返回 HTTP {status}"),
    }
    .context("无法读取安装包大小")?;
    if size == 0 || size > limit {
        bail!("安装包大小无效");
    }
    Ok(Some(size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn latest_release(location: &str, current: &str) -> Result<Option<Available>> {
        newest_channel(
            release_from_redirect(location)?,
            current,
            false,
            UpdateSource::Standard,
        )
    }

    #[tokio::test]
    async fn check_refetches_missing_package_and_checksum_instead_of_publishing_broken_update() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/releases", listener.local_addr().unwrap());
        let name = package_name("0.6.3").expect("CI desktop platform");
        let mut assets = ["linux-amd64.deb", "linux-arm64.deb", "linux-x86_64.rpm"]
            .into_iter()
            .map(|suffix| format!("Clash-of-Rust-0.6.3-{suffix}"))
            .filter(|candidate| candidate != &name)
            .flat_map(|candidate| {
                [
                    serde_json::json!({"name":candidate,"size":42}),
                    serde_json::json!({"name":format!("{candidate}.sha256"),"size":64}),
                ]
            })
            .collect::<Vec<_>>();
        let missing_package = assets.clone();
        assets.push(serde_json::json!({"name":name,"size":42}));
        let missing_checksum = assets.clone();
        assets.push(serde_json::json!({"name":format!("{name}.sha256"),"size":64}));
        let bodies = [missing_package, missing_checksum, assets].map(|assets| {
            serde_json::json!({
                "tag_name":"v0.6.3","draft":false,"prerelease":false,"assets":assets
            })
            .to_string()
        });
        let server = tokio::spawn(async move {
            for body in bodies {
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
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
        });
        let routes = routes(None, None);
        let result = clash_client_core::update::retry_check(|| {
            check_once(&routes, &endpoint, &endpoint, "0.6.1")
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result.version, "0.6.3");
        assert_eq!(result.package.unwrap().asset.name, name);
        server.await.unwrap();
    }

    async fn server(
        status: &str,
        body: &[u8],
        extra: &str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let wire = [
            format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}\r\n",
                body.len()
            )
            .as_bytes(),
            body,
        ]
        .concat();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 8192];
            let count = socket.read(&mut request).await.unwrap();
            socket.write_all(&wire).await.unwrap();
            String::from_utf8_lossy(&request[..count]).into_owned()
        });
        (address, task)
    }

    #[tokio::test]
    async fn managed_install_discovers_versions_independently_of_assets() {
        let name = package_name("0.8.0").expect("CI desktop platform");
        let stable = serde_json::json!({
            "tag_name":"v0.8.0","draft":false,"prerelease":false,"assets":[
                {"name":name,"size":42},
                {"name":format!("{name}.sha256"),"size":64}
            ]
        })
        .to_string();
        let releases = serde_json::json!([
            {"tag_name":"v0.9.0-dev.1","draft":false,"prerelease":true},
            {"tag_name":"v0.9.0","draft":false,"prerelease":false}
        ])
        .to_string();
        for (manager, preview, version) in [
            ("dnf", false, "0.8.0"),
            ("zypper", true, "0.9.0-dev.1"),
            ("pacman", false, "0.8.0"),
        ] {
            let (api, task) = server("200 OK", stable.as_bytes(), "").await;
            let (page, page_task) = server("200 OK", releases.as_bytes(), "").await;
            let check = check_once_channel(
                &routes(None, None),
                Endpoints {
                    latest: &api,
                    first_page: &page,
                },
                &api,
                "0.7.0",
                preview,
                UpdateSource::External(manager),
            )
            .await
            .unwrap();
            assert!(!check.preview_incomplete);
            let offer = check.available.unwrap();
            assert_eq!(offer.version, version);
            assert_eq!(offer.preview, preview);
            assert_eq!(offer.package_manager, Some(manager));
            assert!(offer.package.is_none());
            task.await.unwrap();
            if preview {
                page_task.await.unwrap();
            } else {
                page_task.abort();
                assert!(page_task.await.unwrap_err().is_cancelled());
            }
        }
    }

    #[tokio::test]
    async fn failed_preview_check_keeps_the_verified_stable_installer() {
        let name = package_name("0.8.0").expect("CI desktop platform");
        let stable = serde_json::json!({
            "tag_name":"v0.8.0","draft":false,"prerelease":false,"assets":[
                {"name":name,"size":42},
                {"name":format!("{name}.sha256"),"size":64}
            ]
        })
        .to_string();
        let (api, latest_task) = server("200 OK", stable.as_bytes(), "").await;
        let (page, preview_task) = server("429 Too Many Requests", b"", "").await;
        let check = check_once_channel(
            &routes(None, None),
            Endpoints {
                latest: &format!("{api}/releases/latest"),
                first_page: &format!("{page}/releases?per_page=10"),
            },
            &api,
            "0.7.0",
            true,
            UpdateSource::Standard,
        )
        .await
        .unwrap();
        assert!(check.preview_incomplete);
        let mut state = State::default();
        state.finish_check(Ok(check));
        assert!(!state.available.as_ref().unwrap().preview);
        assert_eq!(
            state
                .available
                .as_ref()
                .unwrap()
                .package
                .as_ref()
                .unwrap()
                .asset
                .name,
            name
        );
        assert!(state.status.contains("预发布检查未完成"));
        assert!(
            state
                .status_in(clash_client_core::config::Language::English)
                .contains("Pre-release check incomplete")
        );
        assert!(
            latest_task
                .await
                .unwrap()
                .starts_with("GET /releases/latest HTTP/1.1")
        );
        assert!(
            preview_task
                .await
                .unwrap()
                .starts_with("GET /releases?per_page=10 HTTP/1.1")
        );
    }

    #[tokio::test]
    async fn official_arch_checks_only_releases_with_a_native_package_and_checksum() {
        let name = "Clash-of-Rust-0.8.0-linux-x86_64.pkg.tar.zst";
        let releases = serde_json::json!([
            {"tag_name":"v0.8.2","draft":false,"prerelease":false,"assets":[
                {"name":"Clash-of-Rust-0.8.2-linux-x86_64.pkg.tar.zst","size":42}
            ]},
            {"tag_name":"v0.8.1","draft":false,"prerelease":false,"assets":[
                {"name":"Clash-of-Rust-0.8.1-linux-amd64.deb","size":42},
                {"name":"Clash-of-Rust-0.8.1-linux-amd64.deb.sha256","size":64}
            ]},
            {"tag_name":"v0.8.0","draft":false,"prerelease":false,"assets":[
                {"name":name,"size":42},
                {"name":format!("{name}.sha256"),"size":64}
            ]}
        ]);
        let (api, task) = server("200 OK", releases[0].to_string().as_bytes(), "").await;
        let (page, page_task) = server("200 OK", releases.to_string().as_bytes(), "").await;
        let offer = check_once_channel(
            &routes(None, None),
            Endpoints {
                latest: &api,
                first_page: &page,
            },
            &api,
            "0.7.0",
            false,
            UpdateSource::ArchRelease,
        )
        .await
        .unwrap()
        .available
        .unwrap();
        assert_eq!(offer.version, "0.8.0");
        assert!(offer.package_manager.is_none());
        assert_eq!(offer.package.unwrap().asset.name, name);
        task.await.unwrap();
        page_task.await.unwrap();
    }

    #[tokio::test]
    async fn managed_install_fallback_only_requests_the_release_version() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let routes = [Route {
            label: "fixture",
            proxy: Some(format!("http://{}", listener.local_addr().unwrap())),
        }];
        let task = tokio::spawn(async move {
            let redirect = format!("Location: {RELEASES_URL}/tag/v0.8.0\r\n");
            for (path, status, headers) in [
                ("releases", "403 Forbidden", ""),
                ("latest", "302 Found", &redirect),
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 8192];
                let count = socket.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..count]);
                assert!(
                    request.starts_with(&format!("GET http://fixture.invalid/{path} HTTP/1.1"))
                );
                socket
                    .write_all(
                        format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n{headers}\r\n")
                            .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
        });
        let offer = check_once_channel(
            &routes,
            Endpoints {
                latest: "http://fixture.invalid/releases",
                first_page: "http://fixture.invalid/unused",
            },
            "http://fixture.invalid/latest",
            "0.7.0",
            false,
            UpdateSource::External("dnf"),
        )
        .await
        .unwrap()
        .available
        .unwrap();
        assert_eq!(offer.version, "0.8.0");
        assert_eq!(offer.package_manager, Some("dnf"));
        assert!(offer.package.is_none());
        task.await.unwrap();
    }

    #[test]
    fn latest_accepts_only_our_stable_release_tag_redirects() {
        for location in [
            format!("{RELEASES_URL}/tag/v0.4.9"),
            "/Fu021/Clash-of-Rust/releases/tag/v0.4.9".into(),
        ] {
            let available = latest_release(&location, "0.4.7").unwrap().unwrap();
            assert_eq!(available.version, "0.4.9");
            assert!(!available.preview);
            assert!(available.package.is_none());
            assert!(latest_release(&location, "0.4.9").unwrap().is_none());
            for current in ["0.4.10", "0.999.0", "0.999.0-fix.1.local"] {
                assert_eq!(
                    latest_release(&location, current).unwrap().unwrap().version,
                    "0.4.9"
                );
            }
        }
        assert!(latest_release(RELEASES_URL, "0.4.7").unwrap().is_none());
        assert!(
            latest_release(&format!("{RELEASES_URL}/tag/v0.5.0-beta.1"), "0.4.7")
                .unwrap()
                .is_none()
        );
        for location in [
            "https://evil.invalid/releases/tag/v99.0.0",
            "https://github.com/other/project/releases/tag/v99.0.0",
        ] {
            assert!(latest_release(location, "0.4.7").is_err());
        }
    }

    #[tokio::test]
    async fn unavailable_core_falls_back_to_system_proxy_without_origin_dns() {
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_port = closed.local_addr().unwrap().port();
        drop(closed);
        let body = br#"{"tag_name":"v0.4.8","draft":false,"prerelease":false}"#;
        let (proxy, task) = server("200 OK", body, "").await;
        let route_list = routes(Some(closed_port), Some(proxy));
        let (available, latest_route) = discover(
            &route_list,
            "http://api.invalid/releases",
            "http://feed.invalid/",
            "0.4.7",
        )
        .await
        .unwrap();
        assert_eq!(available.unwrap().version, "0.4.8");
        assert!(latest_route.is_none());
        assert!(
            task.await
                .unwrap()
                .starts_with("GET http://api.invalid/releases HTTP/1.1")
        );
    }

    #[tokio::test]
    async fn partial_desktop_latest_response_does_not_hide_an_update_on_the_next_route() {
        let body = br#"{"tag_name":"v0.4.8","draft":false,"prerelease":false}"#;
        let range = format!("Content-Range: bytes 0-1/{}\r\n", body.len());
        let (proxy, proxy_task) = server("206 Partial Content", b"[]", &range).await;
        let (api, api_task) = server("200 OK", body, "").await;
        let route_list = routes(None, Some(proxy));
        let (available, latest_route) = discover(&route_list, &api, &api, "0.4.7").await.unwrap();
        assert_eq!(available.unwrap().version, "0.4.8");
        assert!(latest_route.is_none());
        assert!(proxy_task.await.unwrap().starts_with(&format!("GET {api}")));
        assert!(api_task.await.unwrap().starts_with("GET / HTTP/1.1"));
    }

    #[tokio::test]
    async fn blocked_api_uses_stable_redirect_and_reports_both_errors_if_unavailable() {
        let route_list = routes(None, None);
        let (api, api_task) = server("403 Forbidden", b"", "").await;
        let redirect = format!("Location: {RELEASES_URL}/tag/v0.4.8\r\n");
        let (feed, feed_task) = server("302 Found", b"", &redirect).await;
        let (available, latest_route) = discover(&route_list, &api, &feed, "0.4.7").await.unwrap();
        assert_eq!(available.unwrap().version, "0.4.8");
        assert!(latest_route.unwrap().proxy.is_none());
        api_task.await.unwrap();
        feed_task.await.unwrap();

        let (api, api_task) = server("429 Too Many Requests", b"", "").await;
        let (feed, feed_task) = server("502 Bad Gateway", b"", "").await;
        let error = discover(&route_list, &api, &feed, "0.4.7")
            .await
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("限制请求") && error.contains("502"));
        assert_eq!(
            localize_check_error(&error, clash_client_core::config::Language::English),
            "Direct: GitHub is temporarily rate limiting requests; retry later; GitHub returned HTTP 502 Bad Gateway (tried available proxies and direct connections)"
        );
        api_task.await.unwrap();
        feed_task.await.unwrap();
    }

    #[tokio::test]
    async fn fallback_never_accepts_a_preview_redirect_or_unverified_page() {
        for (status, body, headers, expected_none) in [
            (
                "302 Found",
                b"".as_slice(),
                format!("Location: {RELEASES_URL}/tag/v0.6.0-dev.1\r\n"),
                true,
            ),
            ("302 Found", b"".as_slice(), String::new(), false),
            (
                "200 OK",
                b"<html>Pre-release</html>".as_slice(),
                String::new(),
                false,
            ),
        ] {
            let (url, server) = server(status, body, &headers).await;
            let response = metadata::client(&Route {
                label: "直连",
                proxy: None,
            })
            .unwrap()
            .get(url)
            .send()
            .await
            .unwrap();
            let result = latest_response(response).await;
            if expected_none {
                assert!(result.unwrap().is_none());
            } else {
                assert!(result.is_err());
            }
            server.await.unwrap();
        }
    }

    #[tokio::test]
    async fn asset_probe_uses_range_total_and_rejects_missing_or_oversized_files() {
        let client = download_client_via(None, REQUEST_TIMEOUT).unwrap();
        for (status, extra, expected) in [
            (
                "206 Partial Content",
                "Content-Range: bytes 0-0/12345\r\n",
                Some(12345),
            ),
            ("200 OK", "", Some(1)),
            (
                "206 Partial Content",
                "Content-Range: bytes 0-0/*\r\n",
                None,
            ),
            (
                "206 Partial Content",
                "Content-Range: bytes 0-0/999999999\r\n",
                None,
            ),
            ("404 Not Found", "", None),
        ] {
            let (url, task) = server(status, b"x", extra).await;
            let result = asset_size(&client, &url, PACKAGE_LIMIT, false).await;
            match expected {
                Some(size) => assert_eq!(result.unwrap(), Some(size)),
                None => assert!(result.is_err()),
            }
            assert!(
                task.await
                    .unwrap()
                    .to_ascii_lowercase()
                    .contains("range: bytes=0-0")
            );
        }
        let (url, task) = server("404 Not Found", b"", "").await;
        assert!(
            asset_size(&client, &url, PACKAGE_LIMIT, true)
                .await
                .unwrap()
                .is_none()
        );
        task.await.unwrap();
    }

    #[tokio::test]
    async fn system_proxy_works_without_a_running_core() {
        let (proxy, task) = server(
            "200 OK",
            br#"{"tag_name":"v0.4.7","draft":false,"prerelease":false}"#,
            "",
        )
        .await;
        let (result, fallback) = discover(
            &routes(None, Some(proxy)),
            "http://api.invalid/releases",
            "http://feed.invalid/",
            "0.4.7",
        )
        .await
        .unwrap();
        assert!(result.is_none() && fallback.is_none());
        assert!(
            task.await
                .unwrap()
                .starts_with("GET http://api.invalid/releases HTTP/1.1")
        );
    }
}
