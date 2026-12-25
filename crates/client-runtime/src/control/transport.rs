use super::*;
use crate::{
    config::{Store, atomic_write, documents::FailureDetails},
    engine::Engine,
};
use anyhow::{Context, Result, ensure};
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use std::{
    future::Future,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{Mutex, Notify, Semaphore, watch},
    task::JoinHandle,
    time::Instant,
};

const CONTROL_SLOTS: u32 = 4;
const LARGE_VIEW_BYTES: usize = 128 * 1024;
const VIEW_IDLE_DELAY: Duration = Duration::from_secs(3);

fn decode_reply<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let reply: Reply<&RawValue> = serde_json::from_slice(bytes)?;
    if let Some(error) = reply.error {
        if let Some(stage) = reply.geo_restore {
            let detail = error.strip_prefix(&format!("{stage}: ")).unwrap_or(&error);
            return Err(anyhow::Error::msg(detail.to_owned()).context(stage));
        }
        let error = match reply.yaml_error {
            Some(YamlError::Recovery(recovery)) => recovery.into(),
            Some(YamlError::Syntax(location)) => location.into(),
            None => anyhow::Error::msg(error),
        };
        return Err(match reply.yaml_details {
            Some(details) => error.context(details),
            None => error,
        });
    }
    Ok(serde_json::from_str(reply.result.get())?)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Endpoint {
    pub protocol: u32,
    pub port: u16,
    pub pid: u32,
    pub owner: Owner,
    token: String,
}
impl Endpoint {
    fn path(store: &Store) -> PathBuf {
        store.root.join("control.json")
    }
    pub fn read(store: &Store) -> Result<Option<Self>> {
        let path = Self::path(store);
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW);
        }
        let file = match options.open(&path) {
            Ok(value) => value,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() <= 4096,
            "本机控制端点文件无效"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(
                metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o077 == 0,
                "本机控制端点必须归当前用户所有且仅当前用户可读写"
            );
        }
        let mut bytes = Vec::new();
        file.take(4097).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 4096, "本机控制端点文件过大");
        let endpoint: Self = serde_json::from_slice(&bytes)?;
        ensure!(
            endpoint.protocol == PROTOCOL
                && endpoint.port != 0
                && endpoint.token.len() == 64
                && endpoint.token.bytes().all(|c| c.is_ascii_hexdigit()),
            "本机控制协议不兼容，请升级客户端或退出旧版 GUI／cor 后台后重试"
        );
        Ok(Some(endpoint))
    }
}

