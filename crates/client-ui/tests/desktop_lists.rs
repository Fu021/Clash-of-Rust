use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{
        Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

slint::slint! {
    #[edition = "1.19"]
    import { ActionButton, Field, PageScroll, Panel } from "../ui/components/controls.slint";
    import { ListView } from "../ui/components/page-list.slint";
    import { RuleDragHandle } from "../ui/components/rule-drag.slint";
    import { ConnectionsPage } from "../ui/pages/connections.slint";
    import { LogsPage } from "../ui/pages/logs.slint";
    import { SettingsPage, SettingsNavigation } from "../ui/pages/settings.slint";
    import { NetworkPage } from "../ui/pages/network.slint";
    import { IpCheckPage } from "../ui/pages/ip-check.slint";
    import { PreviewReports } from "../ui/preview-reports.slint";
    import "../../../resources/fonts/SourceHanSansCN-Regular.otf";
    import { UiData } from "../ui/state.slint";
    import { ConnectionItem, LogItem, NetworkResultItem } from "../ui/models.slint";
    export { ConnectionItem, LogItem } from "../ui/models.slint";
    export { Intent, UiActions } from "../ui/state.slint";
    import { Theme } from "../ui/theme/palette.slint";
    export { UiGeometry } from "../ui/components/geometry.slint";
    export { Motion } from "../ui/components/motion.slint";
    import { YamlDocumentPanel } from "../ui/components/yaml-document.slint";
    export { YamlDocument } from "../ui/components/yaml-document.slint";

    export component DesktopYamlProbe inherits Window {
        YamlDocumentPanel { width: parent.width; height: parent.height; }
    }

    export component DesktopIpReportProbe inherits Window {
        default-font-family: "Source Han Sans CN";
        in-out property <float> text-scale <=> Theme.text-scale;
        init => { UiData.sites-report = true; UiData.categories = PreviewReports.ip-categories; }
        IpCheckPage { width: parent.width; height: parent.height; }
    }

    export component DesktopConnectionsProbe inherits Window {
        preferred-width: 1050px; preferred-height: 540px;
        in-out property <[ConnectionItem]> connections <=> UiData.connections;
        in-out property <int> page-offset <=> UiData.page-offset;
        in-out property <bool> protected <=> UiData.protected;
        ConnectionsPage { width: parent.width; height: parent.height; }
    }

    export component DesktopLogsProbe inherits Window {
        preferred-width: 950px; preferred-height: 540px;
        in-out property <[LogItem]> logs <=> UiData.logs;
        LogsPage { width: parent.width; height: parent.height; }
    }

    export component DesktopNetworkToolboxProbe inherits Window {
        preferred-width: 950px; preferred-height: 700px;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <int> tool <=> UiData.network-tool;
        in-out property <[NetworkResultItem]> results <=> UiData.network-results;
        NetworkPage { width: parent.width; height: parent.height; }
    }

    export component SettingsScrollProbe inherits Window {
        title: "SettingsScrollProbe";
        preferred-width: 740px; preferred-height: 360px;
        in-out property <length> offset <=> UiData.scroll-settings;
        in-out property <string> draft <=> UiData.mixed-port;
        out property <color> selected-color: Theme.accent-wash;
        property <int> navigation-request: -1;
        VerticalLayout {
            SettingsNavigation {
                active-section: settings.active-section;
                chosen(index) => { root.navigation-request = index; }
            }
            settings := SettingsPage {
                navigation-request <=> root.navigation-request;
            }
        }
    }

    // The production panel next to the built-in shadow it replaces.
    export component PanelShadowProbe inherits Window {
        in property <bool> reference;
        in property <int> palette;
        in property <length> blur;
        in property <length> offset;
        in property <length> radius;
        property <color> shadow: [#00000008, #00000018, #0219214d, #0219214d][root.palette];
        property <brush> fill: root.palette == 0 ? #fffdf8 : root.palette == 1 ? #2b2a27
            : @linear-gradient(180deg, #1c3d49 0%, #132f3b 100%);
        property <color> edge: [#1a1a1814, #f0efec24, #d6ad7270, #c79b5c][root.palette];
        background: [#f4f1ea, #1f1e1c, rgb(11, 37, 50), rgb(11, 37, 50)][root.palette];
        if !root.reference: Panel {
            x: 48px; y: 40px; width: 220px; height: 120px;
            background: root.fill; border-color: root.edge; border-radius: root.radius;
            shadow-blur: root.blur; shadow-offset-y: root.offset; shadow-color: root.shadow;
            clip-content: true;
            Rectangle { x: -30px; y: 70px; width: 300px; height: 100px; background: #3b82f6; }
        }
        if root.reference: Rectangle {
            x: 48px; y: 40px; width: 220px; height: 120px;
            background: root.fill; border-color: root.edge; border-width: 1px; border-radius: root.radius;
            drop-shadow-blur: root.blur; drop-shadow-offset-y: root.offset; drop-shadow-color: root.shadow;
            clip: true;
            Rectangle { x: -30px; y: 70px; width: 300px; height: 100px; background: #3b82f6; }
        }
    }

    export component DesktopScrollProbe inherits Window {
        preferred-width: 500px; preferred-height: 240px;
        in property <int> rows: 20;
        in-out property <length> offset <=> list.content-y;
        out property <length> rendered-offset: list.rendered-y;
        out property <length> first-row-y: body.absolute-position.y;
        out property <length> extent: list.content-height;
        list := PageScroll {
            width: parent.width; height: parent.height;
            body := VerticalLayout {
                alignment: start; spacing: 0px;
                if root.rows > 0: VerticalLayout {
                    spacing: 0px;
                    for index in root.rows: Rectangle { height: 48px; }
                }
                Rectangle { height: 40px; }
            }
        }
    }

    export component DesktopListScrollProbe inherits Window {
        preferred-width: 500px; preferred-height: 240px;
        in property <int> rows: 20;
        in-out property <length> offset <=> list.content-y;
        out property <length> rendered-offset: list.rendered-y;
        out property <length> snap-offset: list.snap-offset;
        list := ListView {
            width: parent.width; height: parent.height;
            for index in root.rows: Rectangle {
                height: 48px;
                preferred-height: 48px;
                Rectangle { x: 0px; y: list.snap-offset; width: parent.width; height: 48px; }
            }
        }
    }

    export component DesktopInputProbe inherits Window {
        preferred-width: 320px; preferred-height: 160px;
        in-out property <string> text <=> field.text;
        out property <bool> placeholder: field.placeholder-visible;
        public function focus-field() { field.focus(); }
        field := Field {
            x: 0px; y: 80px; width: parent.width;
            placeholder: "Desktop placeholder";
        }
    }

    export component DesktopControlAccessProbe inherits Window {
        preferred-width: 320px; preferred-height: 160px;
        in-out property <int> modal <=> UiData.modal;
        in-out property <string> notice <=> UiData.notice;
        in-out property <bool> notice-critical <=> UiData.notice-critical;
        in-out property <string> focus-target <=> UiData.focus-target;
        in-out property <int> focus-revision <=> UiData.focus-revision;
        in-out property <string> text <=> field.text;
        out property <int> clicks;
        ActionButton {
            x: 10px; y: 10px; width: 100px; text: "Test";
            clicked => { root.clicks += 1; }
        }
        field := Field {
            x: 10px; y: 80px; width: 200px; focus-id: "test-field";
        }
    }

    export component DesktopDragProbe inherits Window {
        preferred-width: 300px; preferred-height: 240px;
        in property <bool> handle-enabled: true;
        in property <string> context;
        out property <bool> started;
        out property <bool> cancelled;
        in-out property <int> delta: 99;
        RuleDragHandle {
            x: 0px; y: 0px; row-height: 80px; enabled: root.handle-enabled;
            context: root.context;
            started => { root.started = true; }
            dropped(delta) => { root.delta = delta; }
            cancelled => { root.cancelled = true; }
        }
    }
}

struct Headless(Rc<MinimalSoftwareWindow>, Rc<Cell<Duration>>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.1.get()
    }
}

fn frame(adapter: &MinimalSoftwareWindow, width: usize, height: usize) -> Vec<slint::Rgb8Pixel> {
    let mut pixels = vec![slint::Rgb8Pixel::default(); width * height];
    adapter.window().request_redraw();
    assert!(adapter.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width);
    }));
    pixels
}

fn advance(clock: &Cell<Duration>, duration: Duration) {
    let deadline = clock.get() + duration;
    slint::platform::update_timers_and_animations();
    while clock.get() < deadline {
        clock.set((clock.get() + Duration::from_millis(10)).min(deadline));
        slint::platform::update_timers_and_animations();
    }
}

fn headless(width: u32, height: u32) -> (Rc<MinimalSoftwareWindow>, Rc<Cell<Duration>>) {
    let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Headless(adapter.clone(), clock.clone()))).unwrap();
    adapter.set_size(slint::PhysicalSize::new(width, height));
    (adapter, clock)
}

#[test]
fn theme_cards_keep_equal_width_and_select_their_own_theme_after_reflow() {
    use clash_client_ui as desktop;

    let (adapter, clock) = headless(1440, 800);
    let window = desktop::AppWindow::new().unwrap();
    let data = window.global::<desktop::UiData>();
    data.set_page(9);
    data.set_ready(true);
    window.set_theme_manager_open(true);
    let theme = window.global::<desktop::Theme>();
    theme.set_seasonal_unlocked(true);
    theme.set_pack_revision(1);
    theme.set_pack_name("A long name that belongs to the imported theme".into());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured = targets.clone();
    let geometry = window.global::<desktop::UiGeometry>();
    geometry.set_enabled(true);
    geometry.on_measured(move |key, bounds| {
        measured
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    let choice = Rc::new(RefCell::new(None));
    let dispatched = choice.clone();
    window
        .global::<desktop::UiActions>()
        .on_dispatch(move |intent, value, _| {
            if intent == desktop::Intent::ThemeChoice {
                *dispatched.borrow_mut() = Some(value);
            }
        });
    window.show().unwrap();

    let measure = |width, scale| {
        adapter.set_size(slint::PhysicalSize::new(width, 800));
        theme.set_text_scale(scale);
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, width as usize, 800);
        advance(&clock, Duration::from_millis(300));
        frame(&adapter, width as usize, 800);
        let targets = targets.borrow();
        let cards: Vec<_> = (0..5)
            .map(|index| targets[&format!("theme-choice:{index}")].clone())
            .collect();
        for bounds in &cards {
            assert!((bounds[2] - cards[0][2]).abs() <= 1.0, "{cards:?}");
            assert!(bounds[0] + bounds[2] <= width as f32, "{cards:?}");
        }
        cards
    };
    let wide = measure(1440, 1.0);
    assert!((wide[0][1] - wide[4][1]).abs() <= 1.0, "{wide:?}");
    assert!(wide[0][2] <= 209.0, "{wide:?}");
    let narrow = measure(800, 1.5);
    assert!(narrow[4][1] > narrow[0][1], "{narrow:?}");
    assert!((narrow[3][0] - narrow[0][0]).abs() <= 1.0, "{narrow:?}");

    let bounds = &narrow[4];
    let position = LogicalPosition::new(bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0);
    window.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    window
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    assert_eq!(choice.borrow().as_deref(), Some("4"));
    window.hide().unwrap();
}

#[test]
fn proxy_node_columns_keep_the_same_width_across_themes_and_rows() {
    use clash_client_ui as desktop;

    let (adapter, clock) = headless(950, 700);
    let window = desktop::AppWindow::new().unwrap();
    let data = window.global::<desktop::UiData>();
    data.set_page(1);
    data.set_ready(true);
    let node = |index, kind: &str| desktop::NodeItem {
        group: "Proxy".into(),
        name: format!("node-{index}").into(),
        kind: kind.into(),
        delay: "888 ms".into(),
        valid: true,
        ..Default::default()
    };
    let nodes = slint::VecModel::from(vec![
        desktop::NodePair {
            left: node(1, "AnyTLS"),
            right: node(2, "Shadowsocks"),
        },
        desktop::NodePair {
            left: node(3, "VLESS"),
            right: node(4, "Trojan"),
        },
        desktop::NodePair {
            left: node(5, "Direct"),
            ..Default::default()
        },
    ]);
    data.set_groups(
        Rc::new(slint::VecModel::from(vec![desktop::GroupItem {
            id: "Proxy".into(),
            title: "Proxy".into(),
            expanded: true,
            nodes: Rc::new(nodes).into(),
            ..Default::default()
        }]))
        .into(),
    );
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured = targets.clone();
    let geometry = window.global::<desktop::UiGeometry>();
    geometry.set_enabled(true);
    geometry.on_measured(move |key, bounds| {
        measured
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    window.show().unwrap();
    for (width, columns) in [(900, 2), (950, 3)] {
        adapter.set_size(slint::PhysicalSize::new(width, 700));
        let mut baseline = None;
        for seasonal in [false, true] {
            window.global::<desktop::Theme>().set_seasonal(seasonal);
            advance(&clock, Duration::from_millis(300));
            targets.borrow_mut().clear();
            geometry.set_revision(geometry.get_revision().wrapping_add(1));
            frame(&adapter, width as usize, 700);
            let bounds = targets.borrow();
            let cards = (1..=5)
                .map(|index| &bounds[&format!("node:node-{index}")])
                .collect::<Vec<_>>();
            let positions = cards
                .iter()
                .map(|card| (card[0], card[2]))
                .collect::<Vec<_>>();
            if let Some(ordinary) = &baseline {
                assert_eq!(&positions, ordinary);
            } else {
                baseline = Some(positions);
            }
            for (index, card) in cards.iter().enumerate() {
                assert!((card[2] - cards[0][2]).abs() < 1.);
                assert!((card[0] - cards[index % columns][0]).abs() < 1.);
            }
            let last_column = cards[columns - 1];
            assert!((last_column[0] + last_column[2] - (width as f32 - 40.)).abs() < 2.);
        }
    }
    window.hide().unwrap();
}

#[test]
fn yaml_editor_status_does_not_move_the_viewport_or_actions() {
    let (adapter, clock) = headless(800, 450);
    let window = DesktopYamlProbe::new().unwrap();
    let document = window.global::<YamlDocument>();
    document.set_mode(1);
    document.set_loaded(true);
    document.set_text("dns:\n    enable: true".into());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured = targets.clone();
    let geometry = window.global::<UiGeometry>();
    geometry.set_enabled(true);
    geometry.on_measured(move |key, bounds| {
        measured
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    window.show().unwrap();
    let mut baseline = None;
    for (busy, writing, error, protected) in [
        (false, false, "", false),
        (true, false, "", false),
        (false, true, "", false),
        (
            false,
            false,
            "A long validation error with more detail than the footer can fit.\nAnother line.\nA third line.",
            false,
        ),
        (false, false, "", true),
        (false, false, "", false),
    ] {
        document.set_busy(busy);
        document.set_writing(writing);
        document.set_error(error.into());
        document.set_protected(protected);
        advance(&clock, Duration::from_millis(300));
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, 800, 450);
        let bounds = targets.borrow();
        let current = [
            "yaml-editor-viewport",
            "yaml-editor-footer",
            "yaml-find",
            "yaml-apply",
        ]
        .map(|key| bounds[key].clone());
        assert_eq!(&current, baseline.get_or_insert_with(|| current.clone()));
    }
    window.hide().unwrap();
}

#[test]
fn yaml_drag_selection_scrolls_at_a_capped_speed_and_accepts_the_wheel() {
    const LINE: usize = "k000: value\n".len();
    let (adapter, clock) = headless(800, 450);
    let window = DesktopYamlProbe::new().unwrap();
    let document = window.global::<YamlDocument>();
    document.set_mode(1);
    document.set_loaded(true);
    document.set_text(
        (0..400)
            .map(|i| format!("k{i:03}: value\n"))
            .collect::<String>()
            .into(),
    );
    let cursor = Rc::new(Cell::new(0usize));
    let located = cursor.clone();
    document.on_locate(move |offset| located.set(offset as usize));
    // Mirrors the desktop host: replay the last pointer after a scroll.
    let weak = window.as_weak();
    document.on_pointer_nudge(move || {
        let window = weak.upgrade().unwrap();
        let document = window.global::<YamlDocument>();
        window.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(document.get_pointer_x(), document.get_pointer_y()),
        });
    });
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured = targets.clone();
    let geometry = window.global::<UiGeometry>();
    geometry.set_enabled(true);
    geometry.on_measured(move |key, bounds| {
        measured
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    window.show().unwrap();
    frame(&adapter, 800, 450);
    advance(&clock, Duration::from_millis(300));
    let viewport = targets.borrow()["yaml-editor-viewport"].clone();
    let line = || cursor.get() / LINE;
    let pointer = |x: f32, y: f32| {
        document.set_pointer_x(x);
        document.set_pointer_y(y);
        window.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
    };
    let x = viewport[0] + 120.0;
    let start = LogicalPosition::new(x, viewport[1] + 30.0);
    document.set_pointer_held(true);
    document.set_pointer_x(start.x);
    document.set_pointer_y(start.y);
    window.window().dispatch_event(WindowEvent::PointerPressed {
        position: start,
        button: PointerEventButton::Left,
    });
    // Hold past the flick gesture window so the move is a text selection.
    advance(&clock, Duration::from_millis(600));
    pointer(x, viewport[1] + 60.0);
    assert!(document.get_selecting());

    // A held pointer past the edge must not feed back into instant jumps.
    let below = viewport[1] + viewport[3] + 30.0;
    pointer(x, below);
    let edge = line();
    pointer(x, below);
    pointer(x, below);
    assert_eq!(line(), edge);

    advance(&clock, Duration::from_millis(160));
    let timed = line();
    assert!(timed > edge && timed - edge <= 10, "{edge} -> {timed}");

    document.set_wheel_x(0.0);
    document.set_wheel_y(-600.0);
    document.set_wheel_serial(document.get_wheel_serial() + 1);
    advance(&clock, Duration::from_millis(20));
    let wheeled = line();
    assert!(wheeled >= timed + 20, "{timed} -> {wheeled}");

    document.set_pointer_held(false);
    document.set_selecting(false);
    window
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(x, below),
            button: PointerEventButton::Left,
        });
    advance(&clock, Duration::from_millis(200));
    assert_eq!(line(), wheeled);
    window.hide().unwrap();
}

#[test]
fn node_pagination_returns_to_the_first_row_before_showing_a_one_node_page() {
    use clash_client_ui as desktop;

    let (adapter, clock) = headless(950, 700);
    let window = desktop::AppWindow::new().unwrap();
    let data = window.global::<desktop::UiData>();
    data.set_page(1);
    data.set_ready(true);
    data.set_running(true);
    window.global::<desktop::PageViews>().set_nodes_list(true);
    let nodes = Rc::new(slint::VecModel::default());
    let group = desktop::GroupItem {
        id: "Proxy".into(),
        title: "Proxy".into(),
        expanded: true,
        next: true,
        nodes: nodes.clone().into(),
        ..Default::default()
    };
    let groups = Rc::new(slint::VecModel::from(vec![group.clone()]));
    data.set_groups(groups.clone().into());
    let node = |index| desktop::NodeItem {
        group: "Proxy".into(),
        name: format!("node-{index}").into(),
        kind: "Direct".into(),
        valid: true,
        ..Default::default()
    };
    let first_page = move || {
        (1..=60)
            .step_by(2)
            .map(|index| desktop::NodePair {
                left: node(index),
                right: node(index + 1),
            })
            .collect::<Vec<_>>()
    };
    nodes.set_vec(first_page());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured = targets.clone();
    let geometry = window.global::<desktop::UiGeometry>();
    geometry.set_enabled(true);
    geometry.on_measured(move |key, bounds| {
        measured
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    let turns = Rc::new(Cell::new(0));
    let dispatched = turns.clone();
    let weak = window.as_weak();
    window
        .global::<desktop::UiActions>()
        .on_dispatch(move |intent, id, next| {
            if intent == desktop::Intent::GroupPage {
                assert_eq!(id, "Proxy");
                dispatched.set(dispatched.get() + 1);
                let mut group = group.clone();
                group.next = next != "true";
                group.previous = !group.next;
                nodes.set_vec(if group.next {
                    first_page()
                } else {
                    vec![desktop::NodePair {
                        left: node(61),
                        ..Default::default()
                    }]
                });
                groups.set_row_data(0, group);
                assert!(
                    weak.upgrade()
                        .unwrap()
                        .global::<desktop::UiData>()
                        .get_scroll_proxies()
                        > -100.
                );
            }
        });
    window.show().unwrap();
    let render = || {
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision() + 1);
        frame(&adapter, 950, 700);
        advance(&clock, Duration::ZERO);
    };
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
        assert!(
            bounds[1] > 0. && bounds[1] + bounds[3] <= 700.,
            "{bounds:?}"
        );
        let position = LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
        for event in [
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            window.window().dispatch_event(event);
        }
    };
    advance(&clock, Duration::from_millis(300));
    render();
    data.set_scroll_proxies(-100_000.);
    render();
    let start = data.get_scroll_proxies();
    assert!(start < -400.);
    click("group-node-next:Proxy");
    advance(&clock, Duration::from_millis(80));
    render();
    assert_eq!(turns.get(), 0);
    assert!((start..-100.).contains(&data.get_scroll_proxies()));
    advance(&clock, Duration::from_millis(240));
    render();
    assert_eq!(turns.get(), 1);
    let bounds = targets.borrow()["node:node-61"].clone();
    assert!(
        bounds[1] >= 0. && bounds[1] + bounds[3] < 700.,
        "{bounds:?}"
    );
    window.global::<desktop::Motion>().set_reduced_motion(true);
    click("group-node-previous:Proxy");
    advance(&clock, Duration::ZERO);
    assert_eq!(turns.get(), 2);
    window.hide().unwrap();
}

#[test]
fn desktop_connections_cancel_close_when_a_refresh_replaces_the_pressed_row() {
    use clash_client_ui::models::reconcile;
    use i_slint_core::{input::TouchPhase, lengths::LogicalPoint, platform::InternalEvent};

    let (adapter, clock) = headless(1050, 540);
    let desktop = DesktopConnectionsProbe::new().unwrap();
    let original: Vec<_> = (0..12)
        .map(|index| ConnectionItem {
            id: index.to_string().into(),
            host: format!("host-{index}.example:443").into(),
            ..Default::default()
        })
        .collect();
    let connections = Rc::new(slint::VecModel::from(original.clone()));
    desktop.set_connections(connections.clone().into());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let observed = targets.clone();
    let geometry = desktop.global::<UiGeometry>();
    geometry.on_measured(move |key, bounds| {
        observed
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    geometry.set_enabled(true);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let observed = requests.clone();
    desktop
        .global::<UiActions>()
        .on_dispatch(move |intent, id, _| observed.borrow_mut().push((intent, id.to_string())));
    desktop.show().unwrap();
    let render = || {
        advance(&clock, Duration::ZERO);
        frame(&adapter, 1050, 540);
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision() + 1);
        frame(&adapter, 1050, 540);
        advance(&clock, Duration::ZERO);
    };
    let close_position = |id: &str| {
        let measured = targets.borrow();
        let bounds = &measured[&format!("connection-close:{id}")];
        LogicalPoint::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.)
    };
    let pointer = |position: LogicalPoint, down, touch| {
        let mouse = LogicalPosition::new(position.x, position.y);
        let event = match (down, touch) {
            (_, true) => WindowEvent::internal(InternalEvent::Touch {
                id: 1,
                position,
                phase: if down {
                    TouchPhase::Started
                } else {
                    TouchPhase::Ended
                },
                event_time: None,
                history: Default::default(),
            }),
            (true, false) => WindowEvent::PointerPressed {
                position: mouse,
                button: PointerEventButton::Left,
            },
            (false, false) => WindowEvent::PointerReleased {
                position: mouse,
                button: PointerEventButton::Left,
            },
        };
        desktop.window().dispatch_event(event);
    };
    for (change_after_ms, release_after_ms, shrink, touch) in [
        (30, 0, false, false),
        (30, 250, false, true),
        (150, 250, false, false),
        (30, 0, true, true),
        (150, 250, true, false),
    ] {
        reconcile(&connections, original.clone());
        desktop.set_page_offset(60);
        render();
        advance(&clock, Duration::from_millis(300));
        let position = close_position("0");
        pointer(position, true, touch);
        advance(&clock, Duration::from_millis(change_after_ms));
        let mut replacement = original.clone();
        replacement.swap(0, 1);
        if shrink {
            replacement.truncate(1);
            desktop.set_page_offset(0);
        }
        reconcile(&connections, replacement);
        render();
        assert_eq!(close_position("1"), position);
        advance(&clock, Duration::from_millis(release_after_ms));
        pointer(position, false, touch);
        assert!(
            requests.borrow().is_empty(),
            "refresh after {change_after_ms} ms, release {release_after_ms} ms later (shrink={shrink}, touch={touch}): {:?}",
            requests.borrow()
        );

        advance(&clock, Duration::from_millis(300));
        pointer(position, true, touch);
        pointer(position, false, touch);
        assert_eq!(
            requests.borrow_mut().drain(..).collect::<Vec<_>>(),
            [(Intent::CloseConnection, "1".to_owned())],
            "fresh click after refresh at {change_after_ms} ms (shrink={shrink}, touch={touch})"
        );
    }

    let position = close_position("1");
    for click in 0..3 {
        pointer(position, true, true);
        for sample in 0..5 {
            advance(&clock, Duration::from_millis(30));
            let mut same_connection = connections.row_data(0).unwrap();
            same_connection.down = format!("{} B/s", click * 5 + sample).into();
            connections.set_row_data(0, same_connection);
            render();
        }
        pointer(position, false, true);
        assert_eq!(
            requests.borrow_mut().drain(..).collect::<Vec<_>>(),
            [(Intent::CloseConnection, "1".to_owned())],
            "rate refresh must not interrupt the current connection's close action"
        );
    }

    reconcile(&connections, original.clone());
    render();
    advance(&clock, Duration::from_millis(300));
    let position = close_position("2");
    pointer(position, true, true);
    advance(&clock, Duration::from_millis(30));
    reconcile(&connections, Vec::new());
    render();
    advance(&clock, Duration::from_millis(150));
    let mut replacement = original[..4].to_vec();
    replacement.swap(2, 3);
    reconcile(&connections, replacement);
    render();
    advance(&clock, Duration::from_millis(300));
    assert_eq!(close_position("3"), position);
    pointer(position, false, true);
    assert!(requests.borrow().is_empty());
    desktop.hide().unwrap();
}

#[test]
fn desktop_connections_keyboard_and_accessibility_close_the_intended_row() {
    use clash_client_ui::models::reconcile;
    use i_slint_core::{
        accessibility::{
            AccessibilityAction, AccessibleStringProperty, SupportedAccessibilityAction,
            accessible_descendents, nearest_accessible_item,
        },
        items::ItemRc,
        window::WindowInner,
    };

    let (adapter, clock) = headless(1050, 540);
    let desktop = DesktopConnectionsProbe::new().unwrap();
    let mut rows: Vec<_> = ["first", "second"]
        .into_iter()
        .map(|id| ConnectionItem {
            id: id.into(),
            host: format!("{id}.example:443").into(),
            ..Default::default()
        })
        .collect();
    let connections = Rc::new(slint::VecModel::from(rows.clone()));
    desktop.set_connections(connections.clone().into());
    let requests = Rc::new(RefCell::new(Vec::new()));
    let observed = requests.clone();
    desktop
        .global::<UiActions>()
        .on_dispatch(move |intent, id, _| observed.borrow_mut().push((intent, id.to_string())));
    desktop.show().unwrap();
    frame(&adapter, 1050, 540);
    advance(&clock, Duration::from_millis(300));

    fn find_close(item: &ItemRc) -> Option<ItemRc> {
        accessible_descendents(item).find_map(|child| {
            if child
                .accessible_string_property(AccessibleStringProperty::Label)
                .is_some_and(|label| label == "关闭")
            {
                Some(child)
            } else {
                find_close(&child)
            }
        })
    }

    let window = WindowInner::from_pub(desktop.window());
    let tree = ItemRc::new_root(window.component());
    let press = |key: slint::platform::Key| {
        desktop
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        desktop
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    };
    let tab_to = |button: &ItemRc| {
        for _ in 0..6 {
            press(slint::platform::Key::Tab);
            if window
                .focus_item
                .borrow()
                .upgrade()
                .is_some_and(|item| &nearest_accessible_item(item) == button)
            {
                return;
            }
        }
        panic!("Tab did not reach the connection close button");
    };
    let expect_close = |id: &str| {
        assert_eq!(
            requests.borrow_mut().drain(..).collect::<Vec<_>>(),
            [(Intent::CloseConnection, id.to_owned())]
        );
    };

    let original = find_close(&tree).expect("first close button");
    tab_to(&original);
    press(slint::platform::Key::Return);
    expect_close("first");
    assert!(
        original
            .supported_accessibility_actions()
            .contains(SupportedAccessibilityAction::Default)
    );
    original.accessible_action(&AccessibilityAction::Default);
    expect_close("first");

    rows.swap(0, 1);
    reconcile(&connections, rows);
    frame(&adapter, 1050, 540);
    advance(&clock, Duration::from_millis(300));
    press(slint::platform::Key::Return);
    assert!(
        requests.borrow().is_empty(),
        "focus from before the reorder"
    );
    original.accessible_action(&AccessibilityAction::Default);
    assert!(requests.borrow().is_empty(), "item from before the reorder");

    let current = find_close(&tree).expect("reordered first close button");
    tab_to(&current);
    press(slint::platform::Key::Return);
    expect_close("second");
    current.accessible_action(&AccessibilityAction::Default);
    expect_close("second");

    desktop.set_protected(true);
    frame(&adapter, 1050, 540);
    press(slint::platform::Key::Return);
    current.accessible_action(&AccessibilityAction::Default);
    assert!(requests.borrow().is_empty(), "protection is active");
    desktop.hide().unwrap();
}

#[test]
fn desktop_logs_keep_focus_for_the_same_record_and_reject_a_replaced_row() {
    use clash_client_ui::models::reconcile;
    use i_slint_core::{
        accessibility::{
            AccessibilityAction, AccessibleStringProperty, accessible_descendents,
            nearest_accessible_item,
        },
        items::ItemRc,
        window::WindowInner,
    };

    let (adapter, clock) = headless(950, 540);
    let desktop = DesktopLogsProbe::new().unwrap();
    let mut rows: Vec<_> = ["first", "second"]
        .into_iter()
        .map(|name| LogItem {
            message: format!("display {name}").into(),
            original: format!("raw {name}").into(),
            ..Default::default()
        })
        .collect();
    let logs = Rc::new(slint::VecModel::from(rows.clone()));
    desktop.set_logs(logs.clone().into());
    let requests = Rc::new(RefCell::new(Vec::new()));
    let observed = requests.clone();
    desktop
        .global::<UiActions>()
        .on_dispatch(move |intent, value, _| {
            observed.borrow_mut().push((intent, value.to_string()))
        });
    desktop.show().unwrap();
    frame(&adapter, 950, 540);
    advance(&clock, Duration::from_millis(300));

    fn find_log(item: &ItemRc, label: &str) -> Option<ItemRc> {
        accessible_descendents(item).find_map(|child| {
            if child
                .accessible_string_property(AccessibleStringProperty::Label)
                .is_some_and(|value| value == label)
            {
                Some(child)
            } else {
                find_log(&child, label)
            }
        })
    }

    let window = WindowInner::from_pub(desktop.window());
    let tree = ItemRc::new_root(window.component());
    let press = |key: slint::platform::Key| {
        desktop
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        desktop
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    };
    let tab_to = |row: &ItemRc| {
        for _ in 0..20 {
            press(slint::platform::Key::Tab);
            if window
                .focus_item
                .borrow()
                .upgrade()
                .is_some_and(|item| &nearest_accessible_item(item) == row)
            {
                return;
            }
        }
        panic!("Tab did not reach the log row");
    };
    let expect_detail = |value: &str| {
        assert_eq!(
            requests.borrow_mut().drain(..).collect::<Vec<_>>(),
            [(Intent::LogDetail, value.to_owned())]
        );
    };

    let original = find_log(&tree, "display first").expect("first log row");
    tab_to(&original);
    press(slint::platform::Key::Return);
    expect_detail("raw first");
    original.accessible_action(&AccessibilityAction::Default);
    expect_detail("raw first");

    rows[0].message = "translated first".into();
    reconcile(&logs, rows.clone());
    frame(&adapter, 950, 540);
    press(slint::platform::Key::Return);
    expect_detail("raw first");

    rows.remove(0);
    reconcile(&logs, rows);
    frame(&adapter, 950, 540);
    press(slint::platform::Key::Return);
    assert!(
        requests.borrow().is_empty(),
        "focus from the removed record: {:?}",
        requests.borrow()
    );
    original.accessible_action(&AccessibilityAction::Default);
    assert!(requests.borrow().is_empty(), "removed accessible item");

    let current = find_log(&tree, "display second").expect("remaining log row");
    tab_to(&current);
    press(slint::platform::Key::Return);
    expect_detail("raw second");
    current.accessible_action(&AccessibilityAction::Default);
    expect_detail("raw second");
    desktop.hide().unwrap();
}

#[test]
fn desktop_ip_report_stacks_cards_at_their_own_height() {
    let (adapter, clock) = headless(950, 700);
    let probe = DesktopIpReportProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    let geometry = probe.global::<UiGeometry>();
    geometry.on_measured(move |key, bounds| {
        observed
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect());
    });
    geometry.set_enabled(true);
    probe.show().unwrap();
    for (width, scale, columns) in [(950, 1., 2), (950, 1.5, 1), (1280, 1., 3)] {
        adapter.set_size(slint::PhysicalSize::new(width, 700));
        probe.set_text_scale(scale);
        advance(&clock, Duration::from_millis(300));
        frame(&adapter, width as usize, 700);
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, width as usize, 700);
        let bounds = targets.borrow();
        let cards = ["AI", "全球", "日本", "香港", "欧洲", "台湾", "美国"]
            .map(|id| &bounds[&format!("ip-category:{id}")]);
        for (index, card) in cards.iter().enumerate().skip(columns) {
            let above = cards[index - columns];
            assert!((card[0] - above[0]).abs() < 1.);
            assert!((card[1] - above[1] - above[3] - 12.).abs() < 1.);
        }
        if columns > 1 {
            assert!((cards[0][1] - cards[1][1]).abs() < 1.);
            assert!(cards[columns][1] > cards[columns + 1][1]);
        }
    }
    probe.hide().unwrap();
}

#[test]
fn desktop_network_toolbox_keeps_a_stable_detail_viewport() {
    let (adapter, clock) = headless(950, 700);
    let desktop = DesktopNetworkToolboxProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    desktop
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    desktop.global::<UiGeometry>().set_enabled(true);
    desktop.set_results(
        Rc::new(slint::VecModel::from(vec![NetworkResultItem {
            kind: 3,
            label: "结果".into(),
            value: "示例".into(),
            ..Default::default()
        }]))
        .into(),
    );
    desktop.show().unwrap();
    for (width, height, scale) in [(800, 450, 1.3), (950, 700, 1.), (1280, 800, 1.)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        desktop.set_text_scale(scale);
        let mut baseline = None;
        for tool in [0, 4, 9, 10, 11] {
            desktop.set_tool(tool);
            advance(&clock, Duration::from_millis(300));
            frame(&adapter, width as usize, height as usize);
            targets.borrow_mut().clear();
            let geometry = desktop.global::<UiGeometry>();
            geometry.set_revision(geometry.get_revision().wrapping_add(1));
            frame(&adapter, width as usize, height as usize);
            let bounds = targets.borrow();
            let viewport = &bounds["network-detail-viewport"];
            let expected_width = *baseline.get_or_insert(viewport[2]);
            assert!((viewport[2] - expected_width).abs() < 2., "{viewport:?}");
            assert!(viewport[2] > width as f32 / 2., "{viewport:?}");
            assert!((viewport[0] + viewport[2] - width as f32).abs() < 2.);
        }
    }
    desktop.hide().unwrap();
}

#[test]
fn desktop_drag_starts_immediately_and_respects_busy_state() {
    let (adapter, _clock) = headless(300, 240);
    let desktop = DesktopDragProbe::new().unwrap();
    desktop.show().unwrap();
    frame(&adapter, 300, 240);
    let press = || {
        desktop
            .window()
            .dispatch_event(WindowEvent::PointerPressed {
                position: LogicalPosition::new(12., 24.),
                button: PointerEventButton::Left,
            })
    };
    let release = || {
        desktop
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position: LogicalPosition::new(12., 184.),
                button: PointerEventButton::Left,
            })
    };
    press();
    assert!(
        desktop.get_started(),
        "desktop dragging must not require a long press"
    );
    desktop.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(12., 184.),
    });
    release();
    assert_eq!(desktop.get_delta(), 2);
    desktop.set_delta(99);
    press();
    desktop.window().dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });
    release();
    assert!(desktop.get_cancelled());
    assert_eq!(
        desktop.get_delta(),
        99,
        "Escape must cancel rather than drop"
    );
    press();
    desktop.set_context("filtered".into());
    release();
    assert_eq!(
        desktop.get_delta(),
        99,
        "filtering during a desktop drag must not reorder a replacement row"
    );
    desktop.set_handle_enabled(false);
    frame(&adapter, 300, 240);
    press();
    release();
    assert_eq!(desktop.get_delta(), 99, "a busy handle must not reorder");
    desktop.hide().unwrap();
}

