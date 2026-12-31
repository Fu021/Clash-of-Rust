//! The renderer owns no Engine, settings writer, notification sender or tray.
use crate::{activation, apply, apply_if_current, intent, repaint, view_state};
use clash_client_core as yaml_core;
use clash_client_core::config::{Language, LanguagePreference};
use clash_client_ui::{
    AppWindow, Motion, Theme, ThemePackPalette, UiActions, UiData, UiGeometry, YamlDocument,
    YamlHighlight, models::ViewModels,
};
use clash_desktop_protocol::{self as wire, HostPacket, UiEvent, WindowCommand};
use slint::{
    ComponentHandle, Model, Timer,
    winit_030::{EventResult, WinitWindowAccessor, winit},
};
use std::{
    cell::{Cell, RefCell},
    io,
    rc::Rc,
    sync::mpsc,
    time::Duration,
};
#[path = "../../../crates/client-ui/shared/theme_pack.rs"]
mod theme_pack;
#[path = "../../../crates/client-ui/shared/yaml_document.rs"]
mod yaml_document;
thread_local! {static FRONTEND:RefCell<Option<Frontend>>=const{RefCell::new(None)};}
struct Frontend {
    window: AppWindow,
    models: ViewModels,
    pending_view: Option<wire::ViewState>,
    output: mpsc::Sender<UiEvent>,
    revision: Rc<Cell<u64>>,
    pending_copy: Rc<RefCell<Option<PendingCopy>>>,
    reclaim: Timer,
    theme_root: Option<std::path::PathBuf>,
}
struct PendingCopy {
    host_revision: i32,
    request_revision: i32,
    value: wire::Text,
}

fn project_copy(frame: &mut wire::Frame, pending: Option<PendingCopy>, displayed: (i32, bool)) {
    frame.copy_value = Default::default();
    if let Some(copy) = pending {
        frame.copy_failed |= frame.copy_revision == 0 || copy.host_revision != frame.copy_revision;
        frame.copy_revision = copy.request_revision;
        if !frame.copy_failed {
            frame.copy_value = copy.value;
        }
    } else {
        (frame.copy_revision, frame.copy_failed) = displayed;
    }
}

fn send(output: &mpsc::Sender<UiEvent>, event: UiEvent) {
    let _ = output.send(event);
}

fn send_yaml(
    window: &AppWindow,
    output: &mpsc::Sender<UiEvent>,
    result: anyhow::Result<clash_client_core::config::documents::Action>,
) {
    let document = window.global::<YamlDocument>();
    let id = document.get_request_id();
    let result = result
        .and_then(|action| serde_json::to_string(&action).map_err(Into::into))
        .and_then(|action| {
            output
                .send(UiEvent::Yaml {
                    id,
                    action: Some(action),
                })
                .map_err(|_| anyhow::anyhow!("无法连接本机客户端后台"))
        });
    if let Err(error) = result {
        yaml_document::respond(&document, id, Err(error.to_string()), yaml_language(window));
    }
}

fn yaml_language(window: &AppWindow) -> Language {
    LanguagePreference::from_tag(window.global::<UiData>().get_language().as_str())
        .unwrap_or_default()
        .resolve_desktop()
}

fn yaml_edit_attempt(text: &str, command: bool, alt: bool) -> bool {
    if matches!(text, "\u{8}" | "\u{7f}") {
        return true;
    }
    if command {
        return !alt && matches!(text, "v" | "V" | "x" | "X" | "z" | "Z" | "y" | "Y");
    }
    matches!(text, "\n" | "\r" | "\t")
        || text.chars().any(|character| {
            !character.is_control() && !('\u{f700}'..='\u{f8ff}').contains(&character)
        })
}

