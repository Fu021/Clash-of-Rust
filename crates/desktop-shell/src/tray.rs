//! Native tray uses AppKit's main thread on macOS, its own thread elsewhere.
use crate::{config::Language, messages};
use std::{
    sync::{OnceLock, mpsc},
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, mpsc as async_channel, watch};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};
mod startup_diagnostics;

const NATIVE_START_TIMEOUT: Duration =
    Duration::from_secs(if cfg!(target_os = "linux") { 15 } else { 5 });
pub const FOREGROUND_START_TIMEOUT: Duration = if cfg!(target_os = "linux") {
    Duration::from_secs(180)
} else {
    NATIVE_START_TIMEOUT
};
pub const BACKGROUND_START_TIMEOUT: Duration =
    Duration::from_secs(if cfg!(target_os = "linux") { 240 } else { 120 });

#[derive(Debug, Clone)]
pub enum Command {
    Show,
    Rule,
    Global,
    Direct,
    SystemProxy,
    Tun,
    ProxyOff,
    /// The menu is about to open, or its refresh entry was used.
    LoadNodes,
    Select(String, String),
    Exit,
}
struct Events {
    sender: async_channel::UnboundedSender<Command>,
    receiver: Mutex<async_channel::UnboundedReceiver<Command>>,
    commands: std::sync::Mutex<Vec<(tray_icon::menu::MenuId, Command)>>,
}
static EVENTS: OnceLock<Events> = OnceLock::new();

pub async fn next() -> Option<Command> {
    EVENTS.get()?.receiver.lock().await.recv().await
}

/// Starts before fonts and Geo data are loaded. A login session may not have
/// its StatusNotifier host yet; retry without blocking the GUI thread.
pub struct Startup {
    ready: mpsc::Receiver<Result<Guard, String>>,
    cancel: mpsc::Sender<()>,
    diagnostics: std::sync::Arc<std::sync::Mutex<startup_diagnostics::Diagnostics>>,
    language: Language,
}

impl Startup {
    #[cfg(not(target_os = "macos"))]
    pub fn new(timeout: Duration, language: Language) -> Self {
        let (ready_tx, ready) = mpsc::channel();
        let (cancel, cancelled) = mpsc::channel();
        let started = Instant::now();
        let diagnostics = std::sync::Arc::new(std::sync::Mutex::new(
            startup_diagnostics::Diagnostics::new(timeout),
        ));
        let report = diagnostics.clone();
        std::thread::spawn(move || {
            let deadline = started + timeout;
            loop {
                if !matches!(cancelled.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                    return;
                }
                report.lock().unwrap().attempt();
                match start(language) {
                    Ok(guard) => {
                        report.lock().unwrap().success();
                        // A dropped receiver also drops the guard and native icon.
                        let _ = ready_tx.send(Ok(guard));
                        return;
                    }
                    Err(error) => {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        report
                            .lock()
                            .unwrap()
                            .failure(&error.to_string(), remaining.is_zero());
                        if remaining.is_zero() {
                            let _ = ready_tx.send(Err(error.to_string()));
                            return;
                        }
                        if !matches!(
                            cancelled.recv_timeout(remaining.min(Duration::from_millis(250))),
                            Err(mpsc::RecvTimeoutError::Timeout)
                        ) {
                            return;
                        }
                    }
                }
            }
        });
        Self {
            ready,
            cancel,
            diagnostics,
            language,
        }
    }

    #[cfg(target_os = "macos")]
    pub fn new(timeout: Duration, language: Language) -> Self {
        let (sender, ready) = mpsc::channel();
        let (cancel, cancelled) = mpsc::channel();
        let diagnostics = std::sync::Arc::new(std::sync::Mutex::new(
            startup_diagnostics::Diagnostics::new(timeout),
        ));
        MAC_PENDING.lock().unwrap().push(MacPending {
            ready: sender,
            cancelled,
            timeout,
            deadline: None,
            diagnostics: diagnostics.clone(),
            language,
        });
        Self {
            ready,
            cancel,
            diagnostics,
            language,
        }
    }