#[test]
fn desktop_input_composition_and_horizontal_scroll() {
    use i_slint_core::{
        accessibility::{AccessibleStringProperty, accessible_descendents},
        items::ItemRc,
        window::WindowInner,
    };

    let (adapter, clock) = headless(320, 160);
    let field = DesktopInputProbe::new().unwrap();
    field.show().unwrap();
    field.invoke_focus_field();
    let composition = |preedit: &str, committed: &str, commit: bool| {
        let mut key_event = i_slint_core::input::KeyEvent::default();
        key_event.text = committed.into();
        field.window().dispatch_event(WindowEvent::internal(
            i_slint_core::input::InternalKeyEvent {
                event_type: if commit {
                    i_slint_core::input::KeyEventType::CommitComposition
                } else {
                    i_slint_core::input::KeyEventType::UpdateComposition
                },
                preedit_text: preedit.into(),
                key_event,
                ..Default::default()
            },
        ));
        frame(&adapter, 320, 160);
    };
    assert!(field.get_placeholder());
    composition("pin", "", false);
    assert_eq!(field.get_text(), "");
    assert!(!field.get_placeholder());
    composition("", "", false);
    assert!(field.get_placeholder());
    composition("拼", "", false);
    assert!(!field.get_placeholder());
    composition("", "拼音 🙂", true);
    assert_eq!(field.get_text(), "拼音 🙂");
    assert!(!field.get_placeholder());

    let tree = ItemRc::new_root(WindowInner::from_pub(field.window()).component());
    let input = accessible_descendents(&tree)
        .find(|item| {
            item.accessible_string_property(AccessibleStringProperty::Label)
                .is_some_and(|label| label == "Desktop placeholder")
        })
        .unwrap();
    let origin_x = || input.map_to_window(Default::default()).x;
    let press = |key: slint::platform::Key| {
        field
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    };
    let move_to_edge = |start: bool| {
        use slint::platform::Key;

        if cfg!(target_os = "macos") {
            press(Key::Control);
            press(if start {
                Key::LeftArrow
            } else {
                Key::RightArrow
            });
            field.window().dispatch_event(WindowEvent::KeyReleased {
                text: Key::Control.into(),
            });
        } else {
            press(if start { Key::Home } else { Key::End });
        }
    };
    let left = origin_x();
    let suffix = format!(" https://example.test/{}終🦀", "a".repeat(200));
    composition("", &suffix, true);
    let draft = format!("拼音 🙂{suffix}");
    assert_eq!(field.get_text(), draft);
    assert!(origin_x() < left - 300.);
    move_to_edge(true);
    assert_eq!(origin_x(), left);
    field.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(100., 95.),
        delta_x: -160.,
        delta_y: 0.,
    });
    advance(&clock, Duration::from_millis(300));
    assert!(origin_x() < left - 100.);
    assert_eq!(field.get_text(), draft);
    move_to_edge(false);
    press(slint::platform::Key::Backspace);
    assert_eq!(field.get_text(), draft.strip_suffix('🦀').unwrap());
    field.set_text("".into());
    frame(&adapter, 320, 160);
    assert!(field.get_placeholder());
    assert_eq!(origin_x(), left);
    field.hide().unwrap();
}