fn bind_yaml(window: &AppWindow, output: &mpsc::Sender<UiEvent>) {
    let document = window.global::<YamlDocument>();
    document.set_available(true);
    document.set_font_family(clash_client_ui::fonts::editor_font());
    document.set_external_editor(true);
    document.on_highlight_lines(yaml_document::highlight_lines);
    document.on_edit_attempt(|text, command, alt| yaml_edit_attempt(text.as_str(), command, alt));
    document.on_valid_query(|query| {
        clash_client_core::config::source_view::validate_query(&query).is_ok()
    });
    let weak = window.as_weak();
    let sender = output.clone();
    document.on_load(move |kind, argument| {
        if let Some(window) = weak.upgrade() {
            let document = window.global::<YamlDocument>();
            send_yaml(
                &window,
                &sender,
                yaml_document::load(&document, &kind, &argument),
            );
        }
    });
    let weak = window.as_weak();
    let sender = output.clone();
    document.on_write(move |apply| {
        if let Some(window) = weak.upgrade() {
            let document = window.global::<YamlDocument>();
            send_yaml(&window, &sender, yaml_document::write(&document, apply));
        }
    });
    let weak = window.as_weak();
    let sender = output.clone();
    document.on_external(move || {
        use clash_client_core::config::documents::Action;
        if let Some(window) = weak.upgrade() {
            let document = window.global::<YamlDocument>();
            if document.get_editable() && !document.get_writing() {
                document.set_request_id(document.get_request_id().wrapping_add(1));
                document.set_external_polling(false);
                document.set_error(Default::default());
                document.set_writing(true);
                send_yaml(
                    &window,
                    &sender,
                    Ok(Action::OpenExternal(document.get_text().to_string())),
                );
            }
        }
    });
    let weak = window.as_weak();
    let sender = output.clone();
    document.on_stop_external(move || {
        use clash_client_core::config::documents::Action;
        if let Some(window) = weak.upgrade() {
            let document = window.global::<YamlDocument>();
            if document.get_external_open() && !document.get_writing() {
                document.set_request_id(document.get_request_id().wrapping_add(1));
                document.set_external_polling(false);
                document.set_error(Default::default());
                document.set_writing(true);
                send_yaml(&window, &sender, Ok(Action::StopExternal));
            }
        }
    });
    let weak = window.as_weak();
    let sender = output.clone();
    document.on_poll_external(move || {
        use clash_client_core::config::{documents::Action, overrides};
        if let Some(window) = weak.upgrade() {
            let document = window.global::<YamlDocument>();
            if document.get_editable()
                && document.get_external_open()
                && !document.get_writing()
                && !document.get_external_polling()
            {
                document.set_request_id(document.get_request_id().wrapping_add(1));
                document.set_external_polling(true);
                send_yaml(
                    &window,
                    &sender,
                    Ok(Action::PollExternal(overrides::revision(
                        &document.get_text(),
                    ))),
                );
            }
        }
    });
    let weak = window.as_weak();
    let sender = output.clone();
    document.on_cancel(move || {
        if let Some(window) = weak.upgrade() {
            let id = window.global::<YamlDocument>().get_request_id();
            send(&sender, UiEvent::Yaml { id, action: None });
            let _ = slint::invoke_from_event_loop(
                clash_desktop_shell::platform::memory::release_unused_heap,
            );
        }
    });
    let weak = window.as_weak();
    document.on_edited(move || {
        if let Some(window) = weak.upgrade() {
            yaml_document::edited(&window.global::<YamlDocument>());
        }
    });
    let weak = window.as_weak();
    document.on_pointer_nudge(move || {
        // Replays the last pointer position after the editor scrolls under a
        // held drag, so TextInput extends the selection to the new content.
        if let Some(window) = weak.upgrade() {
            let document = window.global::<YamlDocument>();
            window
                .window()
                .dispatch_event(slint::platform::WindowEvent::PointerMoved {
                    position: slint::LogicalPosition::new(
                        document.get_pointer_x(),
                        document.get_pointer_y(),
                    ),
                });
        }
    });
    let weak = window.as_weak();
    document.on_locate(move |offset| {
        if let Some(window) = weak.upgrade() {
            yaml_document::locate(&window.global::<YamlDocument>(), offset);
        }
    });
    let weak = window.as_weak();
    document.on_edit_position(move |kind, argument, anchor, cursor| {
        if let Some(window) = weak.upgrade() {
            let document = window.global::<YamlDocument>();
            if let Err(error) =
                yaml_document::edit_position(&document, &kind, &argument, anchor, cursor)
            {
                yaml_document::show_error(&document, &error.to_string(), yaml_language(&window));
            }
        }
    });
    let weak = window.as_weak();
    document.on_indent(move || {
        if let Some(window) = weak.upgrade() {
            yaml_document::indent(window.window());
        }
    });
    let weak = window.as_weak();
    document.on_insert_template(move |kind| {
        if let Some(window) = weak.upgrade() {
            yaml_document::insert_template(&window.global::<YamlDocument>(), &kind);
        }
    });
}

