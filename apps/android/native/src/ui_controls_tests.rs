use crate::test_ui::{
    AndroidData, AndroidWindow, CoreReleaseItem, CoreVersionItem, MobileActions, MobileData,
    MobileIntent, MobileView, SelectOption, Theme, UiGeometry, YamlDocument,
};
use slint::{
    ComponentHandle, LogicalPosition, Model, PhysicalSize, Rgb8Pixel,
    platform::{
        Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::Duration,
};

const WIDTH: u32 = 393;
const HEIGHT: u32 = 852;

struct Headless {
    adapter: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.adapter.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }
}

type Requests = Vec<(MobileIntent, String, String)>;

struct AndroidControls {
    window: AndroidWindow,
    adapter: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
    targets: Rc<RefCell<BTreeMap<String, Vec<f32>>>>,
    requests: Rc<RefCell<Requests>>,
}

impl AndroidControls {
    fn new(page: i32) -> Self {
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        let clock = Rc::new(Cell::new(Duration::ZERO));
        slint::platform::set_platform(Box::new(Headless {
            adapter: adapter.clone(),
            clock: clock.clone(),
        }))
        .unwrap();
        adapter.set_size(PhysicalSize::new(WIDTH, HEIGHT));
        let window = AndroidWindow::new().unwrap();
        window.set_current_page(page);
        let targets = Rc::new(RefCell::new(BTreeMap::new()));
        let observed = targets.clone();
        let geometry = window.global::<UiGeometry>();
        geometry.on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
        geometry.set_enabled(true);
        let requests = Rc::new(RefCell::new(Vec::new()));
        let recorded = requests.clone();
        window
            .global::<MobileActions>()
            .on_request(move |intent, first, second| {
                recorded
                    .borrow_mut()
                    .push((intent, first.to_string(), second.to_string()));
            });
        window.show().unwrap();
        Self {
            window,
            adapter,
            clock,
            targets,
            requests,
        }
    }

    fn advance(&self, milliseconds: u64) {
        let deadline = self.clock.get() + Duration::from_millis(milliseconds);
        slint::platform::update_timers_and_animations();
        while self.clock.get() < deadline {
            self.clock
                .set((self.clock.get() + Duration::from_millis(10)).min(deadline));
            slint::platform::update_timers_and_animations();
        }
    }

    fn render(&self) {
        let size = self.adapter.size();
        self.advance(300);
        self.targets.borrow_mut().clear();
        let geometry = self.window.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        self.advance(0);
        self.window.window().request_redraw();
        let mut pixels = vec![Rgb8Pixel::default(); (size.width * size.height) as usize];
        assert!(self.adapter.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, size.width as usize);
        }));
    }

    fn click(&self, key: &str, popup: Option<&str>) {
        let size = self.adapter.size();
        let targets = self.targets.borrow();
        let bounds = &targets[key];
        let (offset_x, offset_y) = popup.map_or((0., 0.), |key| {
            let bounds = &targets[key];
            (
                bounds[0].clamp(0., (size.width as f32 - bounds[2]).max(0.)),
                bounds[1].clamp(0., (size.height as f32 - bounds[3]).max(0.)),
            )
        });
        let position = LogicalPosition::new(
            offset_x + bounds[0] + bounds[2] / 2.,
            offset_y + bounds[1] + bounds[3] / 2.,
        );
        assert!(
            (0. ..size.width as f32).contains(&position.x)
                && (0. ..size.height as f32).contains(&position.y),
            "{key} is outside the window: {position:?}"
        );
        drop(targets);
        self.window
            .window()
            .dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
        self.advance(50);
        self.window
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
        self.render();
    }
}

#[test]
fn seasonal_theme_does_not_open_a_greeting_or_block_android_back() {
    let controls = AndroidControls::new(1);
    controls.window.global::<Theme>().set_seasonal(true);
    controls.render();
    assert!(
        !controls
            .targets
            .borrow()
            .keys()
            .any(|key| key.starts_with("seasonal-greeting-"))
    );
    controls.window.invoke_native_back();
    assert_eq!(controls.window.get_current_page(), 0);
}