    pub fn diagnostics(&self) -> serde_json::Value {
        self.diagnostics.lock().unwrap().snapshot()
    }

    pub fn poll(&self) -> Option<Result<Guard, String>> {
        match self.ready.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(messages::tray_startup_ended(self.language).into()))
            }
        }
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        let _ = self.cancel.send(());
    }
}

pub struct Guard {
    shutdown: Option<Box<dyn FnOnce() + Send>>,
    updates: watch::Sender<State>,
    thread_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeDelay {
    Testing,
    Measured(Option<u32>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRow {
    pub name: String,
    pub delay: NodeDelay,
}

impl NodeRow {
    fn text(&self, language: Language) -> String {
        // Windows aligns text after a tab in its own column on the right.
        let gap = if cfg!(windows) { "\t" } else { "    " };
        let delay = match self.delay {
            NodeDelay::Testing => messages::tray_testing(language).into(),
            NodeDelay::Measured(delay) => crate::proxy_order::delay_label_in(delay, language),
        };
        format!("{}{gap}{delay}", self.name)
    }
}

/// Rows in display order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeMenu {
    pub group: String,
    pub selected: String,
    pub rows: Vec<NodeRow>,
    pub more: bool,
    pub locked: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct State {
    language: Language,
    mode: String,
    system_proxy: bool,
    tun: bool,
    running: bool,
    nodes: Option<std::sync::Arc<NodeMenu>>,
    speed: Option<(u64, u64)>,
}

impl State {
    fn new(language: Language) -> Self {
        Self {
            language,
            mode: String::new(),
            system_proxy: false,
            tun: false,
            running: false,
            nodes: None,
            speed: None,
        }
    }
}

fn tray_icon(kind: crate::icons::Kind) -> Icon {
    Icon::from_rgba(
        crate::icons::pixels(kind).to_vec(),
        crate::icons::SIZE,
        crate::icons::SIZE,
    )
    .expect("committed tray icons must contain valid RGBA pixels")
}

fn update_icon(icon: &tray_icon::TrayIcon, kind: &mut crate::icons::Kind, state: &State) {
    let next = crate::icons::tray_kind(state.system_proxy, state.tun);
    if next != *kind {
        #[cfg(target_os = "macos")]
        let result = icon.set_icon_templated(Some(tray_icon(next)));
        #[cfg(not(target_os = "macos"))]
        let result = icon.set_icon(Some(tray_icon(next)));
        if result.is_ok() {
            *kind = next;
        }
    }
    let title = state
        .speed
        .map(|(up, down)| format!("↑ {}  ↓ {}", speed(up), speed(down)));
    // Windows has no native tray title; its tooltip and menu show the rates.
    #[cfg(target_os = "macos")]
    icon.set_title(title.as_deref());
    #[cfg(target_os = "linux")]
    icon.set_title(Some(title.as_deref().unwrap_or("Clash of Rust")));
    let tooltip = title.as_ref().map_or_else(
        || "Clash of Rust".into(),
        |s| format!("Clash of Rust · {s}"),
    );
    let _ = icon.set_tooltip(Some(tooltip));
}

fn speed(value: u64) -> String {
    if value >= 1024 * 1024 {
        format!("{:.1}M/s", value as f64 / 1048576.0)
    } else {
        format!("{}K/s", value / 1024)
    }
}

impl Guard {
    pub fn update(&self, snapshot: &crate::engine::Snapshot, language: Language) {
        self.publish(snapshot, language, false);
    }

    /// Native check items toggle before their command is delivered. Reapply
    /// confirmed state even when clicking an already-selected mode.
    pub fn refresh(&self, snapshot: &crate::engine::Snapshot, language: Language) {
        self.publish(snapshot, language, true);
    }

    pub fn nodes(&self, nodes: Option<NodeMenu>) {
        if self.updates.send_if_modified(|state| {
            if state.nodes.as_deref() == nodes.as_ref() {
                false
            } else {
                state.nodes = nodes.map(std::sync::Arc::new);
                true
            }
        }) {
            self.wake();
        }
    }
    pub fn speed(&self, snapshot: &crate::engine::Snapshot, enabled: bool) {
        let speed = enabled.then_some((snapshot.upload_rate, snapshot.download_rate));
        if self.updates.send_if_modified(|state| {
            if state.speed == speed {
                false
            } else {
                state.speed = speed;
                true
            }
        }) {
            self.wake();
        }
    }

    fn publish(&self, snapshot: &crate::engine::Snapshot, language: Language, force: bool) {
        let changed = self.updates.send_if_modified(|current| {
            if !force
                && current.language == language
                && current.mode == snapshot.mode
                && current.system_proxy == snapshot.system_proxy
                && current.tun == snapshot.tun
                && current.running == snapshot.running
            {
                false
            } else {
                current.language = language;
                current.mode.clone_from(&snapshot.mode);
                current.system_proxy = snapshot.system_proxy;
                current.tun = snapshot.tun;
                current.running = snapshot.running;
                if !snapshot.running {
                    current.nodes = None;
                }
                true
            }
        });
        if !changed {
            return;
        }
        self.wake();
    }

    fn wake(&self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                self.thread_id,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 1,
                0,
                0,
            );
        }
        #[cfg(not(windows))]
        let _ = self.thread_id;
    }
}

struct Checks {
    language: Language,
    show: MenuItem,
    routing_mode: Submenu,
    modes: [(CheckMenuItem, &'static str); 3],
    system_proxy: CheckMenuItem,
    tun: CheckMenuItem,
    off: CheckMenuItem,
    nodes: Submenu,
    node_items: Vec<CheckMenuItem>,
    last_nodes: Option<std::sync::Arc<NodeMenu>>,
    nodes_ready: bool,
    traffic: MenuItem,
    exit: MenuItem,
}

impl Checks {
    fn update(&mut self, state: State) {
        let language = state.language;
        let language_changed = self.language != language;
        if language_changed {
            self.language = language;
            self.show.set_text(messages::tray_show(language));
            self.routing_mode.set_text(messages::tray_mode(language));
            for ((item, _), text) in self.modes.iter().zip([
                messages::tray_rule(language),
                messages::tray_global(language),
                messages::tray_direct(language),
            ]) {
                item.set_text(text);
            }
            self.system_proxy
                .set_text(messages::tray_system_proxy(language));
            self.tun.set_text(messages::tray_tun(language));
            self.off.set_text(messages::tray_off(language));
            self.exit.set_text(messages::tray_close(language));
        }
        for (item, mode) in &self.modes {
            item.set_checked(state.running && state.mode == *mode);
            item.set_enabled(state.running);
        }
        self.system_proxy.set_checked(state.system_proxy);
        self.system_proxy.set_enabled(state.running);
        self.tun.set_checked(state.tun);
        self.tun.set_enabled(state.running);
        self.off.set_checked(!state.system_proxy && !state.tun);
        self.traffic.set_text(state.speed.map_or_else(
            || messages::tray_speed_off(language).into(),
            |(up, down)| format!("↑ {}  ↓ {}", speed(up), speed(down)),
        ));
        if !language_changed && self.relabel_nodes(state.nodes.as_ref(), language) {
            self.last_nodes = state.nodes;
        } else if language_changed || !self.nodes_ready || self.last_nodes != state.nodes {
            self.nodes_ready = true;
            if let Some(events) = EVENTS.get() {
                let mut commands = events.commands.lock().unwrap();
                commands.retain(|(_, command)| !matches!(command, Command::Select(..)));
                while self.nodes.remove_at(0).is_some() {}
                self.node_items.clear();
                if let Some(nodes) = &state.nodes {
                    self.nodes.set_text(if nodes.locked {
                        messages::tray_locked_group(language, &nodes.group)
                    } else {
                        messages::tray_node_group(language, &nodes.group)
                    });
                    for row in &nodes.rows {
                        let item = CheckMenuItem::new(
                            row.text(language),
                            state.running && !nodes.locked,
                            row.name == nodes.selected,
                            None,
                        );
                        if self.nodes.append(&item).is_ok() {
                            commands.push((
                                item.id().clone(),
                                Command::Select(nodes.group.clone(), row.name.clone()),
                            ));
                            self.node_items.push(item);
                        }
                    }
                    if nodes.more {
                        let _ = self.nodes.append(&MenuItem::new(
                            messages::tray_more_nodes(language),
                            false,
                            None,
                        ));
                    }
                } else {
                    self.nodes.set_text(messages::tray_nodes(language));
                    let _ = self.nodes.append(&MenuItem::new(
                        messages::tray_no_group(language),
                        false,
                        None,
                    ));
                }
                let refresh =
                    MenuItem::new(messages::tray_refresh_nodes(language), state.running, None);
                let _ = self.nodes.append(&refresh);
                commands.retain(|(_, command)| !matches!(command, Command::LoadNodes));
                commands.push((refresh.id().clone(), Command::LoadNodes));
            }
            self.last_nodes = state.nodes;
        }
        // Native menu items toggle before the core accepts the selection.
        // Restore confirmed marks even when the group contents did not change.
        if let Some(nodes) = &self.last_nodes {
            for (item, row) in self.node_items.iter().zip(&nodes.rows) {
                let selected = row.name == nodes.selected;
                if item.is_checked() != selected {
                    item.set_checked(selected);
                }
                if item.is_enabled() != (state.running && !nodes.locked) {
                    item.set_enabled(state.running && !nodes.locked);
                }
            }
        }
    }

    /// Reuses the items of an unchanged layout. New delays or another order
    /// then never close or scroll a submenu that is already open.
    fn relabel_nodes(&self, next: Option<&std::sync::Arc<NodeMenu>>, language: Language) -> bool {
        let (Some(last), Some(next), Some(events)) = (&self.last_nodes, next, EVENTS.get()) else {
            return false;
        };
        if last.group != next.group
            || last.locked != next.locked
            || last.more != next.more
            || last.rows.len() != next.rows.len()
            || self.node_items.len() != next.rows.len()
        {
            return false;
        }
        let mut commands = events.commands.lock().unwrap();
        for ((item, old), new) in self.node_items.iter().zip(&last.rows).zip(&next.rows) {
            if old == new {
                continue;
            }
            item.set_text(new.text(language));
            if old.name != new.name
                && let Some((_, command)) = commands.iter_mut().find(|(id, _)| id == item.id())
            {
                *command = Command::Select(next.group.clone(), new.name.clone());
            }
        }
        true
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(stop) = self.shutdown.take() {
            stop();
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn start(language: Language) -> anyhow::Result<Guard> {
    #[cfg(any(windows, target_os = "linux"))]
    crate::platform::ensure_tray_available()?;
    let events = events();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    // Only the newest state matters; a stalled tray must not accumulate polls.
    let (update_tx, mut update_rx) = watch::channel(State::new(language));
    std::thread::spawn(move || {
        #[cfg(windows)]
        let thread_id = unsafe {
            // Ensure the native message queue exists before publishing the thread id.
            let mut message = std::mem::zeroed();
            windows_sys::Win32::UI::WindowsAndMessaging::PeekMessageW(
                &mut message,
                std::ptr::null_mut(),
                0,
                0,
                0,
            );
            windows_sys::Win32::System::Threading::GetCurrentThreadId()
        };
        let created = create_native(events, language);
        match created {
            #[cfg_attr(windows, allow(unused_mut))]
            Ok((icon, mut checks)) => {
                let mut icon_kind = crate::icons::Kind::App;
                #[cfg(windows)]
                let ready = ready_tx.send(Ok(thread_id));
                #[cfg(not(windows))]
                let ready = ready_tx.send(Ok(0u32));
                if ready.is_err() {
                    return;
                }
                #[cfg(windows)]
                unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::*;
                    open_menu::install(checks, update_rx.clone());
                    let mut message = std::mem::zeroed();
                    while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                        if update_rx.has_changed().unwrap_or(false) {
                            let state = update_rx.borrow_and_update().clone();
                            update_icon(&icon, &mut icon_kind, &state);
                        }
                        open_menu::update();
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                        open_menu::unwatch();
                    }
                    open_menu::remove();
                }
                #[cfg(not(windows))]
                loop {
                    if stop_rx.try_recv().is_ok() {
                        break;
                    }
                    match update_rx.has_changed() {
                        Ok(true) => {
                            let state = update_rx.borrow_and_update().clone();
                            update_icon(&icon, &mut icon_kind, &state);
                            checks.update(state);
                        }
                        Ok(false) => {}
                        Err(_) => break,
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                drop(icon);
            }
            Err(error) => {
                let _ = ready_tx.send(Err(error.to_string()));
            }
        }
        drop(stop_rx);
    });
    let id = ready_rx
        .recv_timeout(NATIVE_START_TIMEOUT)
        .map_err(|e| anyhow::anyhow!(e))?
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(Guard {
        updates: update_tx,
        thread_id: id,
        shutdown: Some(Box::new(move || {
            #[cfg(windows)]
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    id,
                    windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT,
                    0,
                    0,
                );
            }
            #[cfg(not(windows))]
            let _ = id;
            let _ = stop_tx.send(());
        })),
    })
}

/// An open Windows menu runs its own message loop, which drops the thread
/// messages used for wake-ups. A timer keeps the items current until it closes.
#[cfg(windows)]
mod open_menu {
    use super::{Checks, State, watch};
    use std::cell::{Cell, RefCell};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{KillTimer, SetTimer},
    };

    thread_local! {
        static MENU: RefCell<Option<(Checks, watch::Receiver<State>)>> = const { RefCell::new(None) };
        static TIMER: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn install(checks: Checks, updates: watch::Receiver<State>) {
        MENU.with_borrow_mut(|menu| *menu = Some((checks, updates)));
    }

    pub(super) fn remove() {
        MENU.with_borrow_mut(|menu| *menu = None);
    }

    pub(super) fn update() {
        MENU.with(|menu| {
            if let Ok(mut menu) = menu.try_borrow_mut()
                && let Some((checks, updates)) = menu.as_mut()
                && updates.has_changed().unwrap_or(false)
            {
                let state = updates.borrow_and_update().clone();
                checks.update(state);
            }
        });
    }

    /// Called on the tray thread right before the menu opens.
    pub(super) fn watch() {
        unwatch();
        TIMER.set(unsafe { SetTimer(std::ptr::null_mut(), 0, 100, Some(tick)) });
    }

    pub(super) fn unwatch() {
        let timer = TIMER.replace(0);
        if timer != 0 {
            unsafe { KillTimer(std::ptr::null_mut(), timer) };
        }
    }

    unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
        update();
    }
}

fn events() -> &'static Events {
    EVENTS.get_or_init(|| {
        let (sender, receiver) = async_channel::unbounded_channel();
        // Native handlers can only be set once. Keep the current menu IDs
        // separately so a retried creation never retains a failed menu.
        MenuEvent::set_event_handler(Some(|event: MenuEvent| {
            if let Some(events) = EVENTS.get()
                && let Ok(commands) = events.commands.lock()
                && let Some((_, command)) = commands.iter().find(|(id, _)| *id == event.id)
            {
                let _ = events.sender.send(command.clone());
            }
        }));
        TrayIconEvent::set_event_handler(Some(|event| {
            // Every platform reports this press before showing the menu.
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Right,
                    button_state: MouseButtonState::Down,
                    ..
                }
            ) && let Some(events) = EVENTS.get()
            {
                let _ = events.sender.send(Command::LoadNodes);
            }
            #[cfg(windows)]
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Right,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                open_menu::watch();
            }
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) && let Some(events) = EVENTS.get()
            {
                let _ = events.sender.send(Command::Show);
            }
        }));
        Events {
            sender,
            receiver: Mutex::new(receiver),
            commands: std::sync::Mutex::new(Vec::new()),
        }
    })
}