#[test]
fn desktop_shared_controls_follow_modal_notice_and_focus() {
    let (adapter, clock) = headless(320, 160);
    let probe = DesktopControlAccessProbe::new().unwrap();
    probe.show().unwrap();
    frame(&adapter, 320, 160);
    let click = || {
        for event in [
            WindowEvent::PointerPressed {
                position: LogicalPosition::new(30., 25.),
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position: LogicalPosition::new(30., 25.),
                button: PointerEventButton::Left,
            },
        ] {
            probe.window().dispatch_event(event);
        }
    };
    click();
    assert_eq!(probe.get_clicks(), 1);
    probe.set_modal(1);
    frame(&adapter, 320, 160);
    click();
    assert_eq!(probe.get_clicks(), 1);
    probe.set_modal(10);
    frame(&adapter, 320, 160);
    click();
    assert_eq!(probe.get_clicks(), 2);
    probe.set_modal(0);
    probe.set_notice("critical".into());
    probe.set_notice_critical(true);
    frame(&adapter, 320, 160);
    click();
    assert_eq!(probe.get_clicks(), 2);
    probe.set_notice_critical(false);
    frame(&adapter, 320, 160);
    click();
    assert_eq!(probe.get_clicks(), 3);
    probe.set_focus_target("test-field".into());
    probe.set_focus_revision(1);
    advance(&clock, Duration::from_millis(20));
    frame(&adapter, 320, 160);
    probe
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: "x".into() });
    assert_eq!(probe.get_text(), "x");
    probe.hide().unwrap();
}

