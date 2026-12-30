//! Runs a downloaded core as a child of the app. The bundled core lives inside
//! the app process instead and never passes through here.
use anyhow::{Context, Result, bail, ensure};
use clash_mobile_runtime::{core::active_route, downloaded_core_config};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    os::{fd::RawFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, OnceLock, Weak, mpsc},
    time::{Duration, Instant},
};

const START_TIMEOUT: Duration = Duration::from_secs(20);
const RELOAD_TIMEOUT: Duration = Duration::from_secs(60);
const OUTPUT_LINES: usize = 20;

static CORE: Mutex<Option<CoreProcess>> = Mutex::new(None);

struct CoreProcess {
    child: Child,
    output: Arc<Mutex<VecDeque<String>>>,
    program: PathBuf,
    controller: Controller,
    tunnel: Option<RawFd>,
    activity: Arc<Mutex<Activity>>,
}

/// What the VPN notification shows.
#[derive(Clone, Default, Serialize)]
struct Activity {
    mode: String,
    node: String,
    up: u64,
    down: u64,
    /// The group that catches everything the rules leave over.
    #[serde(skip)]
    root: String,
}

#[derive(Clone, PartialEq, Eq)]
struct Controller {
    address: SocketAddr,
    secret: String,
}

fn lock() -> MutexGuard<'static, Option<CoreProcess>> {
    CORE.lock().unwrap_or_else(|error| error.into_inner())
}

/// Replace whatever is running with `program`. Android owns the VPN interface
/// behind `tunnel`; the child inherits that descriptor under the same number,
/// so it can only be handed over when the child starts.
pub fn start(program: &Path, home: &Path, raw: &str, tunnel: Option<RawFd>) -> Result<()> {
    let mut core = lock();
    if let Some(previous) = core.take() {
        previous.stop();
    }
    *core = Some(CoreProcess::start(program, home, raw, tunnel)?);
    Ok(())
}

/// Apply a configuration, keeping the process and its connections if possible.
pub fn reload(program: &Path, home: &Path, raw: &str, tunnel: Option<RawFd>) -> Result<()> {
    let mut core = lock();
    if let Some(running) = core.as_mut()
        && running.child.try_wait()?.is_none()
        && running.program == program
        && running.tunnel == tunnel
        && running.controller == controller(raw)?
    {
        let config = downloaded_core_config(raw, tunnel)?;
        running.controller.reload(&config)?;
        running.activity().root = active_route::root(raw)?;
        return Ok(());
    }
    if let Some(previous) = core.take() {
        previous.stop();
    }
    *core = Some(CoreProcess::start(program, home, raw, tunnel)?);
    Ok(())
}

pub fn stop() {
    if let Some(running) = lock().take() {
        running.stop();
    }
}

/// Why the core ended by itself, or `None` while it is running.
pub fn exited() -> Option<String> {
    let Ok(mut core) = CORE.try_lock() else {
        return None; // Starting or reloading.
    };
    let Some(running) = core.as_mut() else {
        return Some("内核未运行".into());
    };
    let status = running.child.try_wait().ok()??;
    Some(running.describe(&status.to_string()))
}

/// Mode, node and speeds as JSON; empty while the core starts or reloads.
pub fn status() -> String {
    CORE.try_lock()
        .ok()
        .and_then(|core| {
            let activity = core.as_ref()?.activity().clone();
            serde_json::to_string(&activity).ok()
        })
        .unwrap_or_default()
}