#[derive(Clone)]
pub struct Remote {
    endpoint: Endpoint,
    timeout: Duration,
}
impl Remote {
    pub fn new(endpoint: Endpoint, timeout: Duration) -> Self {
        Self { endpoint, timeout }
    }
    pub fn owner(&self) -> Owner {
        self.endpoint.owner
    }
    /// A shutdown acknowledgement precedes owner cleanup. Do not let the next
    /// CLI invocation attach to an owner that is already on its way out.
    pub async fn wait_closed(&self, store: &Store) -> Result<()> {
        tokio::time::timeout(self.timeout, async {
            loop {
                match Endpoint::read(store) {
                    Ok(current)
                        if current
                            .as_ref()
                            .is_none_or(|current| current.token != self.endpoint.token) =>
                    {
                        return Ok::<(), anyhow::Error>(());
                    }
                    Ok(_) => {}
                    // Windows rejects opening a file marked for deletion until
                    // its last reader closes it. Only an acknowledged shutdown
                    // uses this bounded wait; discovery keeps strict checks.
                    #[cfg(windows)]
                    Err(error)
                        if error
                            .downcast_ref::<std::io::Error>()
                            .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) => {}
                    Err(error) => return Err(error).context("等待后台退出时读取控制端点失败"),
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .context("等待后台退出超时")?
    }
    pub fn discover(store: &Store, timeout: Duration) -> Result<Option<Self>> {
        Ok(Endpoint::read(store)?.map(|endpoint| Self::new(endpoint, timeout)))
    }
    pub fn call<T: DeserializeOwned>(&self, operation: Command) -> Result<T> {
        let address = SocketAddr::from(([127, 0, 0, 1], self.endpoint.port));
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
            .context("无法连接本机客户端后台")?;
        stream.set_read_timeout(Some(self.timeout))?;
        stream.set_write_timeout(Some(self.timeout))?;
        let request = serde_json::to_vec(&Request {
            protocol: PROTOCOL,
            token: self.endpoint.token.clone(),
            operation,
        })?;
        ensure!(request.len() <= REQUEST_LIMIT, "命令超过 8 MiB 限制");
        stream.write_all(&(request.len() as u32).to_be_bytes())?;
        stream.write_all(&request)?;
        let mut length = [0; 4];
        stream.read_exact(&mut length)?;
        let length = u32::from_be_bytes(length) as usize;
        ensure!(length <= RESPONSE_LIMIT, "后台响应超过 32 MiB 限制");
        let mut bytes = vec![0; length];
        stream.read_exact(&mut bytes)?;
        decode_reply(&bytes)
    }
    pub async fn request<T: DeserializeOwned + Send + 'static>(
        &self,
        operation: Command,
    ) -> Result<T> {
        let exchange = async {
            let mut stream = tokio::time::timeout(
                Duration::from_secs(2),
                tokio::net::TcpStream::connect(("127.0.0.1", self.endpoint.port)),
            )
            .await??;
            let request = serde_json::to_vec(&Request {
                protocol: PROTOCOL,
                token: self.endpoint.token.clone(),
                operation,
            })?;
            ensure!(request.len() <= REQUEST_LIMIT, "命令超过 8 MiB 限制");
            stream.write_u32(request.len() as u32).await?;
            stream.write_all(&request).await?;
            let size = stream.read_u32().await? as usize;
            ensure!(size <= RESPONSE_LIMIT, "后台响应超过 32 MiB 限制");
            let mut bytes = vec![0; size];
            stream.read_exact(&mut bytes).await?;
            decode_reply(&bytes)
        };
        tokio::time::timeout(self.timeout, exchange).await?
    }
}

pub struct Server {
    task: JoinHandle<()>,
    subscriptions: JoinHandle<()>,
    network: JoinHandle<()>,
    endpoint: Endpoint,
    path: PathBuf,
    shutdown: watch::Receiver<bool>,
}
impl Server {
    pub fn shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown.clone()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
        self.subscriptions.abort();
        self.network.abort();
        if std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Endpoint>(&b).ok())
            .is_some_and(|endpoint| endpoint.token == self.endpoint.token)
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn authorized(request: &Request, endpoint: &Endpoint) -> bool {
    request.protocol == PROTOCOL
        && request.token.len() == endpoint.token.len()
        && request
            .token
            .bytes()
            .zip(endpoint.token.bytes())
            .fold(0, |sum, (a, b)| sum | (a ^ b))
            == 0
}

async fn until_disconnect<T>(
    stream: &mut tokio::net::TcpStream,
    cancellation: watch::Sender<bool>,
    operation: impl Future<Output = T>,
) -> (T, bool) {
    tokio::pin!(operation);
    tokio::select! {
        result = &mut operation => (result, false),
        _ = stream.read_u8() => {
            cancellation.send_replace(true);
            // Let an already-started installation finish its transaction.
            (operation.await, true)
        }
    }
}

pub async fn serve(engine: &Arc<Mutex<Engine>>, owner: Owner) -> Result<()> {
    let mut locked = engine.lock().await;
    if locked.is_remote() || locked.control_server.is_some() {
        return Ok(());
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let endpoint = Endpoint {
        protocol: PROTOCOL,
        port: listener.local_addr()?.port(),
        pid: std::process::id(),
        owner,
        token: format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        ),
    };
    let path = Endpoint::path(&locked.store);
    atomic_write(&path, &serde_json::to_vec(&endpoint)?)?;
    let weak = Arc::downgrade(engine);
    let captured = endpoint.clone();
    let (shutdown_tx, shutdown) = watch::channel(false);
    let task = tokio::spawn(async move {
        let permits = Arc::new(Semaphore::new(CONTROL_SLOTS as usize));
        let reclaim = (cfg!(all(target_os = "linux", target_env = "gnu"))
            && owner == Owner::Daemon)
            .then(|| Arc::new(Notify::new()));
        let idle_timer = tokio::time::sleep(VIEW_IDLE_DELAY);
        tokio::pin!(idle_timer);
        let mut reclaim_pending = false;
        loop {
            let connection = tokio::select! {
                biased;
                _ = async {
                    if let Some(reclaim) = &reclaim {
                        reclaim.notified().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {
                    reclaim_pending = true;
                    idle_timer.as_mut().reset(Instant::now() + VIEW_IDLE_DELAY);
                    continue;
                }
                _ = &mut idle_timer, if reclaim_pending => {
                    if let Ok(_idle) = permits.try_acquire_many(CONTROL_SLOTS) {
                        crate::platform::memory::release_unused_heap();
                        reclaim_pending = false;
                    } else {
                        idle_timer.as_mut().reset(Instant::now() + VIEW_IDLE_DELAY);
                    }
                    continue;
                }
                connection = listener.accept() => connection,
            };
            let Ok((mut stream, address)) = connection else {
                break;
            };
            if !address.ip().is_loopback() {
                continue;
            }
            let Ok(permit) = permits.clone().try_acquire_owned() else {
                continue;
            };
            let weak = weak.clone();
            let endpoint = captured.clone();
            let shutdown = shutdown_tx.clone();
            let reclaim = reclaim.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let incoming = async {
                    let length = stream.read_u32().await? as usize;
                    ensure!(length <= REQUEST_LIMIT, "命令过大");
                    let mut bytes = vec![0; length];
                    stream.read_exact(&mut bytes).await?;
                    Ok::<Request, anyhow::Error>(serde_json::from_slice(&bytes)?)
                };
                let operation = match tokio::time::timeout(Duration::from_secs(10), incoming).await
                {
                    Ok(Ok(request)) if authorized(&request, &endpoint) => request.operation,
                    _ => return,
                };
                let Some(engine) = weak.upgrade() else {
                    return;
                };
                let view_request = matches!(
                    &operation,
                    Command::Snapshot { .. } | Command::RuleDocument { .. }
                );
                let yaml_request = matches!(
                    &operation,
                    Command::GlobalOverrideDocument
                        | Command::SubscriptionSource { .. }
                        | Command::CheckGlobalOverride { .. }
                        | Command::SaveGlobalOverride { .. }
                );
                let (result, disconnected) = if matches!(
                    &operation,
                    Command::GeoUpdate
                        | Command::MihomoReleases
                        | Command::MihomoUpdate
                        | Command::MihomoInstall { .. }
                        | Command::UpdateInstall
                        | Command::UpdatePrepareTerminal
                        | Command::UpdateSelected { .. }
                        | Command::Import { .. }
                        | Command::SubscriptionSource { .. }
                ) {
                    let (cancellation, disconnected) = watch::channel(false);
                    until_disconnect(
                        &mut stream,
                        cancellation,
                        dispatch::execute(&engine, operation, owner, Some(disconnected)),
                    )
                    .await
                } else {
                    (
                        dispatch::execute(&engine, operation, owner, None).await,
                        false,
                    )
                };
                let shutting_down = result
                    .as_ref()
                    .is_ok_and(|value| value.shutdown_requested());
                if disconnected {
                    if shutting_down {
                        let _ = shutdown.send(true);
                    }
                    return;
                }
                let reply = match result {
                    Ok(result) => Reply {
                        result,
                        error: None,
                        geo_restore: None,
                        yaml_error: None,
                        yaml_details: None,
                    },
                    Err(error) => {
                        let secret = engine.lock().await.settings.secret.clone();
                        let yaml_error = error
                            .downcast_ref::<crate::config::documents::Recovery>()
                            .copied()
                            .map(YamlError::Recovery)
                            .or_else(|| {
                                error
                                    .downcast_ref::<crate::config::documents::SyntaxLocation>()
                                    .copied()
                                    .map(YamlError::Syntax)
                            });
                        Reply {
                            result: Value::Null.into(),
                            error: Some(format!("{error:#}").replace(&secret, "[密钥]")),
                            geo_restore: error
                                .downcast_ref::<clash_client_core::geodata::Restore>()
                                .copied(),
                            yaml_error,
                            yaml_details: (yaml_request
                                || error.is::<crate::config::documents::Recovery>())
                            .then(|| FailureDetails::from_error(&error))
                            .flatten(),
                        }
                    }
                };
                let large_source = matches!(
                    &reply.result,
                    Payload::RuleShortcutStatus { source_bytes, .. }
                        if *source_bytes >= LARGE_VIEW_BYTES
                );
                let bytes = serde_json::to_vec(&reply);
                drop(reply);
                if let Ok(mut bytes) = bytes {
                    let large_view =
                        large_source || (view_request && bytes.len() >= LARGE_VIEW_BYTES);
                    if bytes.len() > RESPONSE_LIMIT {
                        bytes = serde_json::to_vec(&Reply {
                            result: Value::Null,
                            error: Some("结果超过 32 MiB，请缩小查询范围".into()),
                            geo_restore: None,
                            yaml_error: None,
                            yaml_details: None,
                        })
                        .expect("static reply");
                    }
                    let _ = stream.write_u32(bytes.len() as u32).await;
                    let _ = stream.write_all(&bytes).await;
                    let _ = stream.shutdown().await;
                    drop(bytes);
                    if large_view && let Some(reclaim) = &reclaim {
                        reclaim.notify_one();
                    }
                }
                if shutting_down {
                    let _ = shutdown.send(true);
                }
            });
        }
    });
    locked.control_server = Some(Server {
        task,
        subscriptions: super::subscriptions::start(Arc::downgrade(engine), shutdown.clone()),
        network: super::network::start(Arc::downgrade(engine), shutdown.clone()),
        endpoint,
        path,
        shutdown,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn typed_snapshot_reply_keeps_the_existing_wire_format() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().into()).unwrap();
        let engine = Arc::new(Mutex::new(crate::engine::test_support::fixture(store)));
        let result = dispatch::execute(
            &engine,
            Command::Snapshot {
                scope: Scope::Home,
                header: true,
            },
            Owner::Daemon,
            None,
        )
        .await
        .unwrap();
        let Payload::Snapshot(poll) = &result else {
            panic!("snapshot must reach the encoder without a JSON value tree");
        };
        let expected = serde_json::to_value(poll).unwrap();
        let bytes = serde_json::to_vec(&Reply {
            result,
            error: None,
            geo_restore: None,
            yaml_error: None,
            yaml_details: None,
        })
        .unwrap();
        let legacy: Reply = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(legacy.result, expected);
        assert!(legacy.error.is_none());
        let decoded: Poll = decode_reply(&bytes).unwrap();
        assert_eq!(decoded.meta.owner, Owner::Daemon);
        assert!(!decoded.snapshot.running);
    }

    #[test]
    fn typed_reply_preserves_null_success_and_server_errors() {
        assert!(decode_reply::<()>(br#"{"result":null,"error":null}"#).is_ok());
        let error =
            decode_reply::<Poll>(br#"{"result":null,"error":"backend unavailable"}"#).unwrap_err();
        assert_eq!(error.to_string(), "backend unavailable");
        assert!(decode_reply::<Poll>(br#"{"result":null,"error":null}"#).is_err());
    }

    #[test]
    fn geo_recovery_retains_severity_and_details_across_control_connection() {
        use clash_client_core::geodata::Restore;
        for stage in [
            Restore::FilesFailed,
            Restore::RestartFailed,
            Restore::Restored,
        ] {
            let bytes = serde_json::to_vec(&Reply {
                result: Value::Null,
                error: Some(format!("{stage}: fixture")),
                geo_restore: Some(stage),
                yaml_error: None,
                yaml_details: None,
            })
            .unwrap();
            let error = decode_reply::<Value>(&bytes).unwrap_err();
            assert_eq!(
                Restore::notice(&error),
                (format!("{stage}: fixture"), stage.critical())
            );
        }
    }

    #[test]
    fn yaml_apply_recovery_severity_survives_the_local_control_connection() {
        use crate::config::documents::{ApplyStage, Failure, Operation, Recovery};
        let io = anyhow::Error::new(std::io::Error::from_raw_os_error(2))
            .context("synthetic source /fixture/private/secret.yaml");

        for recovery in [Recovery::Restored, Recovery::RuntimeFailed] {
            let failure = recovery.with_failure(ApplyStage::Commit, &io);
            let bytes = serde_json::to_vec(&Reply {
                result: Value::Null,
                error: Some(recovery.to_string()),
                geo_restore: None,
                yaml_error: Some(YamlError::Recovery(recovery)),
                yaml_details: FailureDetails::from_error(&failure),
            })
            .unwrap();
            let error = decode_reply::<()>(&bytes).unwrap_err();
            assert_eq!(error.downcast_ref::<Recovery>(), Some(&recovery));
            let incident = Failure::new(Operation::Apply, &error).incident();
            assert_eq!(incident["failed_stage"], "commit");
            assert_eq!(incident["os_code"], 2);
            assert!(!incident.to_string().contains("/fixture/private"));
        }
    }

    #[tokio::test]
    async fn missing_yaml_source_keeps_its_system_error_through_the_daemon() {
        use crate::config::{
            Profile,
            documents::{Failure, Operation},
            source_view::{Page, Position, Request, View},
        };

        let directory = tempfile::tempdir().unwrap();
        let store = Store::at(directory.path().into()).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let mut engine = crate::engine::test_support::fixture(store.clone());
        engine.profiles.push(Profile {
            id: id.clone(),
            name: "fixture".into(),
            source: "not-saved.yaml".into(),
            updated: 0,
            usage: None,
            builtin: false,
        });
        let engine = Arc::new(Mutex::new(engine));
        serve(&engine, Owner::Daemon).await.unwrap();
        let remote = Remote::discover(&store, Duration::from_secs(5))
            .unwrap()
            .unwrap();
        let error = remote
            .request::<Page>(Command::SubscriptionSource {
                request: Request {
                    profile: id.clone(),
                    view: View::Original,
                    show_credentials: false,
                    position: Position::From(0),
                    revision: None,
                },
            })
            .await
            .err()
            .expect("missing profile data");
        let incident = Failure::new(Operation::Original, &error).incident();
        assert_eq!(incident["io_kind"], "NotFound");
        assert_eq!(incident["os_code"], 2);
        assert!(!incident.to_string().contains(&id));
    }

    #[test]
    fn older_import_requests_keep_their_original_semantics() {
        let command: Command = serde_json::from_value(serde_json::json!({
            "command": "import",
            "name": "fixture",
            "source": "https://example.test/sub",
            "id": "existing"
        }))
        .unwrap();
        assert!(matches!(
            command,
            Command::Import {
                expect_current: false,
                ..
            }
        ));

        #[derive(serde::Deserialize)]
        #[serde(tag = "command", rename_all = "kebab-case")]
        enum OlderCommand {
            Import {
                name: String,
                source: String,
                id: Option<String>,
            },
        }
        let updated = serde_json::to_value(Command::Import {
            name: "fixture".into(),
            source: "https://example.test/sub".into(),
            id: Some("existing".into()),
            expect_current: true,
        })
        .unwrap();
        let OlderCommand::Import { name, source, id } = serde_json::from_value(updated).unwrap();
        assert_eq!(name, "fixture");
        assert_eq!(source, "https://example.test/sub");
        assert_eq!(id.as_deref(), Some("existing"));
    }

    #[tokio::test]
    async fn disconnected_download_is_signalled_and_allowed_to_finish_cleanup() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let client = tokio::net::TcpStream::connect(address).await.unwrap();
        let (mut server, _) = listener.accept().await.unwrap();
        let (cancellation, mut disconnected) = watch::channel(false);
        let (started, ready) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            until_disconnect(&mut server, cancellation, async move {
                started.send(()).unwrap();
                disconnected.changed().await.unwrap();
                assert!(*disconnected.borrow());
                42
            })
            .await
        });
        ready.await.unwrap();
        drop(client);
        assert_eq!(task.await.unwrap(), (42, true));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn shutdown_waits_for_a_delete_pending_endpoint_reader() {
        use std::os::windows::ffi::OsStrExt;
        let root = tempfile::tempdir().unwrap();
        let store = Store::at(root.path().to_owned()).unwrap();
        let endpoint = Endpoint {
            protocol: PROTOCOL,
            port: 1,
            pid: std::process::id(),
            owner: Owner::Daemon,
            token: "a".repeat(64),
        };
        let path = Endpoint::path(&store);
        atomic_write(&path, &serde_json::to_vec(&endpoint).unwrap()).unwrap();
        let reader = std::fs::File::open(&path).unwrap();
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        assert_ne!(
            unsafe { windows_sys::Win32::Storage::FileSystem::DeleteFileW(wide.as_ptr()) },
            0
        );
        let release = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            drop(reader);
        });
        Remote::new(endpoint, Duration::from_secs(5))
            .wait_closed(&store)
            .await
            .unwrap();
        release.await.unwrap();
        assert!(!path.exists());
    }
    #[test]
    fn protocol_and_secret_are_required_even_on_loopback() {
        let endpoint = Endpoint {
            protocol: PROTOCOL,
            port: 1,
            pid: 1,
            owner: Owner::Daemon,
            token: "a".repeat(64),
        };
        let mut request = Request {
            protocol: PROTOCOL,
            token: "a".repeat(64),
            operation: Command::Stop,
        };
        assert!(authorized(&request, &endpoint));
        request.token.replace_range(63.., "b");
        assert!(!authorized(&request, &endpoint));
        request.token = endpoint.token.clone();
        request.protocol += 1;
        assert!(!authorized(&request, &endpoint));
    }
}
