//! Keep network downloads outside the shared desktop owner lock.
use super::*;
use std::future::Future;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

pub(crate) struct UpdateGate {
    slot: Arc<Semaphore>,
    cancellation: watch::Sender<u64>,
}

impl Default for UpdateGate {
    fn default() -> Self {
        let (cancellation, _) = watch::channel(0);
        Self {
            slot: Arc::new(Semaphore::new(1)),
            cancellation,
        }
    }
}

#[derive(Debug)]
pub(crate) struct UpdateJob {
    _permit: OwnedSemaphorePermit,
    cancellation: watch::Receiver<u64>,
}

impl UpdateGate {
    pub(crate) fn begin(&self, busy: &'static str) -> Result<UpdateJob> {
        let permit = self.slot.clone().try_acquire_owned().context(busy)?;
        Ok(UpdateJob {
            _permit: permit,
            cancellation: self.cancellation.subscribe(),
        })
    }

    pub(super) fn cancel(&self) {
        self.cancellation
            .send_modify(|generation| *generation = generation.wrapping_add(1));
    }
}

impl UpdateJob {
    pub(crate) async fn download<T>(
        &mut self,
        future: impl Future<Output = Result<T>>,
        disconnected: &mut Option<watch::Receiver<bool>>,
    ) -> Result<T> {
        self.ensure_current(disconnected)?;
        tokio::select! {
            result = future => result,
            _ = self.cancellation.changed() => bail!("内核已停止，更新已取消"),
            _ = wait_for_disconnect(disconnected) => bail!("请求已断开，更新已取消"),
        }
    }

    pub(crate) fn ensure_current(
        &self,
        disconnected: &Option<watch::Receiver<bool>>,
    ) -> Result<()> {
        ensure!(
            !self.cancellation.has_changed().unwrap_or(true),
            "内核已停止，更新已取消"
        );
        ensure!(
            disconnected
                .as_ref()
                .is_none_or(|receiver| !*receiver.borrow()),
            "请求已断开，更新已取消"
        );
        Ok(())
    }
}

async fn wait_for_disconnect(disconnected: &mut Option<watch::Receiver<bool>>) {
    match disconnected {
        Some(receiver) => {
            if !*receiver.borrow() {
                let _ = receiver.changed().await;
            }
        }
        None => std::future::pending().await,
    }
}

impl Engine {
    pub(crate) fn prepare_scheduled_subscription(
        &self,
        schedule: &mut clash_client_core::subscription::schedule::Schedule,
        now: u64,
    ) -> Result<
        Option<(
            UpdateJob,
            clash_client_core::subscription::schedule::PendingUpdate,
            Option<crate::network::DownloadPorts>,
        )>,
    > {
        if self.settings.claude_protection.is_some() {
            return Ok(None);
        }
        let Ok(job) = self.subscription_updates.begin("订阅正在更新，请稍候") else {
            return Ok(None);
        };
        let Some(profile) = schedule.next(&self.settings, &self.profiles, now) else {
            return Ok(None);
        };
        let pending = clash_client_core::subscription::schedule::PendingUpdate::capture(
            profile,
            &self.store,
        )?;
        Ok(Some((
            job,
            pending,
            self.running().then_some(self.settings.download_ports()),
        )))
    }

