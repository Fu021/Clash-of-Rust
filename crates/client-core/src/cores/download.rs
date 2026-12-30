//! Fetch release information and verified archives over the available routes.
use super::{MAX_ARCHIVE_BYTES, MAX_CHECKSUM_BYTES, valid_sha256_hex};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};
use tokio::io::AsyncWriteExt;

pub(super) fn parse_checksum_file(text: &str, expected_filename: &str) -> Result<String> {
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if !valid_sha256_hex(hash) {
            continue;
        }
        let Some(filename) = parts.next() else {
            continue;
        };
        let normalized = filename.trim_start_matches('*');
        if normalized == expected_filename || normalized.ends_with(&format!("/{expected_filename}"))
        {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    bail!("校验文件中未找到 {expected_filename} 的 SHA256 记录")
}

fn api_client(route: &crate::network::Route) -> Result<reqwest::Client> {
    Ok(route
        .apply(
            crate::network::client_builder()
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(20))
                .user_agent(format!("clash-of-rust/{}", crate::VERSION)),
        )?
        .build()?)
}

fn download_client(route: &crate::network::Route) -> Result<reqwest::Client> {
    Ok(route
        .apply(
            crate::network::client_builder()
                .connect_timeout(Duration::from_secs(15))
                .user_agent(format!("clash-of-rust/{}", crate::VERSION)),
        )?
        .build()?)
}

pub(super) async fn fetch_metadata_via<T: serde::de::DeserializeOwned>(
    label: &str,
    routes: &[crate::network::Route],
    endpoint: &str,
    limit: usize,
) -> Result<T> {
    let mut errors = Vec::new();
    for route in routes {
        let result = async {
            let client = api_client(route)?;
            let response = client
                .get(endpoint)
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .send()
                .await
                .map_err(|error| crate::network::request_error(error, "GitHub API"))?;
            let mut response = crate::update::metadata::check_github_response(response).await?;
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                if bytes.len() + chunk.len() > limit {
                    bail!("发布元数据超过大小限制");
                }
                bytes.extend_from_slice(&chunk);
            }
            serde_json::from_slice::<T>(&bytes).context("发布信息格式无效")
        }
        .await;
        match result {
            Ok(release) => return Ok(release),
            Err(error) => errors.push(format!("{}：{error:#}", route.label)),
        }
    }
    bail!("获取 {label} 发布信息失败：{}", errors.join("；"))
}

pub(super) async fn fetch_text_via(
    label: &str,
    routes: &[crate::network::Route],
    url: &str,
) -> Result<String> {
    let mut errors = Vec::new();
    for route in routes {
        let result = async {
            let client = api_client(route)?;
            let response = client
                .get(url)
                .send()
                .await
                .map_err(|error| crate::network::request_error(error, "下载"))?;
            let mut response = crate::update::metadata::check_github_response(response).await?;
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                if bytes.len() + chunk.len() > MAX_CHECKSUM_BYTES {
                    bail!("校验文件超过大小限制");
                }
                bytes.extend_from_slice(&chunk);
            }
            String::from_utf8(bytes).context("校验文件编码无效")
        }
        .await;
        match result {
            Ok(text) => return Ok(text),
            Err(error) => errors.push(format!("{}：{error:#}", route.label)),
        }
    }
    bail!("{label} 校验文件下载失败：{}", errors.join("；"))
}

pub(super) async fn download_verified_archive(
    label: &str,
    routes: &[crate::network::Route],
    release: &super::CoreRelease,
    expected_sha256: &str,
    directory: &Path,
) -> Result<tempfile::NamedTempFile> {
    ensure!(
        release.asset_size > 0 && release.asset_size <= MAX_ARCHIVE_BYTES,
        "安装包大小异常"
    );
    let mut errors = Vec::new();
    for (index, route) in routes.iter().enumerate() {
        let has_fallback = index + 1 < routes.len();
        for attempt in 0..2 {
            let result = async {
                let client = download_client(route)?;
                let response = crate::download::response(client.get(&release.asset_url)).await?;
                let mut response = crate::update::metadata::check_github_response(response).await?;
                crate::download::require_complete_response(&response)?;
                if response
                    .content_length()
                    .is_some_and(|size| size != release.asset_size)
                {
                    bail!("归档大小与发布信息不一致");
                }
                let temporary = tempfile::NamedTempFile::new_in(directory)?;
                let file = tokio::fs::File::from_std(temporary.reopen()?);
                let mut writer =
                    tokio::io::BufWriter::with_capacity(crate::download::BUFFER_CAPACITY, file);
                let mut watchdog = crate::download::Watchdog::new(crate::download::monitor_slow(
                    has_fallback,
                    attempt,
                ));
                let mut hash = Sha256::new();
                let mut written = 0u64;
                while let Some(chunk) = watchdog.chunk(&mut response).await? {
                    let bytes = chunk.as_ref();
                    written += bytes.len() as u64;
                    if written > release.asset_size || written > MAX_ARCHIVE_BYTES {
                        bail!("归档超过预期大小");
                    }
                    hash.update(bytes);
                    writer.write_all(bytes).await?;
                }
                writer.flush().await?;
                writer.into_inner().sync_all().await?;
                let actual = crate::file_hash::hex(hash.finalize());
                ensure!(
                    written == release.asset_size && actual.eq_ignore_ascii_case(expected_sha256),
                    "归档 SHA256 或大小校验失败，已有内核保持不变"
                );
                Ok::<_, anyhow::Error>(temporary)
            }
            .await;
            match result {
                Ok(file) => return Ok(file),
                Err(error) => {
                    let reconnect = crate::download::retry_same_route(&error, attempt);
                    errors.push(format!("{}：{error:#}", route.label));
                    if !reconnect {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    bail!("{label} 下载失败：{}", errors.join("；"))
}