#[test]
fn android_themes_stay_selectable_while_an_update_check_runs() {
    let controls = AndroidControls::new(9);
    controls.window.global::<MobileView>().set_detail(20);
    controls
        .window
        .global::<AndroidData>()
        .set_update_busy(true);
    controls.render();
    controls.requests.borrow_mut().clear();
    controls.click("theme-choice:1", None);
    assert_eq!(
        controls.requests.borrow().as_slice(),
        &[(MobileIntent::ThemeChoice, "1".into(), "".into())]
    );

    controls.window.global::<MobileData>().set_working(true);
    controls.render();
    controls.click("theme-choice:2", None);
    assert_eq!(controls.requests.borrow().len(), 1);
}

#[test]
fn android_yaml_override_uses_a_compact_button_and_confirms_discard() {
    let controls = AndroidControls::new(2);
    let document = controls.window.global::<YamlDocument>();
    document.set_available(true);
    for width in [WIDTH, 1_024] {
        controls.adapter.set_size(PhysicalSize::new(width, HEIGHT));
        controls.render();
        {
            let targets = controls.targets.borrow();
            let search = &targets["profiles-search"];
            let button = &targets["global-override"];
            assert!(search[0] + search[2] <= button[0]);
            assert!(button[2] < search[2]);
            assert!(button[0] + button[2] <= width as f32);
        }
        controls.click("global-override", None);
        assert_eq!(document.get_mode(), 1);
        document.set_loaded(true);
        document.set_text("# 草稿 🐱".into());
        document.set_dirty(true);
        controls.window.invoke_native_back();
        controls.render();
        assert!(document.get_confirm_close());
        controls.click("mobile-modal-cancel", None);
        assert!(!document.get_confirm_close());
        assert_eq!(document.get_text(), "# 草稿 🐱");
        controls.window.invoke_native_back();
        controls.render();
        controls.click("yaml-discard-confirm", None);
        assert_eq!(document.get_mode(), 0);
        assert!(document.get_text().is_empty());
        assert_eq!(controls.window.get_current_page(), 2);
    }
}

#[test]
fn android_rules_header_groups_yaml_override_with_shortcuts() {
    let controls = AndroidControls::new(4);
    let document = controls.window.global::<YamlDocument>();
    document.set_available(true);
    let data = controls.window.global::<MobileData>();
    controls.render();
    assert!(
        !controls
            .targets
            .borrow()
            .contains_key("rules-global-override")
    );
    data.set_global_override_enabled(true);
    for width in [320, WIDTH, 1_024] {
        controls.adapter.set_size(PhysicalSize::new(width, HEIGHT));
        controls.render();
        {
            let targets = controls.targets.borrow();
            let override_button = &targets["rules-global-override"];
            let shortcuts = &targets["rule-shortcuts-open"];
            assert!(override_button[0] + override_button[2] <= shortcuts[0]);
            assert_eq!(override_button[1], shortcuts[1]);
            assert!(shortcuts[0] + shortcuts[2] <= width as f32);
        }
        controls.click("rules-global-override", None);
        assert_eq!(document.get_mode(), 1);
        document.invoke_close();
        assert_eq!(document.get_mode(), 0);
    }
}

#[test]
fn android_claude_browser_retry_dispatches_only_the_browser_intent() {
    let controls = AndroidControls::new(8);
    let data = controls.window.global::<MobileData>();
    data.set_claude_status("Network check complete".into());
    data.set_claude_browser_status("Waiting for browser sample…".into());
    data.set_claude_busy(true);
    controls.render();
    assert!(
        !controls
            .targets
            .borrow()
            .contains_key("claude-browser-retry")
    );

    data.set_claude_busy(false);
    data.set_claude_browser_status("Could not open the browser".into());
    data.set_claude_browser_retry(true);
    controls.render();
    controls.requests.borrow_mut().clear();
    controls.click("claude-browser-retry", None);
    assert_eq!(
        controls.requests.borrow().as_slice(),
        &[(MobileIntent::ClaudeBrowserRetry, "".into(), "".into())]
    );
}