#[test]
fn panel_shadow_ring_matches_the_built_in_shadow_at_every_scale() {
    let (adapter, _clock) = headless(320, 220);
    let probe = PanelShadowProbe::new().unwrap();
    probe.show().unwrap();
    // Every panel shadow the app uses, including the dialog and notice overrides.
    for (blur, offset, radius) in [
        (6., 1., 12.),
        (16., 5., 18.),
        (20., 4., 14.),
        (32., 8., 18.),
        (6., 1., 0.),
    ] {
        for palette in 0..4 {
            for scale in [1., 1.25, 1.5, 1.75, 2.] {
                probe
                    .window()
                    .dispatch_event(WindowEvent::ScaleFactorChanged {
                        scale_factor: scale,
                    });
                let (width, height) = ((320. * scale) as usize, (220. * scale) as usize);
                adapter.set_size(slint::PhysicalSize::new(width as u32, height as u32));
                probe.set_blur(blur);
                probe.set_offset(offset);
                probe.set_radius(radius);
                probe.set_palette(palette);
                probe.set_reference(true);
                let reference = frame(&adapter, width, height);
                probe.set_reference(false);
                let ring = frame(&adapter, width, height);
                let difference = reference
                    .iter()
                    .zip(&ring)
                    .map(|(a, b)| {
                        a.r.abs_diff(b.r)
                            .max(a.g.abs_diff(b.g))
                            .max(a.b.abs_diff(b.b))
                    })
                    .max()
                    .unwrap();
                assert!(
                    difference <= 1,
                    "blur {blur}, palette {palette}, scale {scale}: difference {difference}"
                );
            }
        }
    }
    probe.hide().unwrap();
}