fn create_native(
    events: &Events,
    language: Language,
) -> anyhow::Result<(tray_icon::TrayIcon, Checks)> {
    let menu = Menu::new();
    let mut commands = Vec::new();
    let show = MenuItem::new(messages::tray_show(language), true, None);
    menu.append(&show)?;
    commands.push((show.id().clone(), Command::Show));
    menu.append(&PredefinedMenuItem::separator())?;
    let system_proxy =
        CheckMenuItem::new(messages::tray_system_proxy(language), false, false, None);
    let tun = CheckMenuItem::new(messages::tray_tun(language), false, false, None);
    let off = CheckMenuItem::new(messages::tray_off(language), true, true, None);
    menu.append_items(&[&system_proxy, &tun, &off])?;
    menu.append(&PredefinedMenuItem::separator())?;
    let modes = Submenu::new(messages::tray_mode(language), true);
    let rule = CheckMenuItem::new(messages::tray_rule(language), false, false, None);
    let global = CheckMenuItem::new(messages::tray_global(language), false, false, None);
    let direct = CheckMenuItem::new(messages::tray_direct(language), false, false, None);
    for (item, command) in [
        (&rule, Command::Rule),
        (&global, Command::Global),
        (&direct, Command::Direct),
    ] {
        modes.append(item)?;
        commands.push((item.id().clone(), command));
    }
    menu.append(&modes)?;
    let nodes = Submenu::new(messages::tray_nodes(language), true);
    let refresh = MenuItem::new(messages::tray_load_nodes(language), true, None);
    nodes.append(&refresh)?;
    menu.append(&nodes)?;
    commands.push((refresh.id().clone(), Command::LoadNodes));
    let traffic = MenuItem::new(messages::tray_speed_off(language), false, None);
    menu.append(&traffic)?;
    let exit = MenuItem::new(messages::tray_close(language), true, None);
    menu.append(&exit)?;
    commands.push((system_proxy.id().clone(), Command::SystemProxy));
    commands.push((tun.id().clone(), Command::Tun));
    commands.push((off.id().clone(), Command::ProxyOff));
    commands.push((exit.id().clone(), Command::Exit));
    let checks = Checks {
        language,
        show,
        routing_mode: modes,
        modes: [(rule, "rule"), (global, "global"), (direct, "direct")],
        system_proxy,
        tun,
        off,
        nodes,
        node_items: Vec::new(),
        last_nodes: None,
        nodes_ready: false,
        traffic,
        exit,
    };
    let builder = TrayIconBuilder::new()
        .with_tooltip("Clash of Rust")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false);
    // A text title beside the icon wastes scarce menu-bar space on notched Macs.
    // AppKit template artwork follows the menu bar's light/dark appearance.
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(tray_icon(crate::icons::Kind::App));
    #[cfg(not(target_os = "macos"))]
    let builder = builder
        .with_title("Clash of Rust")
        .with_icon(tray_icon(crate::icons::Kind::App));
    let icon = builder.build()?;
    #[cfg(target_os = "macos")]
    configure_mac_item(&icon);
    *events.commands.lock().unwrap() = commands;
    Ok((icon, checks))
}