    pub(crate) async fn download_app_update_with<T, F, Fut>(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        disconnected: &mut Option<watch::Receiver<bool>>,
        download: F,
    ) -> Result<(UpdateJob, T, bool)>
    where
        F: FnOnce(Option<crate::network::DownloadPorts>, bool, Api) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let (mut job, port, prereleases, api) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            (
                engine.app_updates.begin("客户端更新正在进行，请稍候")?,
                engine.running().then_some(engine.settings.download_ports()),
                engine.settings.update_prereleases,
                engine.api.clone(),
            )
        };
        let download = job
            .download(download(port, prereleases, api), disconnected)
            .await?;
        Ok((job, download, prereleases))
    }

    pub async fn import_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        name: String,
        source: String,
        existing: Option<String>,
    ) -> Result<()> {
        let expect_current = existing.is_some();
        Self::import_cancellable(shared, name, source, existing, expect_current, None).await
    }

    pub(crate) async fn import_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        name: String,
        source: String,
        existing: Option<String>,
        expect_current: bool,
        disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<()> {
        ensure!(!expect_current || existing.is_some(), "订阅不存在");
        let remote = shared.lock().await.remote.clone();
        if let Some(remote) = remote {
            let _: Value = remote
                .request(ControlCommand::Import {
                    name,
                    source,
                    id: existing,
                    expect_current,
                })
                .await?;
            let mut engine = shared.lock().await;
            return engine.apply_meta(remote.request(ControlCommand::Meta).await?);
        }
        if !(source.starts_with("https://") || source.starts_with("http://")) {
            let mut engine = shared.lock().await;
            if expect_current {
                let id = existing.as_deref().context("订阅不存在")?;
                engine.require_current_import(id, &name, &source)?;
            }
            return engine.import(name, source, existing).await;
        }
        diagnostics::track(
            "subscription",
            false,
            Self::import_remote_with(
                shared,
                name,
                source,
                existing,
                expect_current,
                disconnected,
                |url, port| async move { crate::subscription::download(&url, port).await },
            ),
        )
        .await
    }

    async fn import_remote_with<F, Fut>(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        name: String,
        source: String,
        existing: Option<String>,
        expect_current: bool,
        mut disconnected: Option<watch::Receiver<bool>>,
        download: F,
    ) -> Result<()>
    where
        F: FnOnce(reqwest::Url, Option<crate::network::DownloadPorts>) -> Fut,
        Fut: Future<Output = Result<(String, Option<String>)>>,
    {
        let url = reqwest::Url::parse(&source).context("订阅 URL 无效")?;
        let (mut job, pending, port) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            let job = engine.subscription_updates.begin("订阅正在更新，请稍候")?;
            let pending = if let Some(id) = &existing {
                engine.require_unprotected_profile(id)?;
                let profile = engine
                    .profiles
                    .iter()
                    .find(|profile| &profile.id == id)
                    .context("订阅不存在")?;
                if expect_current {
                    engine.require_current_import(id, &name, &source)?;
                }
                Some(
                    clash_client_core::subscription::schedule::PendingUpdate::capture(
                        profile.clone(),
                        &engine.store,
                    )?,
                )
            } else {
                None
            };
            (
                job,
                pending,
                engine.running().then_some(engine.settings.download_ports()),
            )
        };
        let (raw, usage) = job
            .download(download(url, port), &mut disconnected)
            .await
            .context(if existing.is_some() {
                "订阅更新失败，已保留原配置与运行状态"
            } else {
                "订阅下载失败"
            })?;
        let mut engine = shared.lock().await;
        job.ensure_current(&disconnected)?;
        if let Some(pending) = pending {
            ensure!(
                pending.is_unchanged(&engine.settings, &engine.profiles, &engine.store)?,
                "订阅在下载期间已改变，已保留现有配置"
            );
        }
        diagnostics::stage("apply");
        engine
            .import_content(name, source, existing, raw, usage)
            .await
    }

    fn require_current_import(&self, id: &str, name: &str, source: &str) -> Result<()> {
        let profile = self
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .context("订阅不存在")?;
        ensure!(
            profile.name == name && profile.source == source,
            "订阅已修改，请刷新后重试"
        );
        Ok(())
    }

    /// The owner lock covers only preparation and installation, never downloads.
    pub async fn update_geo_shared(shared: &Arc<tokio::sync::Mutex<Self>>) -> Result<()> {
        Self::update_geo_cancellable(shared, None).await
    }

    pub(crate) async fn update_geo_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<()> {
        let remote = shared.lock().await.remote.clone();
        if let Some(remote) = remote {
            let _: Value = remote.request(ControlCommand::GeoUpdate).await?;
            let mut engine = shared.lock().await;
            return engine.apply_meta(remote.request(ControlCommand::Meta).await?);
        }
        diagnostics::track(
            "geo",
            false,
            Self::download_geo_with(shared, disconnected, |path, port| async move {
                assets::download_geo(&path, port).await.map(|_| ())
            }),
        )
        .await
    }

    async fn download_geo_with<F, Fut>(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        mut disconnected: Option<watch::Receiver<bool>>,
        download: F,
    ) -> Result<()>
    where
        F: FnOnce(PathBuf, Option<crate::network::DownloadPorts>) -> Fut,
        Fut: Future<Output = Result<()>>,
    {
        let (mut job, staged, port) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            let job = engine.geo_updates.begin("Geo 数据正在更新，请稍候")?;
            let staged = tempfile::Builder::new()
                .prefix(".geo-download-")
                .tempdir_in(engine.store.runtime())?;
            let port = engine.running().then_some(engine.settings.download_ports());
            append(
                &engine.logs,
                "[客户端] 开始下载全部 Geo 数据，下载期间继续使用原数据",
            );
            (job, staged, port)
        };
        job.download(download(staged.path().to_owned(), port), &mut disconnected)
            .await?;
        let mut engine = shared.lock().await;
        job.ensure_current(&disconnected)?;
        diagnostics::stage("install");
        engine.install_geo_staged(staged.path()).await
    }

    pub async fn check_mihomo_update_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
    ) -> Result<clash_client_core::mihomo_core::CheckOutcome> {
        Self::check_mihomo_update_cancellable(shared, None).await
    }

    pub(crate) async fn check_mihomo_update_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<clash_client_core::mihomo_core::CheckOutcome> {
        let remote = shared.lock().await.remote.clone();
        if let Some(remote) = remote {
            let value: Value = remote.request(ControlCommand::MihomoCheck).await?;
            return serde_json::from_value(value).context("Mihomo 检查更新结果无效");
        }
        let (root, bundled, routes) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            let port = engine.running().then_some(engine.settings.download_ports());
            let routes = crate::network::available_routes(port, "https");
            let bundled = clash_client_core::mihomo_core::read_bundled_info(&engine.resources);
            (engine.store.root.clone(), bundled, routes)
        };
        let fut = clash_client_core::mihomo_core::check_update(&root, bundled.as_ref(), &routes);
        if let Some(ref mut rx) = disconnected {
            tokio::select! {
                res = fut => res,
                _ = rx.changed() => bail!("连接已断开"),
            }
        } else {
            fut.await
        }
    }

    pub async fn update_mihomo_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
    ) -> Result<clash_client_core::mihomo_core::UpdateOutcome> {
        Self::update_mihomo_cancellable(shared, None).await
    }

    pub(crate) async fn update_mihomo_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<clash_client_core::mihomo_core::UpdateOutcome> {
        let remote = shared.lock().await.remote.clone();
        if let Some(remote) = remote {
            let value: Value = remote.request(ControlCommand::MihomoUpdate).await?;
            let mut engine = shared.lock().await;
            engine.apply_meta(remote.request(ControlCommand::Meta).await?)?;
            return match value["status"].as_str() {
                Some("bundled-up-to-date") => Ok(
                    clash_client_core::mihomo_core::UpdateOutcome::BundledUpToDate {
                        version: value["version"].as_str().unwrap_or_default().to_owned(),
                    },
                ),
                Some("up-to-date") => {
                    let installed: clash_client_core::mihomo_core::InstalledMihomo =
                        serde_json::from_value(value["installed"].clone())
                            .context("Mihomo 更新结果无效")?;
                    Ok(clash_client_core::mihomo_core::UpdateOutcome::UpToDate(
                        installed,
                    ))
                }
                _ => {
                    let installed: clash_client_core::mihomo_core::InstalledMihomo =
                        serde_json::from_value(value["installed"].clone())
                            .context("Mihomo 更新结果无效")?;
                    Ok(clash_client_core::mihomo_core::UpdateOutcome::Installed {
                        installed,
                        previous_version: value["previous_version"].as_str().map(str::to_owned),
                    })
                }
            };
        }
        let (mut job, root, resources, bundled, routes, need_privileged_sync) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            let job = engine.mihomo_updates.begin("Mihomo 内核正在更新，请稍候")?;
            let port = engine.running().then_some(engine.settings.download_ports());
            let routes = crate::network::available_routes(port, "https");
            let bundled = clash_client_core::mihomo_core::read_bundled_info(&engine.resources);
            let need_privileged_sync = engine.is_tun_active() || platform::tun_service_installed();
            append(&engine.logs, "[客户端] 开始下载并更新最新 Mihomo 内核");
            (
                job,
                engine.store.root.clone(),
                engine.resources.clone(),
                bundled,
                routes,
                need_privileged_sync,
            )
        };
        let staged = job
            .download(
                clash_client_core::mihomo_core::stage_latest(&root, bundled.as_ref(), &routes),
                &mut disconnected,
            )
            .await?;
        let outcome = match staged {
            clash_client_core::mihomo_core::StageOutcome::UpToDate(installed) => {
                clash_client_core::mihomo_core::UpdateOutcome::UpToDate(installed)
            }
            clash_client_core::mihomo_core::StageOutcome::BundledUpToDate { version } => {
                clash_client_core::mihomo_core::UpdateOutcome::BundledUpToDate { version }
            }
            clash_client_core::mihomo_core::StageOutcome::Staged(staged) => {
                if need_privileged_sync {
                    let staged_path = staged.binary_path().to_path_buf();
                    let sha256 = staged.record.sha256.clone();
                    let tag = staged.record.tag.clone();
                    let resources_clone = resources.clone();
                    tokio::task::spawn_blocking(move || {
                        platform::sync_privileged_mihomo(
                            &resources_clone,
                            &staged_path,
                            &sha256,
                            &tag,
                        )
                    })
                    .await??;
                }
                staged.commit(&root)?
            }
        };
        let mut engine = shared.lock().await;
        job.ensure_current(&disconnected)?;
        if let clash_client_core::mihomo_core::UpdateOutcome::Installed {
            ref installed,
            ref previous_version,
        } = outcome
        {
            append(
                &engine.logs,
                match previous_version {
                    Some(prev) => {
                        format!("[客户端] Mihomo 内核已从 {prev} 更新至 {}", installed.tag)
                    }
                    None => format!("[客户端] Mihomo 内核已更新至 {}", installed.tag),
                },
            );
            if engine.effective_core_engine() == crate::config::CoreEngine::Mihomo
                && engine.running()
                && let Some(state) = engine.restart_state().await?
            {
                engine.stop().await?;
                engine.resume(&state).await?;
            }
            engine.invalidate_views();
        }
        Ok(outcome)
    }

    pub async fn reset_mihomo_shared(shared: &Arc<tokio::sync::Mutex<Self>>) -> Result<()> {
        Self::reset_mihomo_cancellable(shared, None).await
    }

    pub(crate) async fn reset_mihomo_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<()> {
        let remote = shared.lock().await.remote.clone();
        if let Some(remote) = remote {
            let _: Value = remote.request(ControlCommand::MihomoReset).await?;
            let mut engine = shared.lock().await;
            return engine.apply_meta(remote.request(ControlCommand::Meta).await?);
        }
        let (job, resources, root, need_privileged_reset) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            let job = engine.mihomo_updates.begin("Mihomo 内核正在更新，请稍候")?;
            let bundled_sha = clash_client_core::mihomo_core::read_bundled_info(&engine.resources)
                .map(|item| item.exe_sha256);
            let privileged_sha = platform::privileged_mihomo_info().map(|item| item.exe_sha256);
            let need_privileged_reset = privileged_sha.is_some() && privileged_sha != bundled_sha;
            (
                job,
                engine.resources.clone(),
                engine.store.root.clone(),
                need_privileged_reset,
            )
        };
        if need_privileged_reset {
            tokio::task::spawn_blocking(move || platform::reset_privileged_mihomo(&resources))
                .await??;
        }
        clash_client_core::mihomo_core::remove_installed(&root)?;
        let mut engine = shared.lock().await;
        job.ensure_current(&disconnected)?;
        append(&engine.logs, "[客户端] 已恢复随包内置的 Mihomo 内核");
        if engine.effective_core_engine() == crate::config::CoreEngine::Mihomo
            && engine.running()
            && let Some(state) = engine.restart_state().await?
        {
            engine.stop().await?;
            engine.resume(&state).await?;
        }
        engine.invalidate_views();
        Ok(())
    }

    pub async fn check_oxidepath_update_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
    ) -> Result<clash_client_core::oxidepath::CheckOutcome> {
        Self::check_oxidepath_update_cancellable(shared, None).await
    }

    pub(crate) async fn check_oxidepath_update_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<clash_client_core::oxidepath::CheckOutcome> {
        let remote = shared.lock().await.remote.clone();
        if let Some(remote) = remote {
            let value: Value = remote.request(ControlCommand::OxidepathCheck).await?;
            return serde_json::from_value(value).context("Oxidepath 检查更新结果无效");
        }
        let (root, routes) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            let port = engine.running().then_some(engine.settings.download_ports());
            let routes = crate::network::available_routes(port, "https");
            (engine.store.root.clone(), routes)
        };
        let fut = clash_client_core::oxidepath::check_update(&root, &routes);
        if let Some(ref mut rx) = disconnected {
            tokio::select! {
                res = fut => res,
                _ = rx.changed() => bail!("连接已断开"),
            }
        } else {
            fut.await
        }
    }

    pub async fn update_oxidepath_shared(
        shared: &Arc<tokio::sync::Mutex<Self>>,
    ) -> Result<clash_client_core::oxidepath::UpdateOutcome> {
        Self::update_oxidepath_cancellable(shared, None).await
    }

    pub(crate) async fn update_oxidepath_cancellable(
        shared: &Arc<tokio::sync::Mutex<Self>>,
        mut disconnected: Option<watch::Receiver<bool>>,
    ) -> Result<clash_client_core::oxidepath::UpdateOutcome> {
        let remote = shared.lock().await.remote.clone();
        if let Some(remote) = remote {
            let value: Value = remote.request(ControlCommand::OxidepathUpdate).await?;
            let mut engine = shared.lock().await;
            engine.apply_meta(remote.request(ControlCommand::Meta).await?)?;
            let installed: clash_client_core::oxidepath::InstalledOxidepath =
                serde_json::from_value(value["installed"].clone())
                    .context("Oxidepath 更新结果无效")?;
            return Ok(if value["status"].as_str() == Some("up-to-date") {
                clash_client_core::oxidepath::UpdateOutcome::UpToDate(installed)
            } else {
                clash_client_core::oxidepath::UpdateOutcome::Installed {
                    installed,
                    previous_tag: value["previous_tag"].as_str().map(str::to_owned),
                }
            });
        }
        let (mut job, root, routes) = {
            let engine = shared.lock().await;
            engine.settings.require_mutable()?;
            ensure!(
                engine.oxidepath_preview_enabled(),
                "请先在全局覆写首行添加 # COR: PREVIEW oxidepath 并启用全局覆写"
            );
            let job = engine
                .oxidepath_updates
                .begin("Oxidepath 内核正在下载或更新，请稍候")?;
            let port = engine.running().then_some(engine.settings.download_ports());
            let routes = crate::network::available_routes(port, "https");
            append(&engine.logs, "[客户端] 开始检查并下载最新 Oxidepath 内核");
            (job, engine.store.root.clone(), routes)
        };
        let outcome = job
            .download(
                clash_client_core::oxidepath::install_latest(&root, &routes),
                &mut disconnected,
            )
            .await?;
        let mut engine = shared.lock().await;
        job.ensure_current(&disconnected)?;
        if let clash_client_core::oxidepath::UpdateOutcome::Installed {
            ref installed,
            ref previous_tag,
        } = outcome
        {
            append(
                &engine.logs,
                match previous_tag {
                    Some(prev) => {
                        format!(
                            "[客户端] Oxidepath 内核已从 {prev} 更新至 {}",
                            installed.tag
                        )
                    }
                    None => format!("[客户端] 已安装 Oxidepath 内核 {}", installed.tag),
                },
            );
            if engine.effective_core_engine() == crate::config::CoreEngine::Oxidepath
                && engine.running()
                && let Some(state) = engine.restart_state().await?
            {
                engine.stop().await?;
                engine.resume(&state).await?;
            }
            engine.invalidate_views();
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::test_support::fixture;
    use tokio::sync::oneshot;

    #[tokio::test]
    async fn subscription_format_notices_survive_error_context_without_invalidating_views() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url =
            reqwest::Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let count = socket.read(&mut request).await.unwrap();
            assert!(count > 0);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 16\r\n\r\n{\"outbounds\":[]}")
                .await
                .unwrap();
        });
        let error = clash_client_core::subscription::download_routes(
            &url,
            &clash_client_core::network::routes(None, None),
        )
        .await
        .unwrap_err()
        .context("订阅定时下载失败");
        server.await.unwrap();
        let root = tempfile::tempdir().unwrap();
        let mut owner = fixture(Store::at(root.path().into()).unwrap());
        owner.subscription_error("download", &error);
        let first = owner.subscription_failure.clone().unwrap();
        assert!(first.message.contains("Mihomo/Clash Meta YAML"));
        assert!(first.message.contains("保留原配置与运行状态"));
        assert_eq!(owner.view_revision(), 0);

        owner.subscription_failure = None;
        owner.subscription_error("download", &error);
        assert_ne!(
            owner.subscription_failure.as_ref().unwrap().revision,
            first.revision
        );
        let failure = owner.subscription_failure.clone();
        owner.subscription_error("download", &anyhow::anyhow!("连接超时"));
        assert_ne!(owner.subscription_failure, failure);
        assert!(
            owner
                .subscription_failure
                .as_ref()
                .unwrap()
                .message
                .contains("连接超时")
        );
        assert_eq!(owner.view_revision(), 0);
    }

    #[tokio::test]
    async fn protection_rejects_every_download_before_network_io() {
        use crate::claude_check::protection::{Previous, Protection};
        let root = tempfile::tempdir().unwrap();
        let mut owner = fixture(Store::at(root.path().into()).unwrap());
        owner.settings.claude_protection = Some(Arc::new(Protection::new(
            "fixture".into(),
            "node".into(),
            Previous {
                mode: "rule".into(),
                proxy_mode: ProxyMode::Off,
                selectors: Default::default(),
            },
        )));
        let shared = Arc::new(tokio::sync::Mutex::new(owner));
        let subscription = Engine::import_remote_with(
            &shared,
            "Fixture".into(),
            "https://example.test/sub".into(),
            None,
            false,
            None,
            |_, _| async { anyhow::bail!("protected subscription download reached the network") },
        )
        .await
        .unwrap_err();
        assert!(subscription.to_string().contains("Claude 保护"));
        let app =
            Engine::download_app_update_with::<(), _, _>(&shared, &mut None, |_, _, _| async {
                anyhow::bail!("protected app update reached the network")
            })
            .await
            .unwrap_err();
        assert!(app.to_string().contains("Claude 保护"));
        let geo = Engine::download_geo_with(&shared, None, |_, _| async {
            anyhow::bail!("protected Geo download reached the network")
        })
        .await
        .unwrap_err();
        assert!(geo.to_string().contains("Claude 保护"));
    }

    #[tokio::test]
    async fn stopped_owner_does_not_probe_or_change_network_settings() {
        let root = tempfile::tempdir().unwrap();
        let mut owner = fixture(Store::at(root.path().to_owned()).unwrap());
        owner.settings.proxy_mode = ProxyMode::Tun;
        let settings = serde_json::to_value(&owner.settings).unwrap();
        let shared = Arc::new(tokio::sync::Mutex::new(owner));
        assert!(
            Engine::recover_unreachable_shared(&shared)
                .await
                .unwrap()
                .is_none()
        );
        let owner = shared.lock().await;
        assert_eq!(serde_json::to_value(&owner.settings).unwrap(), settings);
        assert_eq!(owner.view_revision(), 0);
        assert!(owner.logs.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn changing_views_cancels_a_pending_unreachable_recovery() {
        let root = tempfile::tempdir().unwrap();
        let mut owner = fixture(Store::at(root.path().to_owned()).unwrap());
        let mut job = owner.unreachable_recovery.begin("busy").unwrap();
        owner.invalidate_views();
        assert!(job.ensure_current(&None).is_err());
        assert!(
            job.download(std::future::pending::<Result<bool>>(), &mut None)
                .await
                .is_err()
        );
        drop(job);
        assert!(owner.unreachable_recovery.begin("busy").is_ok());
    }

    #[tokio::test]
    async fn slow_download_does_not_lock_owner_and_stop_cancels_it() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::at(root.path().to_owned()).unwrap();
        let shared = Arc::new(tokio::sync::Mutex::new(fixture(store.clone())));
        let (started, ready) = oneshot::channel();
        let running = shared.clone();
        let task = tokio::spawn(async move {
            Engine::download_geo_with(&running, None, |path, _| async move {
                std::fs::write(path.join("partial"), b"incomplete")?;
                started.send(()).unwrap();
                std::future::pending::<Result<()>>().await
            })
            .await
        });
        ready.await.unwrap();
        {
            let owner = shared.try_lock().expect("download held the owner lock");
            assert_eq!(owner.geo_manifest.version, "fixture");
            assert!(owner.geo_updates.begin("busy").is_err());
            owner.geo_updates.cancel();
        }
        let error = task.await.unwrap().unwrap_err();
        assert!(error.to_string().contains("已取消"));
        assert!(
            std::fs::read_dir(store.runtime()).unwrap().next().is_none(),
            "cancelled temporary data must be removed"
        );
        assert!(shared.lock().await.geo_updates.begin("busy").is_ok());
    }

    #[tokio::test]
    async fn disconnected_client_cancels_download_before_installation() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::at(root.path().to_owned()).unwrap();
        let shared = Arc::new(tokio::sync::Mutex::new(fixture(store.clone())));
        let (cancel, disconnected) = watch::channel(false);
        let (started, ready) = oneshot::channel();
        let running = shared.clone();
        let task = tokio::spawn(async move {
            Engine::download_geo_with(&running, Some(disconnected), |path, _| async move {
                std::fs::write(path.join("partial"), b"incomplete")?;
                started.send(()).unwrap();
                std::future::pending::<Result<()>>().await
            })
            .await
        });
        ready.await.unwrap();
        cancel.send_replace(true);
        assert!(
            task.await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("断开")
        );
        assert!(std::fs::read_dir(store.runtime()).unwrap().next().is_none());
        assert!(shared.lock().await.geo_updates.begin("busy").is_ok());
    }

    #[tokio::test]
    async fn slow_client_update_does_not_block_owner_and_can_be_cancelled() {
        let root = tempfile::tempdir().unwrap();
        let shared = Arc::new(tokio::sync::Mutex::new(fixture(
            Store::at(root.path().to_owned()).unwrap(),
        )));
        let (started, ready) = oneshot::channel();
        let running = shared.clone();
        let task = tokio::spawn(async move {
            Engine::download_app_update_with(&running, &mut None, |_, _, _| async move {
                started.send(()).unwrap();
                std::future::pending::<Result<()>>().await
            })
            .await
        });
        ready.await.unwrap();
        {
            let owner = shared.try_lock().expect("download held the owner lock");
            assert!(owner.app_updates.begin("busy").is_err());
            owner.app_updates.cancel();
        }
        assert!(task.await.unwrap().is_err());
        assert!(shared.lock().await.app_updates.begin("busy").is_ok());
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[tokio::test]
    async fn update_preparation_releases_owner_and_rechecks_changes_before_commit() {
        use std::sync::atomic::{AtomicBool, Ordering};

        for scenario in 0..6 {
            let root = tempfile::tempdir().unwrap();
            let shared = Arc::new(tokio::sync::Mutex::new(fixture(
                Store::at(root.path().to_owned()).unwrap(),
            )));
            let job = shared.lock().await.app_updates.begin("busy").unwrap();
            let prereleases = shared.lock().await.settings.update_prereleases;
            let (disconnected_tx, disconnected) = watch::channel(false);
            let (started, ready) = oneshot::channel();
            let (finish, resume) = oneshot::channel();
            let cancelled = Arc::new(AtomicBool::new(false));
            let observed = cancelled.clone();
            let running = shared.clone();
            let mut gui_lock = None;
            let task = tokio::spawn(async move {
                crate::control::prepare_update_handoff(
                    &running,
                    &job,
                    &Some(disconnected),
                    prereleases,
                    move |_, _, _| async move {
                        started.send(()).unwrap();
                        resume.await.unwrap();
                        Ok(())
                    },
                    move |_: &()| observed.store(true, Ordering::SeqCst),
                )
                .await
                .map(|_| ())
            });
            ready.await.unwrap();
            {
                let mut owner = shared.try_lock().expect("preparation held the owner lock");
                match scenario {
                    1 => owner.app_updates.cancel(),
                    2 => owner.settings.update_prereleases = !prereleases,
                    3 => {
                        disconnected_tx.send_replace(true);
                    }
                    4 => {
                        let lock = std::fs::File::options()
                            .read(true)
                            .write(true)
                            .create(true)
                            .truncate(false)
                            .open(owner.store.root.join("gui-session.lock"))
                            .unwrap();
                        lock.try_lock().unwrap();
                        std::fs::write(
                            owner.store.root.join("gui-session.json"),
                            serde_json::to_vec(&serde_json::json!({
                                "pid": std::process::id(),
                                "nonce": "00000000-0000-0000-0000-000000000000"
                            }))
                            .unwrap(),
                        )
                        .unwrap();
                        gui_lock = Some(lock);
                    }
                    5 => {
                        use crate::claude_check::protection::{Previous, Protection};
                        owner.settings.claude_protection = Some(Arc::new(Protection::new(
                            "fixture".into(),
                            "node".into(),
                            Previous {
                                mode: "rule".into(),
                                proxy_mode: ProxyMode::Off,
                                selectors: Default::default(),
                            },
                        )));
                    }
                    _ => {}
                }
            }
            finish.send(()).unwrap();
            let result = task.await.unwrap();
            assert_eq!(result.is_ok(), scenario == 0);
            assert_eq!(cancelled.load(Ordering::SeqCst), scenario != 0);
            drop(gui_lock);
        }
    }

    #[tokio::test]
    async fn explicit_import_can_change_source_but_stale_update_cannot() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let root = tempfile::tempdir().unwrap();
        let store = Store::at(root.path().to_owned()).unwrap();
        let profile = Profile {
            builtin: false,
            id: uuid::Uuid::new_v4().to_string(),
            name: "Fixture".into(),
            source: "https://example.test/current".into(),
            updated: 1,
            usage: None,
        };
        let path = store.profile_path(&profile.id).unwrap();
        let original = "proxies: []\nrules: ['MATCH,DIRECT']\n";
        atomic_write(&path, original.as_bytes()).unwrap();
        let mut owner = fixture(store);
        owner.profiles.push(profile.clone());
        let shared = Arc::new(tokio::sync::Mutex::new(owner));
        let called = Arc::new(AtomicBool::new(false));

        for expect_current in [true, false] {
            let attempt_called = called.clone();
            let error = Engine::import_remote_with(
                &shared,
                profile.name.clone(),
                "https://example.test/replacement".into(),
                Some(profile.id.clone()),
                expect_current,
                None,
                move |_, _| async move {
                    attempt_called.store(true, Ordering::SeqCst);
                    bail!("HTTP 503")
                },
            )
            .await
            .unwrap_err();
            if expect_current {
                assert!(error.to_string().contains("订阅已修改"));
                assert!(!called.load(Ordering::SeqCst));
            } else {
                assert!(format!("{error:#}").contains("已保留原配置与运行状态"));
                assert!(called.load(Ordering::SeqCst));
            }
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        }
    }

    #[tokio::test]
    async fn manual_subscription_download_preserves_an_edited_profile() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::at(root.path().to_owned()).unwrap();
        let profile = Profile {
            builtin: false,
            id: uuid::Uuid::new_v4().to_string(),
            name: "Fixture".into(),
            source: "https://example.test/sub".into(),
            updated: 1,
            usage: None,
        };
        let path = store.profile_path(&profile.id).unwrap();
        let original = "proxies: []\nrules: ['MATCH,DIRECT']\n";
        atomic_write(&path, original.as_bytes()).unwrap();
        let mut owner = fixture(store);
        owner.profiles.push(profile.clone());
        owner.settings.subscription_update_interval_minutes = 0;
        let shared = Arc::new(tokio::sync::Mutex::new(owner));
        let (started, ready) = oneshot::channel();
        let (finish, resume) = oneshot::channel();
        let running = shared.clone();
        let task = tokio::spawn(async move {
            Engine::import_remote_with(
                &running,
                profile.name,
                profile.source,
                Some(profile.id),
                true,
                None,
                |_, _| async move {
                    started.send(()).unwrap();
                    resume.await.unwrap();
                    Ok(("proxies: []\nrules: ['MATCH,REJECT']\n".into(), None))
                },
            )
            .await
        });
        ready.await.unwrap();
        {
            let mut owner = shared.try_lock().expect("download held the owner lock");
            owner.profiles[0].source = "https://example.test/edited".into();
        }
        finish.send(()).unwrap();
        assert!(
            task.await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("已改变")
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    }

    #[tokio::test]
    async fn scheduled_and_manual_subscription_updates_share_a_cancellable_gate() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::at(root.path().to_owned()).unwrap();
        let profile = Profile {
            builtin: false,
            id: uuid::Uuid::new_v4().to_string(),
            name: "Fixture".into(),
            source: "https://example.test/sub".into(),
            updated: 100,
            usage: None,
        };
        atomic_write(
            &store.profile_path(&profile.id).unwrap(),
            b"proxies: []\nrules: ['MATCH,DIRECT']\n",
        )
        .unwrap();
        let mut owner = fixture(store);
        owner.settings.subscription_update_interval_minutes = 1;
        owner.profiles.push(profile.clone());
        let shared = Arc::new(tokio::sync::Mutex::new(owner));
        let (started, ready) = oneshot::channel();
        let running = shared.clone();
        let manual_profile = profile.clone();
        let manual = tokio::spawn(async move {
            Engine::import_remote_with(
                &running,
                manual_profile.name,
                manual_profile.source,
                Some(manual_profile.id),
                true,
                None,
                |_, _| async move {
                    started.send(()).unwrap();
                    std::future::pending::<Result<(String, Option<String>)>>().await
                },
            )
            .await
        });
        ready.await.unwrap();
        let mut schedule = clash_client_core::subscription::schedule::Schedule::default();
        {
            let owner = shared.lock().await;
            assert!(
                owner
                    .prepare_scheduled_subscription(&mut schedule, 160)
                    .unwrap()
                    .is_none()
            );
            owner.subscription_updates.cancel();
        }
        assert!(manual.await.unwrap().is_err());
        let (mut job, pending, _) = shared
            .lock()
            .await
            .prepare_scheduled_subscription(&mut schedule, 160)
            .unwrap()
            .expect("a busy manual update must not consume the scheduled attempt");
        assert_eq!(pending.profile.id, profile.id);
        let (started, ready) = oneshot::channel();
        let scheduled = tokio::spawn(async move {
            job.download(
                async {
                    started.send(()).unwrap();
                    std::future::pending::<Result<()>>().await
                },
                &mut None,
            )
            .await
        });
        ready.await.unwrap();
        let error = Engine::import_remote_with(
            &shared,
            profile.name,
            profile.source,
            Some(profile.id),
            true,
            None,
            |_, _| async move { bail!("scheduled gate did not stop manual download") },
        )
        .await
        .unwrap_err();
        assert!(format!("{error:#}").contains("订阅正在更新"));
        shared.lock().await.subscription_updates.cancel();
        assert!(scheduled.await.unwrap().is_err());
        assert!(
            shared
                .lock()
                .await
                .subscription_updates
                .begin("busy")
                .is_ok()
        );
    }
}