impl CoreProcess {
    fn start(program: &Path, home: &Path, raw: &str, tunnel: Option<RawFd>) -> Result<Self> {
        let controller = controller(raw)?;
        let config = downloaded_core_config(raw, tunnel)?;
        controller.await_free()?;
        let activity = Arc::new(Mutex::new(Activity {
            root: active_route::root(raw)?,
            ..Default::default()
        }));
        let mut command = command(program);
        command
            .arg("-d")
            .arg(home)
            .args(["-f", "-"])
            .current_dir(home)
            // The app decides whether the VPN has an IPv6 address.
            .env("SKIP_SYSTEM_IPV6_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: the closure only makes async-signal-safe system calls.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if let Some(tunnel) = tunnel
                    && libc::fcntl(tunnel, libc::F_SETFD, 0) < 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = spawn(command).context("无法启动内核")?;
        let output = Arc::new(Mutex::new(VecDeque::new()));
        for stream in [
            child
                .stdout
                .take()
                .map(|stream| Box::new(stream) as Box<dyn Read + Send>),
            child
                .stderr
                .take()
                .map(|stream| Box::new(stream) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            collect(stream, output.clone());
        }
        let input = child.stdin.take();
        let mut core = Self {
            child,
            output,
            program: program.into(),
            controller,
            tunnel,
            activity,
        };
        // A core that ends early closes the pipe; its output says why.
        let sent = input
            .context("内核没有标准输入")
            .and_then(|mut input| Ok(input.write_all(config.as_bytes())?));
        match core.await_ready().and(sent) {
            Ok(()) => {
                watch(core.controller.clone(), Arc::downgrade(&core.activity));
                Ok(core)
            }
            Err(error) => {
                core.stop();
                Err(error)
            }
        }
    }

    fn activity(&self) -> MutexGuard<'_, Activity> {
        self.activity
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn await_ready(&mut self) -> Result<()> {
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait()? {
                // Let the readers take the last lines.
                std::thread::sleep(Duration::from_millis(100));
                bail!("{}", self.describe(&status.to_string()));
            }
            if self
                .controller
                .request("GET", "/version", "", Duration::from_secs(2))
                .is_ok_and(|status| status == 200)
            {
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "{}",
                self.describe("等待内核启动超时")
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn describe(&self, status: &str) -> String {
        let output = self
            .output
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut text = format!("内核已停止（{status}）");
        for line in output.iter().rev().take(3).rev() {
            text.push('\n');
            text.push_str(line);
        }
        text
    }

    fn stop(mut self) {
        // SAFETY: the child has not been waited for, so its number is not reused.
        if matches!(self.child.try_wait(), Ok(None)) {
            unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGTERM) };
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Follow the speeds until the process is replaced or ends.
fn watch(controller: Controller, activity: Weak<Mutex<Activity>>) {
    std::thread::spawn(move || {
        let Ok(stream) = controller.send("GET", "/traffic", "", Duration::from_secs(10)) else {
            return;
        };
        let mut seconds = 0u32;
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { return };
            let Ok(speeds) = serde_json::from_str::<Value>(&line) else {
                continue; // A header.
            };
            let Some(activity) = activity.upgrade() else {
                return;
            };
            let get = || activity.lock().unwrap_or_else(|error| error.into_inner());
            {
                let mut activity = get();
                activity.up = speeds["up"].as_u64().unwrap_or(0);
                activity.down = speeds["down"].as_u64().unwrap_or(0);
            }
            if seconds.is_multiple_of(3) {
                let root = get().root.clone();
                if let Ok((mode, node)) = controller.selected(&root) {
                    let mut activity = get();
                    activity.mode = mode;
                    activity.node = node;
                }
            }
            seconds = seconds.wrapping_add(1);
        }
    });
}

/// Android 10 and later refuse to execute files from the app's own storage, but
/// the system's linker may still load them.
fn command(program: &Path) -> Command {
    #[cfg(target_os = "android")]
    if sdk() >= 29 {
        let mut command = Command::new(if cfg!(target_pointer_width = "64") {
            "/system/bin/linker64"
        } else {
            "/system/bin/linker"
        });
        command.arg(program);
        return command;
    }
    Command::new(program)
}

#[cfg(target_os = "android")]
fn sdk() -> u32 {
    let mut value = [0u8; libc::PROP_VALUE_MAX as usize];
    // SAFETY: the name is NUL-terminated and the buffer has the required size.
    let length = unsafe {
        libc::__system_property_get(c"ro.build.version.sdk".as_ptr(), value.as_mut_ptr().cast())
    };
    std::str::from_utf8(&value[..length.max(0) as usize])
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(29)
}

/// The parent-death signal follows the thread that started the child, so every
/// child starts from one thread that lives as long as the app.
fn spawn(mut command: Command) -> Result<Child> {
    type Job = (Command, mpsc::Sender<std::io::Result<Child>>);
    static STARTER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    let starter = STARTER.get_or_init(|| {
        let (sender, jobs) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for (mut command, reply) in jobs {
                let _ = reply.send(command.spawn());
            }
        });
        Mutex::new(sender)
    });
    let (reply, result) = mpsc::channel();
    command.process_group(0);
    starter
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .send((command, reply))
        .ok()
        .context("内核启动线程已结束")?;
    Ok(result.recv()??)
}

fn collect(stream: Box<dyn Read + Send>, output: Arc<Mutex<VecDeque<String>>>) {
    std::thread::spawn(move || {
        let mut stream = BufReader::new(stream);
        let mut line = Vec::new();
        loop {
            line.clear();
            // Bound a line without a newline, but keep draining the pipe.
            match stream.by_ref().take(4096).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {
                    let text = String::from_utf8_lossy(&line).trim().to_owned();
                    if text.is_empty() {
                        continue;
                    }
                    let mut output = output.lock().unwrap_or_else(|error| error.into_inner());
                    if output.len() == OUTPUT_LINES {
                        output.pop_front();
                    }
                    output.push_back(text);
                }
            }
        }
    });
}

fn controller(raw: &str) -> Result<Controller> {
    let (address, secret) = clash_mobile_runtime::runtime_controller(raw)?;
    Ok(Controller {
        address: address.parse().context("控制地址无效")?,
        secret,
    })
}

impl Controller {
    /// The bundled core closes its listeners in the background. Another program
    /// answering here later would look like a started core.
    fn await_free(&self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(3);
        while TcpStream::connect_timeout(&self.address, Duration::from_millis(500)).is_ok() {
            ensure!(Instant::now() < deadline, "控制端口已被占用");
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// The mode, and the node its default group currently ends at.
    fn selected(&self, root: &str) -> Result<(String, String)> {
        let configs = self.get("/configs")?;
        let mode = configs["mode"].as_str().unwrap_or_default().to_lowercase();
        let mut node = active_route::start(&mode, root).to_owned();
        for _ in 0..active_route::MAX_DEPTH {
            let path: String = node.bytes().map(|byte| format!("%{byte:02X}")).collect();
            let Ok(proxy) = self.get(&format!("/proxies/{path}")) else {
                break; // A node of a provider is not listed by itself.
            };
            match proxy["now"].as_str() {
                Some(next) if !next.is_empty() => node = next.into(),
                _ => break,
            }
        }
        Ok((mode, node))
    }

    fn get(&self, path: &str) -> Result<Value> {
        let mut response = String::new();
        self.send("GET", path, "", Duration::from_secs(2))?
            .take(1024 * 1024)
            .read_to_string(&mut response)?;
        ensure!(parse_status(&response)? == 200, "内核没有响应");
        let (_, body) = response.split_once("\r\n\r\n").context("内核没有响应")?;
        Ok(serde_json::from_str(body)?)
    }

    fn reload(&self, config: &str) -> Result<()> {
        let body = serde_json::json!({"payload": config}).to_string();
        let stream = self.send("PUT", "/configs?force=true", &body, RELOAD_TIMEOUT)?;
        let mut response = String::new();
        // The status arrives before a listener change can cut the connection.
        let read = stream.take(64 * 1024).read_to_string(&mut response);
        let status = parse_status(&response);
        if let Ok(200..=299) = status {
            return Ok(());
        }
        read?;
        let detail = response.split_once("\r\n\r\n").map_or("", |(_, body)| body);
        bail!("内核拒绝了新配置（{}）：{detail}", status?)
    }

    fn request(&self, method: &str, path: &str, body: &str, timeout: Duration) -> Result<u16> {
        let stream = self.send(method, path, body, timeout)?;
        let mut line = String::new();
        BufReader::new(stream).take(1024).read_line(&mut line)?;
        parse_status(&line)
    }

    fn send(&self, method: &str, path: &str, body: &str, timeout: Duration) -> Result<TcpStream> {
        // Answers to HTTP/1.0 are not chunked and end with the connection.
        let mut stream = TcpStream::connect_timeout(&self.address, Duration::from_secs(2))?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        write!(
            stream,
            "{method} {path} HTTP/1.0\r\nHost: {}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.address,
            self.secret,
            body.len()
        )?;
        Ok(stream)
    }
}

fn parse_status(response: &str) -> Result<u16> {
    response
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .context("内核没有响应")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Stands in for a core: serves the control address of the configuration on
    /// its standard input, and ends when asked to.
    const FAKE: &str = r#"#!/usr/bin/env python3
import http.server, json, os, re, sys, time
raw = sys.stdin.read()
if "broken-core" in raw:
    print("cannot use this configuration", flush=True)
    sys.exit(3)
address = re.search(r"external-controller: '?127\.0\.0\.1:(\d+)", raw)
descriptor = re.search(r"file-descriptor: (\d+)", raw)
class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_): pass
    def answer(self, status, value):
        self.send_response(status); self.end_headers()
        self.wfile.write(json.dumps(value).encode())
    def do_GET(self):
        if self.headers["Authorization"] != "Bearer secret": return self.answer(401, {})
        if self.path == "/traffic":
            self.send_response(200); self.end_headers()
            for _ in range(100):
                self.wfile.write(b'{"up":1,"down":2}\n'); time.sleep(0.05)
            return
        self.answer(200, {"/configs": {"mode": "rule"}, "/proxies/%50%69%63%6B": {"now": "Node"},
            "/version": {"version": "fake"}}.get(self.path, {}))
    def do_PUT(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if "rejected" in body["payload"]: return self.answer(400, {"message": "rejected by core"})
        self.send_response(204); self.end_headers()
if descriptor: os.fstat(int(descriptor[1]))
http.server.ThreadingHTTPServer(("127.0.0.1", int(address[1])), Handler).serve_forever()
"#;

    fn runtime(controller: u16, extra: &str) -> String {
        format!(
            "# cor-core: /core\nmixed-port: 0\nexternal-controller: 127.0.0.1:{controller}\nsecret: secret\nmode: rule\nipv6: false\ntun: {{enable: false}}\ndns: {{enable: false}}\nproxies: [{{name: Node, type: http, server: 127.0.0.1, port: 9}}]\nproxy-groups: [{{name: Pick, type: select, proxies: [Node]}}]\nrules: ['MATCH,Pick']\n{extra}"
        )
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn pid() -> u32 {
        lock().as_ref().unwrap().child.id()
    }

    fn alive(pid: u32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    /// `COR_TEST_CORE` runs the same steps with a real core.
    #[test]
    fn a_downloaded_core_starts_reloads_and_reports_its_end() {
        let home = tempfile::tempdir().unwrap();
        let program = std::env::var_os("COR_TEST_CORE").map_or_else(
            || {
                let path = home.path().join("core");
                std::fs::write(&path, FAKE).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
                path
            },
            PathBuf::from,
        );
        let real = std::env::var_os("COR_TEST_CORE").is_some();
        let port = free_port();
        let raw = runtime(port, "");

        start(&program, home.path(), &raw, None).unwrap();
        assert_eq!(exited(), None);
        let first = pid();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !status().contains(r#""node":"Node""#) {
            assert!(Instant::now() < deadline, "{}", status());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(status().contains(r#""mode":"rule""#), "{}", status());

        // The same address keeps the process; a rejected change keeps it running.
        reload(
            &program,
            home.path(),
            &runtime(port, "log-level: error\n"),
            None,
        )
        .unwrap();
        assert_eq!(pid(), first);
        let rejected = if real {
            runtime(port, "").replace("MATCH,Pick", "MATCH,Missing")
        } else {
            runtime(port, "# rejected\n").replace("Node, type", "rejected, type")
        };
        let error = reload(&program, home.path(), &rejected, None).unwrap_err();
        assert!(error.to_string().contains("内核拒绝了新配置"), "{error}");
        assert_eq!((exited(), pid()), (None, first));

        // A new address needs a new process.
        let moved = free_port();
        reload(&program, home.path(), &runtime(moved, ""), None).unwrap();
        assert!(!alive(first));

        let second = pid();
        // SAFETY: this test started the process and still owns it.
        unsafe { libc::kill(second as libc::pid_t, libc::SIGKILL) };
        let deadline = Instant::now() + Duration::from_secs(5);
        while exited().is_none() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(exited().unwrap().contains("signal: 9"));

        // A failed start names the reason and leaves nothing behind.
        if !real {
            // The descriptor reaches the child under the same number.
            use std::os::fd::AsRawFd;
            let file = std::fs::File::open("/dev/null").unwrap();
            start(&program, home.path(), &raw, Some(file.as_raw_fd())).unwrap();
            let link = std::fs::read_link(format!("/proc/{}/fd/{}", pid(), file.as_raw_fd()));
            assert_eq!(link.unwrap(), Path::new("/dev/null"));
            let broken = runtime(port, "").replace("Pick", "broken-core");
            let error = start(&program, home.path(), &broken, None).unwrap_err();
            assert!(
                error.to_string().contains("cannot use this configuration"),
                "{error}"
            );
        }
        stop();
        assert!(!alive(second));
        assert!(exited().unwrap().contains("未运行"));
    }
}