#[cfg(target_os = "macos")]
struct MacPending {
    ready: mpsc::Sender<Result<Guard, String>>,
    cancelled: mpsc::Receiver<()>,
    timeout: Duration,
    deadline: Option<Instant>,
    diagnostics: std::sync::Arc<std::sync::Mutex<startup_diagnostics::Diagnostics>>,
    language: Language,
}
#[cfg(target_os = "macos")]
static MAC_PENDING: std::sync::Mutex<Vec<MacPending>> = std::sync::Mutex::new(Vec::new());
#[cfg(target_os = "macos")]
struct MacNative {
    icon: tray_icon::TrayIcon,
    checks: Checks,
    kind: crate::icons::Kind,
    updates: watch::Receiver<State>,
    stop: mpsc::Receiver<()>,
    retry_after: Instant,
}
#[cfg(target_os = "macos")]
thread_local! {
    static MAC_NATIVE: std::cell::RefCell<Option<MacNative>> = const { std::cell::RefCell::new(None) };
}
/// Called by the native desktop adapter after AppKit's event loop has started.
/// Native creation, mutation and final destruction all stay on this thread.
#[cfg(target_os = "macos")]
pub fn pump() {
    assert!(
        unsafe { libc::pthread_main_np() } != 0,
        "AppKit tray must stay on the main thread"
    );
    MAC_NATIVE.with_borrow_mut(|native| {
        if let Some(value) = native {
            if !matches!(value.stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                *native = None;
            } else {
                if value.updates.has_changed().unwrap_or(false) {
                    let state = value.updates.borrow_and_update().clone();
                    update_icon(&value.icon, &mut value.kind, &state);
                    value.checks.update(state);
                }
                let now = Instant::now();
                if now >= value.retry_after && !mac_item_healthy(&value.icon) {
                    // A successful builder alone does not prove that AppKit
                    // installed its status window. Recover a lost native item
                    // while preserving its owner, menu IDs and confirmed state.
                    value.retry_after = now + Duration::from_secs(5);
                    let repair = value
                        .icon
                        .set_visible(false)
                        .and_then(|()| value.icon.set_visible(true));
                    let language = value.updates.borrow().language;
                    if let Err(error) = repair {
                        eprintln!("{}", messages::tray_recovery_failed(language, error));
                    } else {
                        configure_mac_item(&value.icon);
                        eprintln!("{}", messages::tray_recovered(language));
                    }
                }
            }
        }
    });
    MAC_PENDING.lock().unwrap().retain_mut(|pending| {
        if !matches!(pending.cancelled.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            return false;
        }
        // Mac startup waits for the GUI loop, unlike the background-thread
        // implementation. Cold fonts/Geo loading must not consume this budget.
        let deadline = *pending
            .deadline
            .get_or_insert_with(|| Instant::now() + pending.timeout);
        pending.diagnostics.lock().unwrap().attempt();
        match start(pending.language) {
            Ok(guard) => {
                pending.diagnostics.lock().unwrap().success();
                let _ = pending.ready.send(Ok(guard));
                false
            }
            Err(error) if Instant::now() >= deadline => {
                pending
                    .diagnostics
                    .lock()
                    .unwrap()
                    .failure(&error.to_string(), true);
                let _ = pending.ready.send(Err(error.to_string()));
                false
            }
            Err(error) => {
                pending
                    .diagnostics
                    .lock()
                    .unwrap()
                    .failure(&error.to_string(), false);
                true
            }
        }
    });
}
#[cfg(target_os = "macos")]
fn start(language: Language) -> anyhow::Result<Guard> {
    anyhow::ensure!(
        unsafe { libc::pthread_main_np() } != 0,
        messages::tray_main_thread(language)
    );
    let mtm = objc2_foundation::MainThreadMarker::new().unwrap();
    anyhow::ensure!(
        objc2_app_kit::NSApplication::sharedApplication(mtm).isRunning(),
        messages::tray_waiting_for_event_loop(language)
    );
    anyhow::ensure!(
        MAC_NATIVE.with_borrow(Option::is_none),
        messages::tray_already_started(language)
    );
    let (icon, checks) = create_native(events(), language)?;
    let (updates, receiver) = watch::channel(State::new(language));
    let (stop, stopped) = mpsc::channel();
    MAC_NATIVE.with_borrow_mut(|native| {
        *native = Some(MacNative {
            icon,
            checks,
            kind: crate::icons::Kind::App,
            updates: receiver,
            stop: stopped,
            retry_after: Instant::now(),
        })
    });
    Ok(Guard {
        updates,
        thread_id: 0,
        shutdown: Some(Box::new(move || {
            let _ = stop.send(());
        })),
    })
}

