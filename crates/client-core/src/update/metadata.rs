use crate::network::{Route, request_error};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Response, StatusCode, Url, header};
use serde::{Deserialize, de::DeserializeOwned};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const RELEASES: &str = "https://github.com/Fu021/Clash-of-Rust/releases";
pub const API: Endpoints<'static> = Endpoints {
    latest: "https://api.github.com/repos/Fu021/Clash-of-Rust/releases/latest",
    first_page: "https://api.github.com/repos/Fu021/Clash-of-Rust/releases?per_page=10",
};
pub const RESPONSE_LIMIT: usize = 2 * 1024 * 1024;
pub const PACKAGE_LIMIT: u64 = 512 * 1024 * 1024;
pub const CHECKSUM_LIMIT: usize = 1024;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const PAGE_SIZE: usize = 10;

#[derive(Clone, Copy)]
pub struct Endpoints<'a> {
    pub latest: &'a str,
    pub first_page: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn version(&self) -> Result<semver::Version, semver::Error> {
        semver::Version::parse(self.tag_name.strip_prefix('v').unwrap_or(&self.tag_name))
    }

    pub fn is_preview(&self) -> bool {
        self.prerelease || self.version().is_ok_and(|version| !version.pre.is_empty())
    }

    pub fn installer_asset(&self, name: &str) -> Option<&Asset> {
        let mut matches = self.assets.iter().filter(|asset| asset.name == name);
        let asset = matches.next()?;
        let checksum = format!("{name}.sha256");
        let mut sidecars = self.assets.iter().filter(|asset| asset.name == checksum);
        let sidecar = sidecars.next()?;
        ((1..=PACKAGE_LIMIT).contains(&asset.size)
            && (1..=CHECKSUM_LIMIT as u64).contains(&sidecar.size)
            && matches.next().is_none()
            && sidecars.next().is_none())
        .then_some(asset)
    }

    pub fn installer_url(&self, name: &str) -> Url {
        let mut url = Url::parse(RELEASES).expect("constant release URL");
        url.path_segments_mut()
            .expect("GitHub URL is hierarchical")
            .push("download")
            .push(&self.tag_name)
            .push(name);
        url
    }
}

impl Endpoints<'_> {
    pub async fn stable(self, routes: &[Route]) -> Result<Release> {
        fetch(routes, self.latest, |release: &Release| {
            ensure!(
                !release.draft && !release.is_preview() && release.version().is_ok(),
                "Release 信息格式无效"
            );
            Ok(())
        })
        .await
    }

    pub async fn candidates(
        self,
        routes: &[Route],
        stable: Option<Release>,
        include_prereleases: bool,
        allow_older_stable: bool,
    ) -> Result<(Vec<Release>, bool)> {
        let mut releases: Vec<_> = stable.into_iter().collect();
        if !include_prereleases && !allow_older_stable {
            return Ok((releases, false));
        }
        match self.page(routes).await {
            Ok(page) => {
                releases.extend(page.into_iter().filter(|release| {
                    if release.is_preview() {
                        include_prereleases
                    } else {
                        allow_older_stable
                    }
                }));
                Ok((releases, false))
            }
            // A stable offer can lead to a second install once the preview
            // list recovers. Wait until the selected channel can be checked.
            Err(_) if include_prereleases => Ok((Vec::new(), true)),
            Err(error) => Err(error),
        }
    }

    async fn page(self, routes: &[Route]) -> Result<Vec<Release>> {
        tokio::time::timeout(
            Duration::from_secs(18),
            fetch(routes, self.first_page, |page: &Vec<Release>| {
                ensure!(page.len() <= PAGE_SIZE, "Release 信息格式无效");
                Ok(())
            }),
        )
        .await
        .context("预发布检查超时")?
    }
}

pub fn sha256_sidecar(bytes: &[u8], optional_filename: Option<&str>) -> Option<String> {
    let mut words = std::str::from_utf8(bytes).ok()?.split_whitespace();
    let digest = words.next()?;
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    if let Some(name) = words.next()
        && (optional_filename != Some(name.trim_start_matches('*')) || words.next().is_some())
    {
        return None;
    }
    Some(digest.to_ascii_lowercase())
}