fn metrics(window: &AppWindow) -> wire::Metrics {
    // Event filters run before Slint updates its cached geometry. Read the
    // native state to avoid echoing a stale size/DPI/minimized state to the host.
    let (maximized, fullscreen) = view_state::native_state(window);
    if let Some(metrics) = window.window().with_winit_window(|native| {
        let size = native.inner_size().to_logical::<f32>(native.scale_factor());
        wire::Metrics {
            size: wire::Size {
                width: size.width,
                height: size.height,
            },
            available: available(window),
            maximized: maximized || fullscreen,
            minimized: native.is_minimized().unwrap_or(false),
            system_dark: native
                .theme()
                .map_or(window.global::<UiData>().get_dark(), |theme| {
                    theme == winit::window::Theme::Dark
                }),
        }
    }) {
        return metrics;
    }
    let size = window
        .window()
        .size()
        .to_logical(window.window().scale_factor());
    let system_dark = window
        .window()
        .with_winit_window(|w| w.theme())
        .flatten()
        .map_or(window.global::<UiData>().get_dark(), |theme| {
            theme == winit::window::Theme::Dark
        });
    wire::Metrics {
        size: wire::Size {
            width: size.width,
            height: size.height,
        },
        available: available(window),
        maximized: window.window().is_maximized() || window.window().is_fullscreen(),
        minimized: window.window().is_minimized(),
        system_dark,
    }
}
#[cfg(not(target_os = "macos"))]
fn available(_: &AppWindow) -> Option<wire::Size> {
    None
}
#[cfg(target_os = "macos")]
fn available(window: &AppWindow) -> Option<wire::Size> {
    window
        .window()
        .with_winit_window(|native| {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = native.window_handle().ok()?;
            let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
                return None;
            };
            let view = unsafe { handle.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
            let window = view.window()?;
            let visible = window.screen()?.visibleFrame().size;
            let frame = window.frame();
            let content = window.contentRectForFrameRect(frame);
            Some(wire::Size {
                width: (visible.width - (frame.size.width - content.size.width)) as f32,
                height: (visible.height - (frame.size.height - content.size.height)) as f32,
            })
        })
        .flatten()
}
fn geometry(output: &mpsc::Sender<UiEvent>, window: &AppWindow) {
    send(
        output,
        UiEvent::Geometry {
            metrics: metrics(window),
            view: view_state::capture(window),
        },
    );
}
fn appearance(frame: &wire::Frame, window: &AppWindow, root: Option<&std::path::Path>) {
    let theme = window.global::<Theme>();
    theme.set_appearance(frame.appearance);
    theme.set_system_dark(frame.dark);
    theme.set_accent_index(frame.accent);
    theme.set_text_scale(frame.text_scale as f32 / 100.);
    theme_pack::apply(
        &theme,
        root,
        frame.theme_pack_revision,
        frame.theme_pack_enabled,
        frame.seasonal,
    );
    theme.set_seasonal_unlocked(frame.seasonal_unlocked);
    theme.set_seasonal_choice(frame.seasonal_choice);
}
fn sync_scale(window: &AppWindow, explicit: Option<f64>) {
    let scale = explicit
        .map(|value| value as f32)
        .or_else(|| {
            window
                .window()
                .with_winit_window(|native| native.scale_factor() as f32)
        })
        .unwrap_or_else(|| window.window().scale_factor());
    if scale.is_finite() && scale > 0.0 {
        let geometry = window.global::<UiGeometry>();
        if (geometry.get_device_scale_factor() - scale).abs() > f32::EPSILON {
            geometry.set_device_scale_factor(scale);
        }
    }
}
pub fn run() -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::args_os().any(|a| a == "--desktop-renderer"),
        "请通过 Clash of Rust 主程序启动界面"
    );
    #[cfg(target_os = "linux")]
    // SAFETY: no GUI library or thread has started.
    unsafe {
        clash_desktop_shell::platform::skip_unreachable_wayland();
    }
    let first = wire::read_frame(&mut io::stdin())?
        .ok_or_else(|| anyhow::anyhow!("桌面宿主未发送初始化数据"))?;
    let HostPacket::Open {
        protocol,
        version,
        language,
        id: _,
        size,
        visible,
        hardware_acceleration,
        view,
        frame,
        view_ready,
    } = wire::decode(&first)?
    else {
        anyhow::bail!("界面初始化消息无效")
    };
    anyhow::ensure!(
        protocol == wire::PROTOCOL && version == clash_client_core::VERSION,
        "界面与后台版本不一致"
    );
    #[cfg(windows)]
    clash_desktop_shell::platform::notification::prepare_process()?;
    let renderer_name = if hardware_acceleration {
        "femtovg"
    } else {
        "software"
    };
    let selector = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(renderer_name.into());
    #[cfg(target_os = "macos")]
    let selector = {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        let mut builder: slint::winit_030::EventLoopBuilder =
            winit::event_loop::EventLoop::with_user_event();
        builder
            .with_activation_policy(ActivationPolicy::Accessory)
            .with_default_menu(false);
        selector.with_winit_event_loop_builder(builder)
    };
    if let Err(error) = selector.select() {
        if hardware_acceleration {
            if let Ok(bytes) = wire::encode(&UiEvent::RendererUnavailable(error.to_string())) {
                let _ = wire::write_frame(&mut io::stdout(), &bytes);
            }
            return Ok(());
        }
        anyhow::bail!(
            "无法初始化桌面图形服务：{error}；纯命令行或 SSH 会话请使用 cor start，不要启动桌面主程序"
        );
    }
    clash_client_ui::fonts::register_emoji()?;
    #[cfg(target_os = "linux")]
    slint::set_xdg_app_id("clash-of-rust")?;
    let (output, events) = mpsc::channel::<UiEvent>();
    let writer = std::thread::spawn(move || {
        let mut stdout = io::stdout();
        while let Ok(event) = events.recv() {
            let bytes = match wire::encode(&event) {
                Ok(bytes) => bytes,
                Err(error) => {
                    wire::encode(&UiEvent::Error(format!("界面操作数据过大：{error}"))).unwrap()
                }
            };
            if wire::write_frame(&mut stdout, &bytes).is_err() {
                break;
            }
        }
    });
    let window = match AppWindow::new() {
        Ok(window) => window,
        Err(error) => {
            if hardware_acceleration {
                send(&output, UiEvent::RendererUnavailable(error.to_string()));
                drop(output);
                let _ = writer.join();
                return Ok(());
            }
            return Err(error.into());
        }
    };
    sync_scale(&window, None);
    bind_yaml(&window, &output);
    let language = Language::from_tag(&language).unwrap_or(Language::English);
    slint::select_bundled_translation(language.slint_tag())?;
    crate::install_localized_names(&window);
    let weak = window.as_weak();
    window.on_minimize_requested(move || {
        if let Some(window) = weak.upgrade() {
            window.window().set_minimized(true);
        }
    });
    crate::motion::refresh(&window);
    window.set_app_title(clash_client_core::WINDOW_TITLE.into());
    let mut models = ViewModels::default();
    models.attach(&window.global::<UiData>());
    apply(&frame, &window.global::<UiData>(), &mut models);
    let theme_root = clash_client_core::config::Store::default_root().ok();
    appearance(&frame, &window, theme_root.as_deref());
    window
        .window()
        .set_size(slint::LogicalSize::new(size.width, size.height));
    let preserve_native_state = view
        .as_ref()
        .is_some_and(|state| view_state::prepare(state, &window));
    let revision = Rc::new(Cell::new(0u64));
    let action_revision = revision.clone();
    let pending_copy = Rc::new(RefCell::new(None));
    let action_copy = pending_copy.clone();
    let weak = window.as_weak();
    let actions = output.clone();
    window
        .global::<UiActions>()
        .on_dispatch(move |action, a, b| {
            if let Some(window) = weak.upgrade() {
                let revision = action_revision.get().saturating_add(1);
                action_revision.set(revision);
                let intent = intent(action);
                if matches!(intent, wire::Intent::Copy | wire::Intent::ClaudeCopyScript) {
                    *action_copy.borrow_mut() = Some(PendingCopy {
                        host_revision: revision as i32,
                        request_revision: window.global::<UiActions>().get_copy_request_revision(),
                        value: a.as_str().into(),
                    });
                }
                send(
                    &actions,
                    UiEvent::Intent {
                        revision,
                        intent,
                        a: a.to_string(),
                        b: b.to_string(),
                        view: view_state::capture(&window),
                    },
                );
            }
        });
    let weak = window.as_weak();
    let close = output.clone();
    window.global::<UiActions>().on_close_window(move || {
        if let Some(window) = weak.upgrade() {
            send(&close, UiEvent::Close(view_state::capture(&window)));
        }
    });
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        if let Some(window) = weak.upgrade() {
            let document = window.global::<YamlDocument>();
            if document.get_mode() != 0 {
                document.invoke_request_destination(-2);
            } else {
                window.global::<UiActions>().invoke_close_window();
            }
        }
        slint::CloseRequestResponse::KeepWindowShown
    });
    let weak = window.as_weak();
    let native = output.clone();
    let native_revision = revision.clone();
    let mut modifiers = winit::keyboard::ModifiersState::empty();
    let mut first_draw = true;
    let geometry_timer = Timer::default();
    let mut repaint_state = repaint::RepaintState::default();
    window
        .window()
        .on_winit_window_event(move |native_window, event| {
            use winit::event::{ElementState, WindowEvent};
            let Some(window) = weak.upgrade() else {
                return EventResult::Propagate;
            };
            match event {
                WindowEvent::RedrawRequested => {
                    if first_draw {
                        first_draw = false;
                        sync_scale(&window, None);
                        if let Some(theme) =
                            native_window.with_winit_window(|w| w.theme()).flatten()
                        {
                            let dark = theme == winit::window::Theme::Dark;
                            let motion = window.global::<Motion>();
                            let enabled = motion.get_enabled();
                            motion.set_enabled(false);
                            if window.global::<UiData>().get_appearance() == 2 {
                                window.global::<UiData>().set_dark(dark);
                                window.global::<Theme>().set_system_dark(dark);
                            }
                            let weak = window.as_weak();
                            Timer::single_shot(Duration::from_millis(16), move || {
                                if let Some(window) = weak.upgrade() {
                                    window.global::<Motion>().set_enabled(enabled);
                                }
                            });
                        }
                        geometry(&native, &window);
                        // Initialization and the first paint allocate temporary
                        // font/layout buffers. Reclaim only freed heap pages,
                        // once; keep the live renderer and its caches intact.
                        Timer::single_shot(Duration::from_millis(200), || {
                            clash_desktop_shell::platform::memory::release_unused_heap();
                        });
                    }
                    repaint_state.before_draw(native_window);
                }
                WindowEvent::Resized(size) => {
                    sync_scale(&window, None);
                    let s = size.to_logical::<f32>(f64::from(native_window.scale_factor()));
                    repaint::resized(native_window, s.width, s.height);
                    let weak = window.as_weak();
                    let output = native.clone();
                    geometry_timer.start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(80),
                        move || {
                            if let Some(window) = weak.upgrade() {
                                geometry(&output, &window);
                            }
                        },
                    );
                }
                WindowEvent::Moved(_) | WindowEvent::ThemeChanged(_) => {
                    sync_scale(&window, None);
                    geometry(&native, &window);
                }
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    sync_scale(&window, Some(*scale_factor));
                    geometry(&native, &window);
                    send(&native, UiEvent::Rescaled);
                }
                WindowEvent::Focused(true) => {
                    sync_scale(&window, None);
                    crate::motion::refresh(&window);
                    repaint::invalidate(native_window);
                    send(&native, UiEvent::Focused);
                }
                WindowEvent::Occluded(false) => repaint::invalidate(native_window),
                WindowEvent::Focused(false) => {
                    let document = window.global::<YamlDocument>();
                    document.set_pointer_held(false);
                    document.set_selecting(false);
                }
                WindowEvent::MouseInput {
                    state,
                    button: winit::event::MouseButton::Left,
                    ..
                } => {
                    let document = window.global::<YamlDocument>();
                    let held = *state == ElementState::Pressed;
                    document.set_pointer_held(held);
                    if !held {
                        document.set_selecting(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. }
                    if window.global::<YamlDocument>().get_mode() != 0 =>
                {
                    let document = window.global::<YamlDocument>();
                    let position =
                        position.to_logical::<f32>(f64::from(native_window.scale_factor()));
                    document.set_pointer_x(position.x);
                    document.set_pointer_y(position.y);
                }
                // TextInput owns the mouse grab during drag selection and
                // drops wheel input, so the editor scrolls here instead.
                WindowEvent::MouseWheel { delta, .. }
                    if window.global::<YamlDocument>().get_selecting() =>
                {
                    let document = window.global::<YamlDocument>();
                    let (x, y) = match delta {
                        winit::event::MouseScrollDelta::LineDelta(x, y) => (x * 60.0, y * 60.0),
                        winit::event::MouseScrollDelta::PixelDelta(delta) => {
                            let delta =
                                delta.to_logical::<f32>(f64::from(native_window.scale_factor()));
                            (delta.x, delta.y)
                        }
                    };
                    document.set_wheel_x(x);
                    document.set_wheel_y(y);
                    document.set_wheel_serial(document.get_wheel_serial().wrapping_add(1));
                    return EventResult::PreventDefault;
                }
                WindowEvent::ModifiersChanged(value) => modifiers = value.state(),
                WindowEvent::DroppedFile(path) => {
                    for (intent, a) in [
                        (wire::Intent::AddProfile, String::new()),
                        (
                            wire::Intent::ProfileSource,
                            path.to_string_lossy().into_owned(),
                        ),
                    ] {
                        send(
                            &native,
                            UiEvent::Intent {
                                revision: {
                                    let n = native_revision.get().saturating_add(1);
                                    native_revision.set(n);
                                    n
                                },
                                intent,
                                a,
                                b: String::new(),
                                view: view_state::capture(&window),
                            },
                        );
                    }
                }
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed =>
                {
                    let command = if cfg!(target_os = "macos") {
                        modifiers.super_key()
                    } else {
                        modifiers.control_key()
                    };
                    if let winit::keyboard::Key::Character(text) = &event.logical_key
                        && command
                    {
                        let action = if text.eq_ignore_ascii_case("f")
                            && window.global::<YamlDocument>().get_mode() == 0
                        {
                            Some(wire::Intent::FocusSearch)
                        } else if cfg!(target_os = "macos") && text.eq_ignore_ascii_case("q") {
                            let document = window.global::<YamlDocument>();
                            if document.get_mode() != 0 {
                                document.invoke_request_destination(-3);
                                return EventResult::PreventDefault;
                            }
                            Some(wire::Intent::Quit)
                        } else {
                            None
                        };
                        if let Some(intent) = action {
                            send(
                                &native,
                                UiEvent::Intent {
                                    revision: {
                                        let n = native_revision.get().saturating_add(1);
                                        native_revision.set(n);
                                        n
                                    },
                                    intent,
                                    a: String::new(),
                                    b: String::new(),
                                    view: view_state::capture(&window),
                                },
                            );
                            return EventResult::PreventDefault;
                        }
                    }
                }
                _ => {}
            }
            EventResult::Propagate
        });
    let initial_view = if view_ready { view.clone() } else { None };
    let weak = window.as_weak();
    FRONTEND.with(|slot| {
        *slot.borrow_mut() = Some(Frontend {
            window,
            models,
            pending_view: if view_ready { None } else { view },
            output: output.clone(),
            revision,
            pending_copy,
            reclaim: Timer::default(),
            theme_root,
        })
    });
    let opened = output.clone();
    slint::spawn_local(async move {
        let Some(window) = weak.upgrade() else {
            return;
        };
        if visible && let Err(error) = activation::show(&window).await {
            if hardware_acceleration {
                send(&opened, UiEvent::RendererUnavailable(error.to_string()));
            } else {
                send(&opened, UiEvent::Error(format!("无法显示窗口：{error}")));
            }
            let _ = slint::quit_event_loop();
            return;
        }
        if let Some(state) = &initial_view {
            view_state::restore(state, &window);
        }
        sync_scale(&window, None);
        // The host must not resize/focus a window using provisional metrics
        // from before its native handle and DPI have been initialized.
        send(
            &opened,
            UiEvent::Opened {
                protocol: wire::PROTOCOL,
                version: clash_client_core::VERSION.into(),
                metrics: metrics(&window),
                preserve_native_state,
            },
        );
    })?;
    std::thread::spawn(move || {
        let mut stdin = io::stdin();
        loop {
            match wire::read_frame(&mut stdin) {
                Ok(Some(bytes)) => {
                    // Do not accumulate full frames while the GUI thread is
                    // busy. Backpressure reaches the host's latest-value slot.
                    let (done, applied) = mpsc::sync_channel(1);
                    if slint::invoke_from_event_loop(move || {
                        packet(&bytes);
                        let _ = done.send(());
                    })
                    .is_err()
                        || applied.recv().is_err()
                    {
                        break;
                    }
                }
                _ => {
                    let _ = slint::invoke_from_event_loop(|| {
                        let _ = slint::quit_event_loop();
                    });
                    break;
                }
            }
        }
    });
    let result = slint::run_event_loop_until_quit();
    if hardware_acceleration && let Err(error) = &result {
        send(&output, UiEvent::RendererUnavailable(error.to_string()));
    }
    FRONTEND.with(|slot| {
        slot.borrow_mut().take();
    });
    drop(output);
    let _ = writer.join();
    if hardware_acceleration && result.is_err() {
        return Ok(());
    }
    result?;
    Ok(())
}
fn packet(bytes: &[u8]) {
    FRONTEND.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(front) = slot.as_mut() else {
            return;
        };
        let packet = match wire::decode::<HostPacket>(bytes) {
            Ok(packet) => packet,
            Err(error) => {
                send(&front.output, UiEvent::Error(error.to_string()));
                return;
            }
        };
        match packet {
            HostPacket::Frame {
                mut data,
                view_ready,
                accepted,
            } => {
                let view = front.window.global::<UiData>();
                let current = front.revision.get();
                if accepted < current {
                    return;
                }
                project_copy(
                    &mut data,
                    front.pending_copy.borrow_mut().take(),
                    (view.get_copy_revision(), view.get_copy_failed()),
                );
                let old_page = view.get_page();
                let old_nodes: usize = front
                    .models
                    .groups
                    .iter()
                    .map(|group| group.nodes.row_count())
                    .sum();
                let applied = apply_if_current(&data, &view, &mut front.models, accepted, current);
                match applied {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(error) => {
                        send(&front.output, UiEvent::Error(error.to_string()));
                        return;
                    }
                }
                let nodes: usize = front
                    .models
                    .groups
                    .iter()
                    .map(|group| group.nodes.row_count())
                    .sum();
                if old_page != data.page || nodes < old_nodes {
                    front.reclaim.start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(350),
                        clash_desktop_shell::platform::memory::release_unused_heap,
                    );
                }
                appearance(&data, &front.window, front.theme_root.as_deref());
                repaint::invalidate(front.window.window());
                if view_ready && let Some(view) = front.pending_view.take() {
                    view_state::restore(&view, &front.window);
                }
            }
            HostPacket::Command(command) => match command {
                WindowCommand::Destroy => {
                    front.window.global::<YamlDocument>().invoke_close();
                    let _ = front.window.hide();
                    let _ = slint::quit_event_loop();
                }
                WindowCommand::Yaml { id, result } => {
                    let result = result.and_then(|data| {
                        serde_json::from_str(&data).map_err(|_| "YAML 响应无效".into())
                    });
                    yaml_document::respond(
                        &front.window.global::<YamlDocument>(),
                        id,
                        result,
                        yaml_language(&front.window),
                    );
                }
                WindowCommand::Show | WindowCommand::Focus => {
                    let weak = front.window.as_weak();
                    let output = front.output.clone();
                    if let Err(error) = slint::spawn_local(async move {
                        let Some(window) = weak.upgrade() else {
                            return;
                        };
                        if let Err(error) = activation::show(&window).await {
                            send(&output, UiEvent::Error(format!("无法显示窗口：{error}")));
                        }
                    }) {
                        send(
                            &front.output,
                            UiEvent::Error(format!("无法唤醒窗口：{error}")),
                        );
                    }
                }
                WindowCommand::Minimize(value) => front.window.window().set_minimized(value),
                WindowCommand::Maximize(value) => front.window.window().set_maximized(value),
                WindowCommand::Resize(size) => front
                    .window
                    .window()
                    .set_size(slint::LogicalSize::new(size.width, size.height)),
                WindowCommand::MinSize(size) => {
                    let size = size.unwrap_or(wire::Size {
                        width: 0.,
                        height: 0.,
                    });
                    front.window.set_window_min_width(size.width);
                    front.window.set_window_min_height(size.height);
                }
                WindowCommand::FocusInput(target) => {
                    let data = front.window.global::<UiData>();
                    data.set_focus_target(target.into());
                    data.set_focus_revision(data.get_focus_revision().wrapping_add(1));
                }
                WindowCommand::PickFile {
                    id,
                    theme,
                    save_name,
                } => pick_file(id, theme, save_name, &front.window, &front.output),
            },
            HostPacket::Open { .. } => {
                send(&front.output, UiEvent::Error("重复的界面初始化消息".into()))
            }
        }
    });
}
#[cfg(target_os = "macos")]
fn pick_file(
    id: u64,
    theme: bool,
    save_name: Option<String>,
    window: &AppWindow,
    output: &mpsc::Sender<UiEvent>,
) {
    use clash_client_core::config::LanguagePreference;
    use clash_desktop_shell::file_dialog;
    let language = LanguagePreference::from_tag(window.global::<UiData>().get_language().as_str())
        .unwrap_or_default()
        .resolve_desktop();
    match file_dialog::begin(language, theme, save_name) {
        Ok(receiver) => {
            let output = output.clone();
            std::thread::spawn(move || {
                let result = receiver
                    .blocking_recv()
                    .unwrap_or_else(|_| Err(file_dialog::closed_message(language).into()));
                send(&output, UiEvent::FilePicked { id, result });
            });
        }
        Err(error) => send(
            output,
            UiEvent::FilePicked {
                id,
                result: Err(error),
            },
        ),
    }
}
#[cfg(not(target_os = "macos"))]
fn pick_file(id: u64, _: bool, _: Option<String>, _: &AppWindow, output: &mpsc::Sender<UiEvent>) {
    send(
        output,
        UiEvent::FilePicked {
            id,
            result: Err("此平台由后台打开文件选择器".into()),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    slint::slint! {
        #[edition = "1.19"]
        import { CopyButton } from "../../../crates/client-ui/ui/components/desktop-copy.slint";
        import { Intent, UiActions, UiData } from "../../../crates/client-ui/ui/state.slint";

        export component DesktopCopyProbe inherits Window {
            in-out property <string> copy-value <=> UiData.copy-value;
            in-out property <bool> copy-failed <=> UiData.copy-failed;
            in-out property <int> copy-revision <=> UiData.copy-revision;
            out property <bool> script-copied: script.success;
            out property <bool> log-copied: log.success;
            out property <int> request-revision: UiActions.copy-request-revision;
            public function copy-script() { script.clicked(); }
            public function copy-log() { log.clicked(); }
            script := CopyButton { intent: Intent.claude-copy-script; }
            log := CopyButton { value: "fictional log"; }
        }
    }

    #[test]
    fn external_reopen_and_stop_have_new_requests_and_ignore_in_flight_polls() {
        use clash_client_core::config::documents::Reply;
        use slint::platform::{
            Platform, PlatformError, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        };

        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let window = AppWindow::new().unwrap();
        let (sender, events) = mpsc::channel();
        bind_yaml(&window, &sender);
        let document = window.global::<YamlDocument>();
        document.set_mode(1);
        document.set_loaded(true);
        document.set_external_open(true);
        document.set_external_polling(true);
        let poll = document.get_request_id();

        document.invoke_external();
        let UiEvent::Yaml { id, action } = events.try_recv().unwrap() else {
            panic!("expected a YAML request");
        };
        assert_ne!(poll, id);
        assert!(action.unwrap().contains("open-external"));
        assert!(!document.get_external_polling());
        assert!(document.get_writing());

        yaml_document::respond(
            &document,
            poll,
            Ok(Reply::ExternalUnchanged),
            yaml_language(&window),
        );
        assert!(document.get_writing());
        yaml_document::respond(
            &document,
            id,
            Ok(Reply::ExternalOpened),
            yaml_language(&window),
        );
        assert!(document.get_external_open());
        assert!(!document.get_writing());

        document.set_revision(clash_client_core::config::overrides::revision("").into());
        document.invoke_poll_external();
        let UiEvent::Yaml { id: poll, .. } = events.try_recv().unwrap() else {
            panic!("expected a YAML poll");
        };
        document.invoke_stop_external();
        let UiEvent::Yaml { id, action } = events.try_recv().unwrap() else {
            panic!("expected a YAML request");
        };
        assert!(action.unwrap().contains("stop-external"));
        yaml_document::respond(
            &document,
            poll,
            Ok(Reply::ExternalDraft("# stale".into())),
            yaml_language(&window),
        );
        assert!(document.get_writing());
        yaml_document::respond(
            &document,
            id,
            Ok(Reply::ExternalStopped("# 最新草稿".into())),
            yaml_language(&window),
        );
        assert!(!document.get_external_open());
        assert!(!document.get_writing());
        assert!(document.get_dirty());
        assert_eq!(document.get_text(), "# 最新草稿");
    }

    #[test]
    fn clipboard_failure_and_other_success_cannot_confirm_the_script_button() {
        use slint::platform::{
            Platform, PlatformError, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        };

        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let window = DesktopCopyProbe::new().unwrap();
        slint::platform::update_timers_and_animations();
        let reply = |revision, failed, value: &str| {
            window.set_copy_value(value.into());
            window.set_copy_failed(failed);
            window.set_copy_revision(revision);
            slint::platform::update_timers_and_animations();
        };

        window.invoke_copy_script();
        assert_eq!(window.get_request_revision(), 1);
        reply(1, true, "");
        assert!(!window.get_script_copied());

        window.invoke_copy_log();
        reply(2, false, "fictional log");
        assert!(window.get_log_copied());
        assert!(!window.get_script_copied());

        window.invoke_copy_script();
        window.invoke_copy_log();
        reply(4, false, "fictional log");
        assert!(window.get_log_copied());
        assert!(!window.get_script_copied());

        window.invoke_copy_script();
        reply(5, false, "");
        assert!(window.get_script_copied());
    }

    #[test]
    fn generated_bridge_sets_clipboard_value_and_outcome_before_revision() {
        let bridge = include_str!(concat!(env!("OUT_DIR"), "/bridge.rs"));
        let revision = bridge.find("data.set_copy_revision(").unwrap();
        assert!(bridge.find("data.set_copy_value(").unwrap() < revision);
        assert!(bridge.find("data.set_copy_failed(").unwrap() < revision);
    }

    #[test]
    fn clipboard_feedback_resolves_the_local_request_with_the_matching_native_result() {
        let mut frame = wire::Frame {
            copy_revision: 8,
            ..Default::default()
        };
        let latest = || PendingCopy {
            host_revision: 9,
            request_revision: 3,
            value: "fictional log".into(),
        };
        project_copy(&mut frame, Some(latest()), (2, false));
        assert_eq!(frame.copy_revision, 3);
        assert!(frame.copy_failed);
        assert!(frame.copy_value.as_str().is_empty());

        frame.copy_revision = 9;
        frame.copy_failed = true;
        project_copy(&mut frame, Some(latest()), (2, false));
        assert_eq!(frame.copy_revision, 3);
        assert!(frame.copy_failed);
        assert!(frame.copy_value.as_str().is_empty());

        frame.copy_revision = 9;
        frame.copy_failed = false;
        project_copy(&mut frame, Some(latest()), (2, false));
        assert_eq!(frame.copy_revision, 3);
        assert!(!frame.copy_failed);
        assert_eq!(frame.copy_value.as_str(), "fictional log");
    }

    #[test]
    fn clipboard_feedback_does_not_replay_without_a_pending_request() {
        let mut frame = wire::Frame {
            copy_revision: 9,
            copy_failed: true,
            copy_value: "old copy".into(),
            ..Default::default()
        };
        project_copy(&mut frame, None, (9, false));
        assert_eq!(frame.copy_revision, 9);
        assert!(!frame.copy_failed);
        assert!(frame.copy_value.as_str().is_empty());

        project_copy(&mut frame, None, (9, true));
        assert_eq!(frame.copy_revision, 9);
        assert!(frame.copy_failed);

        project_copy(&mut frame, None, (0, false));
        assert_eq!(frame.copy_revision, 0);
        assert!(!frame.copy_failed);
    }
}