#[test]
fn android_rules_select_subscription_id_when_display_names_match() {
    let controls = AndroidControls::new(4);
    let data = controls.window.global::<MobileData>();
    data.set_rule_profiles(
        Rc::new(slint::VecModel::from(vec![
            SelectOption {
                id: "first-profile".into(),
                label: "Shared name".into(),
            },
            SelectOption {
                id: "second-profile".into(),
                label: "Shared name".into(),
            },
        ]))
        .into(),
    );
    data.set_rule_profile("first-profile".into());
    data.set_rule_profile_label("Shared name".into());
    controls.render();
    controls.click("rule-profile", None);
    controls.requests.borrow_mut().clear();
    controls.click("option:rule-profile/1", Some("popup:rule-profile"));
    assert_eq!(
        controls.requests.borrow().as_slice(),
        &[(
            MobileIntent::RuleSelect,
            "second-profile".into(),
            "profile".into()
        )]
    );
}

#[test]
fn android_profile_editor_locks_url_and_save_during_file_selection() {
    let controls = AndroidControls::new(2);
    controls.window.set_current_detail(3);
    let data = controls.window.global::<MobileData>();
    let view = controls.window.global::<MobileView>();
    view.set_profile_name("Local test".into());
    controls.render();
    controls.requests.borrow_mut().clear();
    controls.click("profile-save", None);
    assert!(controls.requests.borrow().is_empty());
    controls.click("profile-pick-file", None);
    assert_eq!(
        controls.requests.borrow().as_slice(),
        &[(MobileIntent::PickFile, "".into(), "".into())]
    );

    data.set_profile_file_pending(true);
    controls.render();
    controls.requests.borrow_mut().clear();
    controls.click("profile-source", None);
    assert!(!view.get_profile_source_focused());
    controls.click("profile-save", None);
    controls.click("profile-pick-file", None);
    assert!(controls.requests.borrow().is_empty());

    data.set_profile_file_pending(false);
    data.set_profile_file_selected(true);
    controls.render();
    controls.click("profile-source", None);
    assert!(!view.get_profile_source_focused());
    controls.click("profile-save", None);
    controls.click("profile-clear-file", None);
    assert_eq!(
        controls.requests.borrow().as_slice(),
        &[
            (MobileIntent::SaveProfile, "Local test".into(), "".into()),
            (MobileIntent::ProfileClearFile, "".into(), "".into()),
        ]
    );

    data.set_profile_file_selected(false);
    controls.render();
    controls.click("profile-source", None);
    assert!(view.get_profile_source_focused());
}

#[test]
fn android_landscape_import_can_scroll_to_file_picker() {
    let controls = AndroidControls::new(2);
    controls.adapter.set_size(PhysicalSize::new(800, 360));
    let view = controls.window.global::<MobileView>();
    view.set_safe_left(24.);
    view.set_safe_top(24.);
    view.set_safe_bottom(20.);
    controls.window.set_current_detail(3);
    controls.render();
    let viewport: Vec<_> = view.get_profile_editor_viewport().iter().collect();
    let bottom = viewport[1] + viewport[3];
    assert!(controls.targets.borrow()["profile-pick-file"][1] >= bottom);

    controls
        .window
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(
                viewport[0] + viewport[2] / 2.,
                viewport[1] + viewport[3] / 2.,
            ),
            delta_x: 0.,
            delta_y: -1000.,
        });
    controls.render();
    {
        let targets = controls.targets.borrow();
        let picker = &targets["profile-pick-file"];
        assert!(picker[1] >= viewport[1] && picker[1] + picker[3] <= bottom + 1.);
    }
    controls.requests.borrow_mut().clear();
    controls.click("profile-pick-file", None);
    assert_eq!(
        controls.requests.borrow().as_slice(),
        &[(MobileIntent::PickFile, "".into(), "".into())]
    );
}