#[cfg(target_os = "macos")]
fn configure_mac_item(icon: &tray_icon::TrayIcon) {
    use objc2_app_kit::NSAutoresizingMaskOptions;
    let mtm = objc2_foundation::MainThreadMarker::new().unwrap();
    if let Some(item) = icon.ns_status_item() {
        item.setVisible(true);
        if let Some(button) = item.button(mtm) {
            for view in button.subviews() {
                // tray-icon snapshots the button's initial frame, which
                // can have zero height before AppKit finishes its layout. Keep
                // its mouse-event view attached to the final button bounds.
                if view.class().name() == c"TaoTrayTarget" {
                    view.setAutoresizingMask(
                        NSAutoresizingMaskOptions::ViewWidthSizable
                            | NSAutoresizingMaskOptions::ViewHeightSizable,
                    );
                    view.setFrame(button.bounds());
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn mac_item_healthy(icon: &tray_icon::TrayIcon) -> bool {
    let mtm = objc2_foundation::MainThreadMarker::new().unwrap();
    icon.ns_status_item().is_some_and(|item| {
        item.isVisible()
            && item.button(mtm).is_some_and(|button| {
                button.image().is_some()
                    && button.window().is_some_and(|window| {
                        // Fullscreen and automatic menu-bar hiding are normal;
                        // do not continually recreate an intentionally hidden bar.
                        window.isVisible() || !objc2_app_kit::NSMenu::menuBarVisible(mtm)
                    })
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishes_language_changes_without_a_network_change() {
        let (updates, mut receiver) = watch::channel(State::new(Language::English));
        let guard = Guard {
            shutdown: None,
            updates,
            thread_id: 0,
        };
        let snapshot = crate::engine::Snapshot::default();

        guard.update(&snapshot, Language::English);
        assert!(!receiver.has_changed().unwrap());
        for language in [Language::SimplifiedChinese, Language::English] {
            guard.update(&snapshot, language);
            assert!(receiver.has_changed().unwrap());
            assert_eq!(receiver.borrow_and_update().language, language);
        }
    }

    // Linux menus are plain data, so the real items can be checked anywhere.
    #[cfg(target_os = "linux")]
    #[test]
    fn new_delays_and_order_reuse_the_open_items() {
        let menu = |rows: &[(&str, NodeDelay)]| {
            Some(std::sync::Arc::new(NodeMenu {
                group: "Main".into(),
                selected: "b".into(),
                rows: rows
                    .iter()
                    .map(|(name, delay)| NodeRow {
                        name: (*name).into(),
                        delay: delay.clone(),
                    })
                    .collect(),
                more: false,
                locked: false,
            }))
        };
        let nodes = Submenu::new("Nodes", true);
        let item = || CheckMenuItem::new("", true, false, None);
        let mut checks = Checks {
            language: Language::English,
            show: MenuItem::new("", true, None),
            routing_mode: Submenu::new("", true),
            modes: [(item(), "rule"), (item(), "global"), (item(), "direct")],
            system_proxy: item(),
            tun: item(),
            off: item(),
            nodes,
            node_items: Vec::new(),
            last_nodes: None,
            nodes_ready: false,
            traffic: MenuItem::new("", false, None),
            exit: MenuItem::new("", true, None),
        };
        events();
        let mut state = State::new(Language::English);
        state.running = true;
        state.nodes = menu(&[("a", NodeDelay::Testing), ("b", NodeDelay::Testing)]);
        checks.update(state.clone());
        let ids: Vec<_> = checks.node_items.iter().map(|i| i.id().clone()).collect();
        assert_eq!(checks.node_items[0].text(), "a    Testing…");
        assert!(checks.node_items[1].is_checked());

        state.nodes = menu(&[
            ("b", NodeDelay::Measured(Some(42))),
            ("a", NodeDelay::Measured(Some(0))),
        ]);
        checks.update(state.clone());
        assert_eq!(
            ids,
            checks
                .node_items
                .iter()
                .map(|i| i.id().clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(checks.node_items[0].text(), "b    42 ms");
        assert_eq!(checks.node_items[1].text(), "a    Timed out");
        assert!(checks.node_items[0].is_checked() && !checks.node_items[1].is_checked());
        // A click must select the node now shown on the row.
        let commands = EVENTS.get().unwrap().commands.lock().unwrap().clone();
        let selected = commands
            .iter()
            .find(|(id, _)| *id == ids[0])
            .map(|(_, command)| command);
        assert!(
            matches!(selected, Some(Command::Select(group, node)) if group == "Main" && node == "b")
        );

        state.language = Language::SimplifiedChinese;
        checks.update(state.clone());
        assert_eq!(checks.node_items[1].text(), "a    超时");
        state.nodes = menu(&[("b", NodeDelay::Measured(None))]);
        checks.update(state);
        assert_eq!(checks.node_items.len(), 1);
        assert_eq!(checks.node_items[0].text(), "b    未测速");
    }
}