#[test]
fn desktop_scroll_clamps_after_content_and_viewport_changes() {
    let (adapter, clock) = headless(500, 240);
    let desktop = DesktopScrollProbe::new().unwrap();
    desktop.show().unwrap();
    frame(&adapter, 500, 240);
    assert!(desktop.get_extent() >= 1000.);
    let wheel = |delta_y| {
        desktop
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(100., 100.),
                delta_x: 0.,
                delta_y,
            });
    };
    wheel(-10000.);
    advance(&clock, Duration::from_secs(1));
    frame(&adapter, 500, 240);
    assert_eq!(desktop.get_offset(), 240. - desktop.get_extent());
    wheel(10000.);
    advance(&clock, Duration::from_secs(1));
    frame(&adapter, 500, 240);
    assert_eq!(desktop.get_offset(), 0.);
    wheel(-200.);
    advance(&clock, Duration::from_secs(1));
    frame(&adapter, 500, 240);
    desktop.set_rows(0);
    frame(&adapter, 500, 240);
    assert_eq!(desktop.get_extent(), 240.);
    assert_eq!(desktop.get_offset(), 0.);
    desktop.set_rows(20);
    frame(&adapter, 500, 240);
    wheel(-200.);
    advance(&clock, Duration::from_secs(1));
    frame(&adapter, 500, 240);
    assert!(desktop.get_offset() < 0.);
    adapter.set_size(slint::PhysicalSize::new(500, 1400));
    frame(&adapter, 500, 1400);
    assert_eq!(desktop.get_offset(), 0.);
    desktop.hide().unwrap();
}