pub fn installer_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let url = attempt.url();
        if attempt.previous().len() < 5
            && url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "github.com"
                        | "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                )
            )
        {
            attempt.follow()
        } else {
            attempt.error("下载重定向地址无效")
        }
    })
}

pub fn client(route: &Route) -> Result<Client> {
    route
        .apply(
            crate::network::client_builder()
                .no_proxy()
                .user_agent(format!("Clash-of-Rust/{}", crate::VERSION))
                .connect_timeout(Duration::from_secs(5))
                .timeout(REQUEST_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none()),
        )?
        .build()
        .context("无法创建更新检查连接")
}

async fn fetch<T: DeserializeOwned>(
    routes: &[Route],
    endpoint: &str,
    validate: impl Fn(&T) -> Result<()>,
) -> Result<T> {
    let mut first_error = None;
    for route in routes {
        let result = async {
            let value = request(&client(route)?, endpoint).await?;
            validate(&value)?;
            Ok::<_, anyhow::Error>(value)
        }
        .await;
        match result {
            Ok(value) => return Ok(value),
            Err(error) => {
                first_error.get_or_insert_with(|| format!("{}：{error}", route.label));
            }
        }
    }
    bail!("{}", first_error.unwrap_or_default())
}

pub async fn request<T: DeserializeOwned>(client: &Client, endpoint: &str) -> Result<T> {
    let response = client
        .get(endpoint)
        .header(header::ACCEPT, "application/vnd.github+json")
        .header(header::CACHE_CONTROL, "no-cache")
        .send()
        .await
        .map_err(|error| request_error(error, "GitHub API"))?;
    serde_json::from_slice(&read(response).await?).context("Release 信息格式无效")
}

const RATE_LIMIT_SNIFF_LIMIT: usize = 4096;
const MAX_RATE_LIMIT_MINUTES: u64 = 180;

fn github_rate_limit_minutes(headers: &header::HeaderMap, now_unix: u64) -> Option<u64> {
    if let Some(seconds) = headers
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
    {
        let minutes = seconds.div_ceil(60);
        if (1..=MAX_RATE_LIMIT_MINUTES).contains(&minutes) {
            return Some(minutes);
        }
    }
    let reset = headers
        .get("x-ratelimit-reset")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())?;
    let seconds = reset.checked_sub(now_unix).filter(|seconds| *seconds > 0)?;
    let minutes = seconds.div_ceil(60);
    (1..=MAX_RATE_LIMIT_MINUTES)
        .contains(&minutes)
        .then_some(minutes)
}

fn format_rate_limit_error(minutes: Option<u64>) -> anyhow::Error {
    match minutes {
        Some(minutes) => anyhow::anyhow!("GitHub 暂时限制请求，请约 {minutes} 分钟后再试"),
        None => anyhow::anyhow!("GitHub 暂时限制请求，请稍后再试"),
    }
}

pub(crate) async fn check_github_response(mut response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let mut rate_limited = status == StatusCode::TOO_MANY_REQUESTS
        || (status == StatusCode::FORBIDDEN
            && (response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|remaining| remaining.as_bytes().trim_ascii() == b"0")
                || response.headers().contains_key(header::RETRY_AFTER)));
    if !rate_limited && status == StatusCode::FORBIDDEN {
        let mut snippet = Vec::new();
        while snippet.len() < RATE_LIMIT_SNIFF_LIMIT {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    let take = (RATE_LIMIT_SNIFF_LIMIT - snippet.len()).min(chunk.len());
                    snippet.extend_from_slice(&chunk[..take]);
                }
                Ok(None) | Err(_) => break,
            }
        }
        let body = String::from_utf8_lossy(&snippet).to_ascii_lowercase();
        rate_limited = body.contains("rate limit");
    }
    if rate_limited {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|duration| duration.as_secs());
        let minutes = now.and_then(|now| github_rate_limit_minutes(response.headers(), now));
        return Err(format_rate_limit_error(minutes));
    }
    bail!("GitHub 返回 HTTP {status}");
}