#[test]
fn android_ipv6_toggle_emits_no_request_while_platform_locks_it() {
    let controls = AndroidControls::new(9);
    let android = controls.window.global::<AndroidData>();
    controls.window.global::<MobileData>().set_ipv6(true);
    android.set_ipv6_locked(true);
    controls.render();
    let view = controls.window.global::<MobileView>();
    let bounds = controls.targets.borrow()["ipv6-toggle"].clone();
    let center = bounds[1] + bounds[3] / 2.;
    let min_scroll =
        (view.get_settings_viewport_height() - view.get_settings_content_height()).min(0.);
    view.set_settings_scroll_y(
        (view.get_settings_scroll_y() + HEIGHT as f32 / 2. - center).clamp(min_scroll, 0.),
    );
    controls.render();
    controls.requests.borrow_mut().clear();
    controls.click("ipv6-toggle", None);
    assert!(controls.requests.borrow().is_empty());

    android.set_ipv6_locked(false);
    controls.render();
    controls.click("ipv6-toggle", None);
    assert_eq!(
        controls.requests.borrow().as_slice(),
        &[(MobileIntent::Ipv6, "false".into(), "".into())]
    );
}

#[test]
fn android_core_page_belongs_to_the_preview_and_guards_its_actions() {
    let controls = AndroidControls::new(9);
    let android = controls.window.global::<AndroidData>();
    let view = controls.window.global::<MobileView>();
    controls.render();
    assert!(!controls.targets.borrow().contains_key("core-manage"));
    android.set_core_preview(true);
    controls.render();
    let bounds = controls.targets.borrow()["core-manage"].clone();
    view.set_settings_scroll_y(HEIGHT as f32 / 2. - bounds[1]);
    controls.render();
    controls.requests.borrow_mut().clear();
    controls.click("core-manage", None);
    assert_eq!(
        controls.requests.borrow_mut().drain(..).collect::<Vec<_>>(),
        [(MobileIntent::CoreRefresh, "".into(), "".into())]
    );

    // Nothing is downloaded yet, so the core cannot be chosen.
    android.set_core_releases(
        [CoreReleaseItem {
            id: "v2".into(),
            title: "v2".into(),
            ..Default::default()
        }]
        .into(),
    );
    controls.render();
    controls.click("core-engine:oxidepath", None);
    assert!(controls.requests.borrow().is_empty());
    assert!(!controls.targets.borrow().contains_key("core:auto"));
    controls.click("core-install:v2", None);

    let version = |id: &str, active| CoreVersionItem {
        id: id.into(),
        title: id.into(),
        active,
        usable: true,
        ..Default::default()
    };
    android.set_core_versions([version("v1", true), version("v0", false)].into());
    controls.render();
    for key in ["core-engine:oxidepath", "core:v0", "core-remove:v0"] {
        controls.click(key, None);
    }
    assert!(!controls.targets.borrow().contains_key("core-remove:v1"));
    assert_eq!(
        controls.requests.borrow_mut().drain(..).collect::<Vec<_>>(),
        [
            (MobileIntent::CoreInstall, "v2".into(), "".into()),
            (MobileIntent::CoreEngine, "oxidepath".into(), "".into()),
            (MobileIntent::CoreSelect, "v0".into(), "".into()),
            (MobileIntent::CoreRemove, "v0".into(), "".into()),
        ]
    );

    controls.window.global::<MobileData>().set_protected(true);
    controls.render();
    controls.click("core-engine:oxidepath", None);
    controls.click("core-remove:v0", None);
    assert!(controls.requests.borrow().is_empty());

    // The page closes together with the preview.
    android.set_core_preview(false);
    controls.render();
    assert_eq!(view.get_detail(), 0);
    controls.render();
    assert!(!controls.targets.borrow().contains_key("core:auto"));
}