#[test]
fn desktop_mouse_wheel_scrolls_without_a_settle_animation() {
    let (adapter, _clock) = headless(500, 240);
    let desktop = DesktopScrollProbe::new().unwrap();
    desktop.show().unwrap();
    frame(&adapter, 500, 240);

    desktop
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(100., 100.),
            delta_x: 0.,
            delta_y: -120.,
        });

    assert_eq!(desktop.get_offset(), -120.);
    desktop.hide().unwrap();
}

#[test]
fn desktop_slow_scroll_stays_on_the_physical_pixel_grid() {
    use i_slint_core::{
        input::{BackendMouseEvent, TouchPhase},
        lengths::LogicalPoint,
    };

    let (adapter, clock) = headless(500, 240);
    let desktop = DesktopScrollProbe::new().unwrap();
    desktop.show().unwrap();

    let wheel_moved = |window: &slint::Window, delta_y: f32| {
        window.dispatch_event(WindowEvent::internal(BackendMouseEvent::Wheel {
            position: LogicalPoint::new(100., 100.),
            delta_x: 0.,
            delta_y,
            phase: TouchPhase::Moved,
        }));
    };

    for scale in [1.25_f32, 1.5, 1.75, 2.0] {
        desktop
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        let width = (500. * scale).round() as usize;
        let height = (240. * scale).round() as usize;
        adapter.set_size(slint::PhysicalSize::new(width as u32, height as u32));
        desktop
            .global::<UiGeometry>()
            .set_device_scale_factor(scale);
        desktop.set_offset(0.0);
        frame(&adapter, width, height);

        // Small step scrolling must preserve sub-pixel scroll offset while keeping
        // the rendered content strictly aligned to the physical pixel grid.
        for step in 1..=8 {
            desktop
                .window()
                .dispatch_event(WindowEvent::PointerScrolled {
                    position: LogicalPosition::new(100., 100.),
                    delta_x: 0.,
                    delta_y: -0.1,
                });
            frame(&adapter, width, height);
            let expected_offset = -0.1 * step as f32;
            assert!(
                (desktop.get_offset() - expected_offset).abs() < 0.001,
                "scale {scale} step {step}: offset {} != {expected_offset}",
                desktop.get_offset()
            );
            let physical_rendered = desktop.get_rendered_offset() * scale;
            assert!(
                (physical_rendered - physical_rendered.round()).abs() < 0.002,
                "scale {scale} step {step}: rendered physical offset is {physical_rendered}"
            );
            let physical_row = desktop.get_first_row_y() * scale;
            assert!(
                (physical_row - physical_row.round()).abs() < 0.002,
                "scale {scale} step {step}: first-row physical y is {physical_row}"
            );
        }

        // Real desktop mouse wheel events (TouchPhase::Moved) run Slint's 180ms
        // wheel_simulation animation; snapping must never overwrite content-y or
        // cancel the running animation while every rendered frame stays on grid.
        desktop.set_offset(0.0);
        frame(&adapter, width, height);
        wheel_moved(desktop.window(), -30.);
        let mut previous = desktop.get_offset();
        let mut moved_mid_animation = false;
        for tick in 0..20 {
            advance(&clock, Duration::from_millis(16));
            frame(&adapter, width, height);
            let current = desktop.get_offset();
            assert!(
                current <= previous + 0.001,
                "scale {scale} tick {tick}: wheel animation bounced from {previous} to {current}"
            );
            if current < -1.0 && current > -29.0 {
                moved_mid_animation = true;
            }
            let physical_row = desktop.get_first_row_y() * scale;
            assert!(
                (physical_row - physical_row.round()).abs() < 0.002,
                "scale {scale} tick {tick}: animated physical y is {physical_row}"
            );
            previous = current;
        }
        assert!(
            moved_mid_animation,
            "scale {scale}: wheel animation should progress across frames"
        );
        assert!(
            (desktop.get_offset() - (-30.0)).abs() < 0.05,
            "scale {scale}: wheel animation stalled at {} instead of -30.0",
            desktop.get_offset()
        );

        // A second slow notch mid-animation must accumulate and complete cleanly.
        wheel_moved(desktop.window(), -25.);
        advance(&clock, Duration::from_millis(48));
        frame(&adapter, width, height);
        wheel_moved(desktop.window(), -25.);
        for _ in 0..20 {
            advance(&clock, Duration::from_millis(16));
            frame(&adapter, width, height);
            let physical_row = desktop.get_first_row_y() * scale;
            assert!(
                (physical_row - physical_row.round()).abs() < 0.002,
                "scale {scale}: chained animated physical y is {physical_row}"
            );
        }
        assert!(
            (desktop.get_offset() - (-80.0)).abs() < 0.1,
            "scale {scale}: chained wheel animation stalled at {} instead of -80.0",
            desktop.get_offset()
        );
    }

    desktop.hide().unwrap();

    // Virtual ListView must also complete its wheel animation without interruption.
    let list_probe = DesktopListScrollProbe::new().unwrap();
    list_probe.show().unwrap();
    let scale = 1.25_f32;
    let width = (500. * scale).round() as usize;
    let height = (240. * scale).round() as usize;
    list_probe
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    adapter.set_size(slint::PhysicalSize::new(width as u32, height as u32));
    list_probe
        .global::<UiGeometry>()
        .set_device_scale_factor(scale);
    frame(&adapter, width, height);
    wheel_moved(list_probe.window(), -60.);
    for _ in 0..20 {
        advance(&clock, Duration::from_millis(16));
        frame(&adapter, width, height);
        let physical_rendered = list_probe.get_rendered_offset() * scale;
        assert!(
            (physical_rendered - physical_rendered.round()).abs() < 0.002,
            "ListView physical rendered offset is {physical_rendered}"
        );
    }
    assert!(
        (list_probe.get_offset() - (-60.0)).abs() < 0.1,
        "ListView wheel animation stalled at {} instead of -60.0",
        list_probe.get_offset()
    );
    list_probe
        .global::<UiGeometry>()
        .set_device_scale_factor(1.0);
    list_probe.hide().unwrap();
}