pub async fn read(response: Response) -> Result<Vec<u8>> {
    let mut response = check_github_response(response).await?;
    crate::download::require_complete_response(&response)?;
    ensure!(
        response
            .content_length()
            .is_none_or(|size| size <= RESPONSE_LIMIT as u64),
        "Release 响应超过 2 MiB 限制"
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| request_error(error, "Release 信息"))?
    {
        ensure!(
            chunk.len() <= RESPONSE_LIMIT - bytes.len(),
            "Release 响应超过 2 MiB 限制"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installers_require_one_valid_package_and_one_valid_sidecar() {
        let name = "example.apk";
        let release = |assets| Release {
            tag_name: "v1.0.0".into(),
            draft: false,
            prerelease: false,
            assets,
        };
        let asset = |name: &str, size| Asset {
            name: name.into(),
            size,
            digest: None,
        };
        assert!(
            release(vec![asset(name, 1), asset("example.apk.sha256", 64)])
                .installer_asset(name)
                .is_some()
        );
        for assets in [
            vec![asset(name, 0), asset("example.apk.sha256", 64)],
            vec![
                asset(name, PACKAGE_LIMIT + 1),
                asset("example.apk.sha256", 64),
            ],
            vec![
                asset(name, 1),
                asset(name, 1),
                asset("example.apk.sha256", 64),
            ],
            vec![asset(name, 1), asset("example.apk.sha256", 0)],
            vec![
                asset(name, 1),
                asset("example.apk.sha256", 64),
                asset("example.apk.sha256", 0),
            ],
            vec![
                asset(name, 1),
                asset("example.apk.sha256", CHECKSUM_LIMIT as u64 + 1),
            ],
        ] {
            assert!(release(assets).installer_asset(name).is_none());
        }
    }

    #[test]
    fn rate_limit_retry_window_uses_retry_after_or_reset_and_rejects_unbounded_values() {
        let mut headers = header::HeaderMap::new();
        headers.insert(header::RETRY_AFTER, "45".parse().unwrap());
        assert_eq!(github_rate_limit_minutes(&headers, 1_000), Some(1));

        headers.insert(header::RETRY_AFTER, "601".parse().unwrap());
        assert_eq!(github_rate_limit_minutes(&headers, 1_000), Some(11));

        headers.clear();
        headers.insert("x-ratelimit-reset", "2800".parse().unwrap());
        assert_eq!(github_rate_limit_minutes(&headers, 1_000), Some(30));

        headers.insert("x-ratelimit-reset", "999".parse().unwrap());
        assert_eq!(github_rate_limit_minutes(&headers, 1_000), None);

        headers.insert("x-ratelimit-reset", "99999999".parse().unwrap());
        assert_eq!(github_rate_limit_minutes(&headers, 1_000), None);
    }

    #[tokio::test]
    async fn github_response_distinguishes_primary_secondary_rate_limits_and_plain_403() {
        use crate::download::tests::serve_responses;

        let future_reset = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 900;
        let (endpoint, task) = serve_responses(vec![
            format!(
                "HTTP/1.1 403 Forbidden\r\nX-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: {future_reset}\r\nContent-Length: 0\r\n\r\n"
            )
            .into_bytes(),
            b"HTTP/1.1 403 Forbidden\r\nContent-Length: 55\r\n\r\n{\"message\":\"API rate limit exceeded for 203.0.113.10\"}".to_vec(),
            b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n".to_vec(),
            b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 120\r\nContent-Length: 0\r\n\r\n"
                .to_vec(),
        ])
        .await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();

        let primary = check_github_response(client.get(&endpoint).send().await.unwrap())
            .await
            .unwrap_err()
            .to_string();
        assert!(
            primary.starts_with("GitHub 暂时限制请求，请约 ") && primary.ends_with(" 分钟后再试"),
            "{primary}"
        );

        let secondary = check_github_response(client.get(&endpoint).send().await.unwrap())
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(secondary, "GitHub 暂时限制请求，请稍后再试");

        let plain = check_github_response(client.get(&endpoint).send().await.unwrap())
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(plain, "GitHub 返回 HTTP 403 Forbidden");

        let retry_after = check_github_response(client.get(&endpoint).send().await.unwrap())
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(retry_after, "GitHub 暂时限制请求，请约 2 分钟后再试");

        task.await.unwrap();
    }
}
