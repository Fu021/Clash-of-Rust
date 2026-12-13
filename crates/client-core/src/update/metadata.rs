use crate::network::{Route, request_error};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Response, StatusCode, Url, header};
use serde::{Deserialize, de::DeserializeOwned};
use std::time::Duration;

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

pub async fn read(mut response: Response) -> Result<Vec<u8>> {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS
        || (status == StatusCode::FORBIDDEN
            && response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|remaining| remaining == "0"))
    {
        bail!("GitHub 暂时限制请求，请稍后再试");
    }
    ensure!(status.is_success(), "GitHub 返回 HTTP {status}");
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
}