#[test]
fn settings_navigation_tracks_scroll_and_preserves_drafts() {
    let (adapter, clock) = headless(740, 360);
    let settings = SettingsScrollProbe::new().unwrap();
    settings.global::<Motion>().set_initialized(true);
    settings.set_draft("7897".into());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured_targets = targets.clone();
    settings
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            measured_targets
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect::<Vec<f32>>());
        });
    let geometry = settings.global::<UiGeometry>();
    geometry.set_enabled(true);
    geometry.set_revision(geometry.get_revision().wrapping_add(1));
    settings.show().unwrap();
    frame(&adapter, 740, 360);
    advance(&clock, Duration::from_secs(1));
    let active_section = |pixels: &[slint::Rgb8Pixel]| {
        let selected = settings.get_selected_color();
        let selected = slint::Rgb8Pixel::new(selected.red(), selected.green(), selected.blue());
        let bounds = targets.borrow();
        let highlighted: Vec<_> = ["常规", "网络", "内核", "外观", "更新", "计划任务"]
            .iter()
            .enumerate()
            .filter_map(|(index, _)| {
                let target = &bounds[&format!("settings-section:{index}")];
                let horizontal = (target[0] + 5.) as usize;
                let vertical = (target[1] + target[3] / 2.) as usize;
                (pixels[vertical * 740 + horizontal] == selected).then_some(index)
            })
            .collect();
        assert_eq!(highlighted.len(), 1);
        highlighted[0]
    };
    assert_eq!(active_section(&frame(&adapter, 740, 360)), 0);
    for (delta_y, expected) in [
        (-48., vec![0, 1, 2, 3, 4, 5]),
        (48., vec![5, 4, 3, 2, 1, 0]),
    ] {
        let mut visited = vec![active_section(&frame(&adapter, 740, 360))];
        for _ in 0..80 {
            let previous = settings.get_offset();
            settings
                .window()
                .dispatch_event(WindowEvent::PointerScrolled {
                    position: LogicalPosition::new(600., 180.),
                    delta_x: 0.,
                    delta_y,
                });
            advance(&clock, Duration::from_secs(1));
            let active = active_section(&frame(&adapter, 740, 360));
            if active != *visited.last().unwrap() {
                visited.push(active);
            }
            if settings.get_offset() == previous {
                break;
            }
        }
        assert_eq!(visited, expected);
    }
    for expected in [0, 1, 2] {
        let bounds = targets.borrow()[&format!("settings-section:{expected}")].clone();
        let position = LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
        for event in [
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            settings.window().dispatch_event(event);
        }
        advance(&clock, Duration::from_secs(1));
        assert_eq!(active_section(&frame(&adapter, 740, 360)), expected);
    }
    adapter.set_size(slint::PhysicalSize::new(740, 2400));
    frame(&adapter, 740, 2400);
    advance(&clock, Duration::from_secs(1));
    let pixels = frame(&adapter, 740, 2400);
    assert_eq!(settings.get_offset(), 0.);
    assert_eq!(active_section(&pixels), 0);
    assert_eq!(settings.get_draft(), "7897");
    settings.hide().unwrap();
}

#[test]
fn drawer_closes_on_outside_click_and_keeps_header_and_panel_interactive() {
    use clash_client_ui as desktop;

    let (adapter, clock) = headless(960, 700);
    let window = desktop::AppWindow::new().unwrap();
    let data = window.global::<desktop::UiData>();
    data.set_page(3);
    data.set_ready(true);
    data.set_running(true);
    let intents = Rc::new(RefCell::new(Vec::new()));
    let recorded = intents.clone();
    window
        .global::<desktop::UiActions>()
        .on_dispatch(move |intent, subject, detail| {
            recorded
                .borrow_mut()
                .push((intent, subject.to_string(), detail.to_string()));
        });
    window.show().unwrap();
    let click = |x: f32, y: f32| {
        let position = LogicalPosition::new(x, y);
        for event in [
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            window.window().dispatch_event(event);
        }
    };

    for modal in [10, 15] {
        intents.borrow_mut().clear();
        data.set_modal(modal);
        advance(&clock, Duration::from_millis(300));
        frame(&adapter, 960, 700);

        // Clicking inside the right-hand drawer panel must not dismiss it.
        click(820.0, 260.0);
        frame(&adapter, 960, 700);
        assert!(
            !intents
                .borrow()
                .iter()
                .any(|(intent, _, _)| *intent == desktop::Intent::CancelConfirm),
            "modal {modal}: click inside drawer unexpectedly dismissed it"
        );

        // Clicking inside the 44px title bar above the drawer overlay must not dismiss it.
        click(120.0, 20.0);
        frame(&adapter, 960, 700);
        assert!(
            !intents
                .borrow()
                .iter()
                .any(|(intent, _, _)| *intent == desktop::Intent::CancelConfirm),
            "modal {modal}: click in title bar unexpectedly dismissed drawer"
        );

        // Clicking the dimmed backdrop outside the drawer must dismiss it.
        click(120.0, 260.0);
        frame(&adapter, 960, 700);
        assert!(
            intents
                .borrow()
                .iter()
                .any(|(intent, _, _)| *intent == desktop::Intent::CancelConfirm),
            "modal {modal}: click outside drawer must dispatch CancelConfirm"
        );
    }
    window.hide().unwrap();
}

#[test]
fn subpages_share_header_back_button_and_escape_return() {
    use clash_client_ui as desktop;

    let (adapter, clock) = headless(1100, 760);
    let window = desktop::AppWindow::new().unwrap();
    let data = window.global::<desktop::UiData>();
    data.set_ready(true);
    data.set_running(true);
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured = targets.clone();
    let geometry = window.global::<desktop::UiGeometry>();
    geometry.set_enabled(true);
    geometry.on_measured(move |key, bounds| {
        measured
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    let intents = Rc::new(RefCell::new(Vec::new()));
    let recorded = intents.clone();
    window
        .global::<desktop::UiActions>()
        .on_dispatch(move |intent, subject, detail| {
            recorded
                .borrow_mut()
                .push((intent, subject.to_string(), detail.to_string()));
        });
    window.show().unwrap();
    let render = || {
        advance(&clock, Duration::from_millis(300));
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, 1100, 760);
        advance(&clock, Duration::ZERO);
    };
    let click_bounds = |bounds: &[f32]| {
        let position = LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
        for event in [
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            window.window().dispatch_event(event);
        }
    };

    // Baseline: Theme manager header back button.
    data.set_page(9);
    data.set_fake_ip_editor(false);
    window.set_theme_manager_open(true);
    render();
    let theme_back = targets.borrow()["theme-manager-back"].clone();
    click_bounds(&theme_back);
    render();
    assert!(!window.get_theme_manager_open());

    // Fake-IP exclusions must place its back button at the exact same header slot.
    intents.borrow_mut().clear();
    data.set_page(9);
    data.set_fake_ip_editor(true);
    render();
    let fake_ip_back = targets.borrow()["fake-ip-back"].clone();
    for index in 0..4 {
        assert!(
            (fake_ip_back[index] - theme_back[index]).abs() <= 1.0,
            "fake-ip-back {fake_ip_back:?} != theme-manager-back {theme_back:?}"
        );
    }
    click_bounds(&fake_ip_back);
    assert!(
        intents.borrow().iter().any(|(intent, subject, _)| *intent
            == desktop::Intent::FakeIpEditor
            && subject == "false"),
        "clicking fake-ip-back must leave Fake-IP editor"
    );

    // LAN sharing uses the same header slot.
    intents.borrow_mut().clear();
    data.set_fake_ip_editor(false);
    data.set_lan_editor(true);
    render();
    let lan_back = targets.borrow()["lan-back"].clone();
    for index in 0..4 {
        assert!(
            (lan_back[index] - theme_back[index]).abs() <= 1.0,
            "lan-back {lan_back:?} != theme-manager-back {theme_back:?}"
        );
    }
    click_bounds(&lan_back);
    assert!(
        intents.borrow().iter().any(|(intent, subject, _)| *intent
            == desktop::Intent::LanEditor
            && subject == "false"),
        "clicking lan-back must leave LAN sharing"
    );
    data.set_lan_editor(false);

    // Installed and downloadable cores share one page and the same slot.
    intents.borrow_mut().clear();
    data.set_core_manager(true);
    data.set_core_releases(slint::ModelRc::new(slint::VecModel::from(vec![
        desktop::CoreReleaseItem {
            id: "v1.19.34".into(),
            title: "v1.19.34".into(),
            ..Default::default()
        },
    ])));
    render();
    assert!(targets.borrow().contains_key("core:auto"));
    assert!(targets.borrow().contains_key("core-install:v1.19.34"));
    let core_back = targets.borrow()["core-back"].clone();
    for index in 0..4 {
        assert!(
            (core_back[index] - theme_back[index]).abs() <= 1.0,
            "core-back {core_back:?} != theme-manager-back {theme_back:?}"
        );
    }
    click_bounds(&core_back);
    assert!(
        intents.borrow().iter().any(
            |(intent, subject, _)| *intent == desktop::Intent::CoreManager && subject == "false"
        ),
        "clicking core-back must leave the core manager"
    );

    // The optional core has no bundled version to list until one is downloaded.
    data.set_core_oxidepath(true);
    targets.borrow_mut().clear();
    render();
    assert!(!targets.borrow().contains_key("core:auto"));
    assert!(targets.borrow().contains_key("core-install:v1.19.34"));
    data.set_core_versions(slint::ModelRc::new(slint::VecModel::from(vec![
        desktop::CoreItem {
            id: "v0.1.0-alpha.14".into(),
            title: "v0.1.0-alpha.14".into(),
            usable: true,
            removable: true,
            ..Default::default()
        },
    ])));
    render();
    assert!(targets.borrow().contains_key("core:auto"));
    assert!(targets.borrow().contains_key("core-remove:v0.1.0-alpha.14"));
    data.set_core_oxidepath(false);
    data.set_core_manager(false);

    // IP check detail subpage shares the same header back button.
    intents.borrow_mut().clear();
    data.set_fake_ip_editor(false);
    data.set_page(7);
    data.set_sites_report(false);
    render();
    let ip_back = targets.borrow()["ip-check-back"].clone();
    for index in 0..4 {
        assert!(
            (ip_back[index] - theme_back[index]).abs() <= 1.0,
            "ip-check-back {ip_back:?} != theme-manager-back {theme_back:?}"
        );
    }
    click_bounds(&ip_back);
    assert!(
        intents
            .borrow()
            .iter()
            .any(|(intent, _, _)| *intent == desktop::Intent::SiteReport),
        "clicking ip-check-back must return to report"
    );

    // AI check section detail shares the same header back button and Escape handling.
    intents.borrow_mut().clear();
    data.set_sites_report(true);
    data.set_page(8);
    data.set_claude_filter(0);
    render();
    let ai_back = targets.borrow()["ai-check-back"].clone();
    for index in 0..4 {
        assert!(
            (ai_back[index] - theme_back[index]).abs() <= 1.0,
            "ai-check-back {ai_back:?} != theme-manager-back {theme_back:?}"
        );
    }
    window.window().dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });
    assert!(
        intents.borrow().iter().any(|(intent, subject, _)| *intent
            == desktop::Intent::ClaudeFilter
            && subject == "-1"),
        "Escape in AI check detail must return to summary"
    );
    window.hide().unwrap();
}

#[test]
fn settings_smooth_scroll_steps_without_idle_clock() {
    let (adapter, clock) = headless(740, 360);
    let settings = SettingsScrollProbe::new().unwrap();
    settings.global::<Motion>().set_initialized(true);
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured = targets.clone();
    let geometry = settings.global::<UiGeometry>();
    geometry.set_enabled(true);
    geometry.on_measured(move |key, bounds| {
        measured
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    settings.show().unwrap();
    advance(&clock, Duration::from_millis(50));
    geometry.set_revision(geometry.get_revision().wrapping_add(1));
    frame(&adapter, 740, 360);
    let nav = targets.borrow()["settings-section:4"].clone();
    let pos = LogicalPosition::new(nav[0] + nav[2] / 2., nav[1] + nav[3] / 2.);
    for event in [
        WindowEvent::PointerPressed {
            position: pos,
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position: pos,
            button: PointerEventButton::Left,
        },
    ] {
        settings.window().dispatch_event(event);
    }
    advance(&clock, Duration::from_millis(60));
    frame(&adapter, 740, 360);
    let mid = settings.get_offset();
    advance(&clock, Duration::from_millis(300));
    frame(&adapter, 740, 360);
    let end = settings.get_offset();
    assert!(
        mid < -1.0 && mid > end + 1.0,
        "SmoothScroll should step smoothly across frames: mid={mid}, end={end}"
    );
    assert!(
        !adapter.has_active_animations(),
        "SmoothScroll must leave no idle animations after settling"
    );
    settings.hide().unwrap();
}
