//! Exercise production virtual lists and rule gestures with a software window.
use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{
        Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
        WindowEventDispatchResult,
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
    import { ListView, ListHeader, MField, MDragHandle, MButton } from "../../../../crates/client-ui/ui/mobile/shared/controls.slint";
    import { ListReorderGesture, ListReorderPreview } from "../../../../crates/client-ui/ui/components/list-reorder.slint";
    import { PageSurface } from "../../../../crates/client-ui/ui/components/motion.slint";
    import { MobileFrame } from "../../../../crates/client-ui/ui/mobile/shared/frame.slint";
    import { MobileView } from "../../../../crates/client-ui/ui/mobile/shared/state.slint";
    import { MobileData } from "../../../../crates/client-ui/ui/mobile/shared/state.slint";
    export { MobileData, ConnectionDetailSnapshot, ConnectionDetailStatus } from "../../../../crates/client-ui/ui/mobile/shared/state.slint";
    export { DetailItem, LogItem } from "../../../../crates/client-ui/ui/models.slint";
    import { MobileProxies, MobileSubscriptions, MobileConnections, MobileRules, MobileNetwork, RulesRow, LogsRow } from "../../../../crates/client-ui/ui/mobile/shared/pages.slint";
    import { MobileModal } from "../../../../crates/client-ui/ui/mobile/shared/details.slint";
    import { AppearanceSettings } from "../../../../crates/client-ui/ui/mobile/shared/settings.slint";
    import { AndroidSurface } from "../../../../crates/client-ui/ui/mobile/android/app.slint";
    import { AndroidSettings } from "../../../../crates/client-ui/ui/mobile/android/settings.slint";
    export { AndroidPreview } from "../../../../crates/client-ui/ui/mobile/android/preview.slint";
    import { AndroidApplications } from "../../../../crates/client-ui/ui/mobile/android/applications.slint";
    import { AndroidApplicationPolicies } from "../../../../crates/client-ui/ui/mobile/android/application-policies.slint";
    import { AndroidData, ApplicationItem } from "../../../../crates/client-ui/ui/mobile/android/state.slint";
    export { ApplicationItem, ApplicationPolicyApp } from "../../../../crates/client-ui/ui/mobile/android/state.slint";
    export { AndroidData, AndroidActions, AndroidIntent } from "../../../../crates/client-ui/ui/mobile/android/state.slint";
    import { IosSurface } from "../../../../crates/client-ui/ui/mobile/ios/app.slint";
    import { PageViews } from "../../../../crates/client-ui/ui/components/view-toggle.slint";
    import { NoticeCountdown } from "../../../../crates/client-ui/ui/components/motion.slint";
    export { GroupItem, ProfileItem, NodeItem, NodePair } from "../../../../crates/client-ui/ui/models.slint";
    export { Motion } from "../../../../crates/client-ui/ui/components/motion.slint";
    export { ConnectionItem } from "../../../../crates/client-ui/ui/models.slint";
    export { ReportItem } from "../../../../crates/client-ui/ui/models.slint";
    export { MobileActions, MobileIntent, MobileView } from "../../../../crates/client-ui/ui/mobile/shared/state.slint";
    import { GroupItem, ProfileItem, ConnectionItem, ReportItem, LogItem, NetworkResultItem } from "../../../../crates/client-ui/ui/models.slint";
    import { Theme } from "../../../../crates/client-ui/ui/theme/palette.slint";
    export { UiGeometry } from "../../../../crates/client-ui/ui/components/geometry.slint";

    export component CompactButtonProbe inherits Window {
        preferred-width: 200px; preferred-height: 100px;
        background: #010203;
        in-out property <bool> enabled: true;
        out property <int> clicks;
        out property <length> target-height: action.height;
        action := MButton {
            x: 20px; y: 20px; width: 80px; text: "使用中";
            compact: true; primary: true; enabled: root.enabled;
            clicked => { root.clicks += 1; }
        }
    }

    export component MobileLogRowProbe inherits Window {
        in-out property <LogItem> entry;
        LogsRow { x: 0px; y: 0px; width: parent.width; item: root.entry; }
    }

    export component NetworkToolboxProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <int> tool <=> MobileData.network-tool;
        in-out property <bool> opened <=> MobileView.network-open;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> busy <=> MobileData.probe-busy;
        in-out property <[NetworkResultItem]> results <=> MobileData.probe-results;
        MobileNetwork { width: parent.width; height: parent.height; }
    }

    export component CountdownProbe inherits Window {
        preferred-width: 300px; preferred-height: 80px;
        in-out property <float> elapsed <=> countdown.elapsed;
        in-out property <int> revision <=> countdown.revision;
        out property <float> remaining <=> countdown.value;
        countdown := NoticeCountdown { width: parent.width; track: #333; fill: #abc; }
    }

    export component MobileProfilesProbe inherits Window {
        preferred-width: 740px; preferred-height: 1100px;
        in-out property <[ProfileItem]> profiles <=> MobileData.profiles;
        in-out property <bool> list-view <=> PageViews.profiles-list;
        in-out property <string> selected-id <=> MobileView.selected-id;
        in-out property <int> detail <=> MobileView.detail;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> busy <=> MobileData.profile-busy;
        in-out property <bool> paginated <=> MobileData.profiles-paginated;
        in-out property <int> page-index <=> MobileData.profile-page-index;
        in-out property <bool> previous <=> MobileData.profile-previous;
        in-out property <bool> next <=> MobileData.profile-next;
        in-out property <string> query <=> MobileView.query;
        MobileSubscriptions { width: parent.width; height: parent.height; }
    }

    export component MobileGroupsProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        in-out property <[GroupItem]> groups <=> MobileData.groups;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <bool> core-running <=> MobileData.core-running;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> paginated <=> MobileData.groups-paginated;
        in-out property <int> page-index <=> MobileData.group-page-index;
        in-out property <bool> previous <=> MobileData.group-previous;
        in-out property <bool> next <=> MobileData.group-next;
        in-out property <string> query <=> MobileView.query;
        MobileProxies { width: parent.width; height: parent.height; }
    }

    export component MobileRuleRowsProbe inherits Window {
        preferred-width: 393px; preferred-height: 400px;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> protection-pending <=> MobileData.protection-pending;
        in-out property <int> detail <=> MobileView.detail;
        in-out property <string> selected-id <=> MobileView.selected-id;
        out property <length> viewport-width: root.width;
        out property <length> custom-height: custom.height;
        out property <length> subscription-height: subscription.height;
        out property <length> shortcut-height: shortcut.height;
        Rectangle {
            width: parent.width; height: parent.height;
            custom := RulesRow {
                x: 0px; y: 0px; width: parent.width;
                item: { id: "custom", position: "1", kind: "DOMAIN-SUFFIX", value: "a-very-long-domain-name.example.com", policy: "DIRECT", source: "自定义", enabled: true };
            }
            subscription := RulesRow {
                x: 0px; y: custom.y + custom.height + 1px; width: parent.width;
                item: { id: "subscription", position: "2", kind: "MATCH", policy: "A very long policy name", source: "订阅", enabled: true };
            }
            shortcut := RulesRow {
                x: 0px; y: subscription.y + subscription.height + 1px; width: parent.width;
                item: { id: "shortcut", position: "3", kind: "GEOIP", value: "CN", policy: "DIRECT", source: "快捷规则", enabled: true };
            }
        }
    }

    export component MobileConnectionsProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <[ConnectionItem]> connections <=> MobileData.connections;
        in-out property <int> page-index <=> MobileData.connection-page-index;
        in-out property <string> query <=> MobileView.query;
        in-out property <int> detail <=> MobileView.detail;
        in-out property <bool> protected <=> MobileData.protected;
        init => {
            MobileData.connection-count = "12";
            MobileData.connection-page = "1 / 1 · 12 条";
        }
        MobileConnections { width: parent.width; height: parent.height; }
    }

    export component MobileRulesProbe inherits Window {
        preferred-width: 393px; preferred-height: 720px;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <string> query <=> MobileView.query;
        out property <string> drag-id <=> MobileView.rule-drag-id;
        out property <string> drag-target <=> MobileView.rule-drag-target;
        init => {
            MobileData.rule-profiles = [{id: "first-profile", label: "我的订阅"}, {id: "second-profile", label: "我的订阅"}];
            MobileData.rule-profile = "first-profile";
            MobileData.rule-profile-label = "我的订阅";
            MobileData.rule-types = ["DOMAIN", "DOMAIN-SUFFIX", "MATCH"];
            MobileData.rules = [
                { id: "first", position: "1", kind: "DOMAIN-SUFFIX", value: "first.test", policy: "DIRECT", source: "自定义", enabled: true },
                { id: "second", position: "2", kind: "DOMAIN-SUFFIX", value: "second.test", policy: "Proxy", source: "订阅", enabled: true },
                { id: "third", position: "3", kind: "MATCH", policy: "DIRECT", source: "订阅", enabled: true }
            ];
        }
        MobileRules { width: parent.width; height: parent.height; }
    }

    export component ApplicationsProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        in-out property <[ApplicationItem]> applications <=> AndroidData.applications;
        in-out property <length> offset <=> AndroidData.applications-scroll-y;
        in-out property <string> query <=> AndroidData.applications-query;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> protection-pending <=> MobileData.protection-pending;
        in-out property <bool> dirty <=> MobileView.draft-dirty;
        in-out property <bool> loaded <=> AndroidData.applications-loaded;
        in-out property <string> error <=> AndroidData.applications-error;
        in-out property <int> mode <=> AndroidData.applications-mode;
        in-out property <int> filter <=> AndroidData.applications-filter;
        in-out property <int> detail <=> MobileView.detail;
        in-out property <bool> opened: true;
        if root.opened: AndroidApplications { width: parent.width; height: parent.height; }
        init => { AndroidData.applications-loaded = true; }
    }

    export component MobileStartupProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        in property <bool> use-ios;
        in-out property <int> page <=> MobileView.page;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <bool> core-running <=> MobileData.core-running;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> protection-pending <=> MobileData.protection-pending;
        in-out property <bool> working <=> MobileData.working;
        in-out property <string> notice <=> MobileView.notice;
        in-out property <bool> notice-error <=> MobileView.notice-error;
        in-out property <bool> notice-critical <=> MobileView.notice-critical;
        if !root.use-ios: AndroidSurface { width: parent.width; height: parent.height; }
        if root.use-ios: IosSurface { width: parent.width; height: parent.height; }
    }

    export component ApplicationPoliciesProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        min-width: 0px; min-height: 0px;
        out property <length> viewport-width: root.width;
        out property <length> viewport-height: root.height;
        in-out property <bool> supported <=> AndroidData.policies-supported;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> protection-pending <=> MobileData.protection-pending;
        in-out property <bool> dirty <=> MobileView.draft-dirty;
        in-out property <bool> choosing <=> AndroidData.policies-choosing;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <length> offset <=> AndroidData.policies-scroll-y;
        in-out property <bool> opened: true;
        init => {
            AndroidData.policies-profile = "A very long subscription name";
            AndroidData.policies-applications = [{ name: "Browser", package: "org.example.browser", selected: true, available: true }];
            AndroidData.policies-name = "浏览器规则";
            AndroidData.policies-editing = true;
            AndroidData.policies-selected = 1;
            AndroidData.policies-targets = ["直连", "拦截"];
            AndroidData.policies-target = "直连";
            AndroidData.policies-status = "只作用于进入 VPN 的应用；未指定的应用跟随配置。";
        }
        if root.opened: AndroidApplicationPolicies { width: root.width; height: root.height; }
    }

    export component MobileAccentProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        min-width: 0px; min-height: 0px;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> protection-pending <=> MobileData.protection-pending;
        Rectangle {
            x: 12px; y: 12px; width: parent.width - 24px; height: parent.height - 24px;
            AppearanceSettings { width: parent.width; }
        }
    }

    export component AppearanceSettingsProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        min-width: 0px; min-height: 0px;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> protection-pending <=> MobileData.protection-pending;
        in-out property <float> text-scale <=> Theme.text-scale;
        in-out property <bool> opened;
        Rectangle {
            x: 12px; y: 12px; width: parent.width - 24px; height: parent.height - 24px;
            if root.opened: AppearanceSettings { width: parent.width; }
        }
    }

    export component AndroidSettingsProbe inherits Window {
        preferred-width: 620px; preferred-height: 600px;
        min-width: 0px; min-height: 0px;
        in-out property <length> scroll-y <=> MobileView.settings-scroll-y;
        out property <int> active-section: settings.active-section;
        settings := AndroidSettings { width: parent.width; height: parent.height; }
    }

    export component MobileNoticeProbe inherits Window {
        preferred-width: 393px; preferred-height: 852px;
        forward-focus: surface;
        in-out property <string> notice <=> MobileView.notice;
        in-out property <bool> notice-error <=> MobileView.notice-error;
        in-out property <bool> notice-critical <=> MobileView.notice-critical;
        in-out property <bool> recover-network <=> MobileView.notice-recover-network;
        in-out property <bool> vpn-connected <=> MobileData.vpn-connected;
        in-out property <bool> core-running <=> MobileData.core-running;
        in-out property <bool> protected <=> MobileData.protected;
        in-out property <bool> protection-pending <=> MobileData.protection-pending;
        in-out property <bool> update-available <=> surface.update-available;
        in-out property <bool> update-downloading <=> surface.update-downloading;
        in-out property <string> update-status <=> surface.update-status;
        in-out property <float> update-progress <=> surface.update-progress;
        out property <length> update-height: surface.update-banner-height;
        in-out property <int> page <=> MobileView.page;
        out property <[length]> close-target <=> surface.notice-close-target;
        in-out property <int> detail <=> MobileView.detail;
        in-out property <string> claude-section <=> MobileView.claude-section;
        in-out property <[ReportItem]> reports <=> MobileData.claude-results;
        in-out property <string> draft <=> MobileView.profile-name;
        public function notify(message: string) { MobileView.notify(message); }
        surface := MobileFrame {
            width: parent.width; height: parent.height;
            primary-pages: [0, 1, 2, 10, 9];
            sidebar-pages: [0, 1, 2, 3, 4, 5, 6, 7, 8];
            sidebar-footer-pages: [9];
        }
    }

    export component MobileInputProbe inherits Window {
        preferred-width: 320px; preferred-height: 160px;
        in-out property <string> text <=> field.text;
        out property <bool> placeholder: field.placeholder-visible;
        out property <image> test-icon: @image-url("../../../../crates/client-ui/ui/icons/proxies.svg");
        public function focus-field() { field.focus(); }
        field := MField {
            x: 0px; y: 0px; width: parent.width;
            placeholder: "Mobile placeholder";
        }
    }

    export component LockedPageProbe inherits Window {
        preferred-width: 300px; preferred-height: 240px;
        in property <bool> locked;
        out property <int> clicks;
        out property <length> scroll-y <=> list.content-y;
        PageSurface {
            locked: root.locked;
            list := ListView {
                width: parent.width; height: parent.height;
                for index in 10: Rectangle {
                    height: 80px;
                    TouchArea { clicked => { root.clicks += 1; } }
                }
            }
        }
    }

    export component MobileListProbe inherits Window {
        preferred-width: 300px; preferred-height: 240px;
        in property <[float]> rows;
        out property <length> extent <=> list.content-height;
        out property <length> horizontal-extent <=> list.content-width;
        out property <length> visible-width <=> list.visible-width;
        list := ListView {
            width: parent.width; height: parent.height;
            for row[index] in root.rows: Rectangle {
                height: row * 1px;
                background: index == 0 ? #ff0000 : index == 1 ? #00ff00 : #0000ff;
            }
        }
    }
    export component MobileDragProbe inherits Window {
        preferred-width: 300px; preferred-height: 240px;
        out property <bool> started;
        out property <int> delta: 99;
        ListView {
            width: parent.width; height: parent.height;
            for index in 10: Rectangle {
                height: 80px;
                MDragHandle {
                    // Outside a layout Slint centers fixed-size items by default.
                    x: 0px; y: 0px;
                    row-height: 80px;
                    started => { root.started = true; }
                    dropped(delta) => { root.delta = delta; }
                }
            }
        }
    }
    export component ReorderScrollProbe inherits Window {
        preferred-width: 300px; preferred-height: 240px;
        in property <string> context: "initial";
        in property <bool> reorder-enabled: true;
        in property <length> header-height;
        in property <duration> hold-duration: 550ms;
        in-out property <length> scroll-y <=> list.content-y;
        out property <bool> dragging <=> gesture.reordering;
        out property <int> preview-index <=> gesture.drag-index;
        out property <length> preview-y <=> preview.preview-y;
        out property <int> source: -1;
        out property <int> target: -1;
        out property <int> drop-count;
        // The actual list uses recycled rows; the gesture lives beside it.
        list := ListView {
            width: root.width; height: root.height;
            for index in 41: Rectangle {
                height: index == 0 ? root.header-height : 80px;
                background: index == 1 ? #ff0000 : #e8edf4;
                opacity: gesture.reordering && index == gesture.drag-index + 1 ? 0.25 : 1;
            }
        }
        preview := ListReorderPreview {
            x: 0px; y: 0px; width: root.width; height: list.visible-height;
            active: gesture.reordering; row-y: gesture.drag-y; row-height: 80px;
            Rectangle { x: 0px; y: 0px; width: parent.width; height: 80px; background: #ff0000; }
        }
        gesture := ListReorderGesture {
            x: 0px; y: 0px; height: list.visible-height;
            enabled: root.reorder-enabled;
            hold-duration: root.hold-duration;
            context: root.context; row-count: 40; row-height: 80px;
            header-height: root.header-height;
            scroll-content-height: list.content-height; scroll-y <=> list.content-y;
            started(index) => { root.source = index; }
            targeted(index) => { root.target = index; }
            dropped(source, target) => { root.source = source; root.target = target; root.drop-count += 1; }
        }
    }
    export component HeaderSearchProbe inherits Window {
        preferred-width: 300px; preferred-height: 600px;
        in property <[float]> rows;
        in property <length> available-height: 600px;
        in-out property <string> query;
        in-out property <length> scroll-y <=> list.content-y;
        out property <length> header-visible-height <=> header.height;
        Rectangle {
            x: 0px; y: 0px; width: parent.width; height: root.available-height; clip: true;
            list := ListView {
                width: parent.width; height: parent.height;
                for index in root.rows.length + 1: Rectangle {
                    height: index == 0 ? header.header-height : root.rows[index - 1] * 1px;
                    background: index == 0 ? transparent : #e8edf4;
                }
            }
            header := ListHeader {
                x: 0px; y: 0px; width: list.visible-width;
                list-height: list.visible-height; list-content-height: list.content-height; content-y <=> list.content-y;
                MField { text <=> root.query; }
            }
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
    // Scroll gestures defer pointer forwarding; process each virtual event-loop
    // tick so forwarded presses and timer bindings precede their deadlines.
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
fn network_toolbox_keeps_menu_input_cancel_and_export_reachable() {
    let (adapter, clock) = headless(393, 852);
    let probe = NetworkToolboxProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let weak = probe.as_weak();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, subject, _| {
            recorded.borrow_mut().push((intent, subject.to_string()));
            if intent == MobileIntent::NetworkTool {
                weak.upgrade().unwrap().set_tool(subject.parse().unwrap());
            }
        });
    probe.show().unwrap();
    let render = || {
        advance(&clock, Duration::from_millis(300));
        let size = probe.window().size();
        frame(&adapter, size.width as usize, size.height as usize);
        targets.borrow_mut().clear();
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, size.width as usize, size.height as usize);
    };
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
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
            probe.window().dispatch_event(event);
        }
        advance(&clock, Duration::from_millis(50));
    };
    for (width, height, scale) in [
        (360, 640, 1.3),
        (393, 852, 1.),
        (800, 1280, 1.),
        (1280, 800, 1.),
    ] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        probe.set_opened(false);
        probe.set_protected(true);
        probe.set_busy(false);
        probe.set_results(
            Rc::new(slint::VecModel::from(vec![NetworkResultItem {
                kind: 3,
                label: "结果".into(),
                value: "示例".into(),
                ..Default::default()
            }]))
            .into(),
        );
        render();
        {
            let bounds = targets.borrow();
            let first = &bounds["network-tool:0"];
            let second = &bounds["network-tool:1"];
            let last = &bounds["network-tool:12"];
            assert!(first[3] >= 48.);
            assert_eq!(first[0], second[0]);
            assert_eq!(first[2], last[2]);
            assert!(bounds["network-group:target"][1] < first[1]);
            assert!(bounds["network-group:link"][1] > bounds["network-tool:10"][1]);
        }
        click("network-tool:1");
        assert!(probe.get_opened());
        assert_eq!(probe.get_tool(), 1);
        render();
        let bounds = targets.borrow();
        let input = &bounds["network-target"];
        let action = &bounds["network-run"];
        assert!(input[2] >= 48. && input[0] + input[2] <= action[0]);
        assert!(action[2] >= 48. && action[3] >= 48.);
        assert!(action[0] + action[2] <= width as f32 + 1.);
        assert!(action[1] + action[3] <= height as f32 + 1.);
        drop(bounds);
        click("network-run");
        assert_eq!(events.borrow().last().unwrap().0, MobileIntent::Probe);
        probe.set_busy(true);
        render();
        click("network-run");
        assert_eq!(events.borrow().last().unwrap().0, MobileIntent::ProbeCancel);
        click("network-export");
        assert_eq!(
            events.borrow().last().unwrap().0,
            MobileIntent::ExportDiagnostics
        );
        if width < 700 {
            click("network-menu-back");
            assert!(!probe.get_opened());
            assert_eq!(events.borrow().last().unwrap().0, MobileIntent::ProbeCancel);
        }
        render();
        probe.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(40., height as f32 / 2.),
            delta_x: 0.,
            delta_y: -2000.,
        });
        render();
        let last = targets.borrow()["network-tool:12"].clone();
        assert!(last[1] >= 0. && last[1] + last[3] <= height as f32 + 1.);
        click("network-tool:12");
        assert!(probe.get_opened());
        assert_eq!(probe.get_tool(), 12);
        probe.set_busy(false);
        for tool in [4, 10, 11] {
            probe.set_tool(tool);
            render();
            let bounds = targets.borrow();
            assert!(bounds.contains_key("network-target"));
            let viewport = &bounds["network-detail-viewport"];
            assert!(
                (viewport[0] + viewport[2] - width as f32).abs() < 2.,
                "{width}x{height}: {viewport:?}"
            );
            if width < 700 {
                assert!((viewport[2] - width as f32).abs() < 2.);
            }
            drop(bounds);
            click("network-run");
            assert_eq!(events.borrow().last().unwrap().0, MobileIntent::Probe);
        }
        probe.set_tool(9);
        render();
        {
            let bounds = targets.borrow();
            let seconds = &bounds["field:network-param:2"];
            let bytes = &bounds["field:network-param:3"];
            for field in [seconds, bytes] {
                assert!(field[0] >= 0. && field[0] + field[2] <= width as f32 + 1.);
                assert!(field[2] >= 100. && field[3] >= 48.);
            }
        }
        probe.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(width as f32 - 30., height as f32 / 2.),
            delta_x: 0.,
            delta_y: -2000.,
        });
        render();
        let export = targets.borrow()["network-export"].clone();
        assert!(export[1] >= 0. && export[1] + export[3] <= height as f32 + 1.);
        click("network-export");
        assert_eq!(
            events.borrow().last().unwrap().0,
            MobileIntent::ExportDiagnostics
        );
    }
    probe.hide().unwrap();
}

#[test]
fn mobile_connections_cancel_close_when_a_refresh_replaces_the_pressed_row() {
    use i_slint_core::{
        accessibility::{AccessibilityAction, AccessibleStringProperty, accessible_descendents},
        input::TouchPhase,
        items::ItemRc,
        lengths::LogicalPoint,
        platform::InternalEvent,
        window::WindowInner,
    };

    fn close_accessibility_item(item: &ItemRc, position: LogicalPoint) -> Option<ItemRc> {
        accessible_descendents(item).find_map(|child| {
            let origin = child.map_to_window(LogicalPoint::zero());
            let bounds = i_slint_core::lengths::LogicalRect::new(origin, child.geometry().size);
            if bounds.contains(position)
                && child
                    .accessible_string_property(AccessibleStringProperty::Label)
                    .is_some_and(|label| label == "关闭连接")
            {
                Some(child)
            } else {
                close_accessibility_item(&child, position)
            }
        })
    }

    let (adapter, clock) = headless(393, 852);
    let probe = MobileConnectionsProbe::new().unwrap();
    let original: Vec<_> = (0..12)
        .map(|index| ConnectionItem {
            id: index.to_string().into(),
            host: format!("host-{index}.example:443").into(),
            ..Default::default()
        })
        .collect();
    let connections = Rc::new(slint::VecModel::from(original.clone()));
    probe.set_connections(connections.clone().into());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let observed = targets.clone();
    let geometry = probe.global::<UiGeometry>();
    geometry.on_measured(move |key, bounds| {
        observed
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    geometry.set_enabled(true);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let observed = requests.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, id, _| observed.borrow_mut().push((intent, id.to_string())));
    probe.show().unwrap();
    let render = || {
        advance(&clock, Duration::ZERO);
        frame(&adapter, 393, 852);
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision() + 1);
        advance(&clock, Duration::ZERO);
    };
    let touch = |position, phase| {
        probe
            .window()
            .dispatch_event(WindowEvent::internal(InternalEvent::Touch {
                id: 1,
                position,
                phase,
                event_time: None,
                history: Default::default(),
            }));
    };
    let close_position = |id: &str| {
        let measured = targets.borrow();
        let bounds = &measured[&format!("connection-close:{id}")];
        LogicalPoint::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.)
    };

    for (change_after_ms, release_after_ms, shrink) in [
        (30, 0, false),
        (30, 250, false),
        (150, 250, false),
        (30, 0, true),
        (30, 250, true),
        (150, 250, true),
    ] {
        connections.set_vec(original.clone());
        probe.set_page_index(2);
        render();
        advance(&clock, Duration::from_millis(300));
        let position = close_position("0");
        touch(position, TouchPhase::Started);
        advance(&clock, Duration::from_millis(change_after_ms));

        connections.set_row_data(0, original[1].clone());
        if shrink {
            while connections.row_count() > 1 {
                connections.remove(connections.row_count() - 1);
            }
            probe.set_page_index(1);
        } else {
            connections.set_row_data(1, original[0].clone());
        }
        render();
        assert_eq!(close_position("1"), position);
        advance(&clock, Duration::from_millis(release_after_ms));
        touch(position, TouchPhase::Ended);
        assert!(
            requests.borrow().is_empty(),
            "refresh after {change_after_ms} ms, release {release_after_ms} ms later (shrink={shrink}): {:?}",
            requests.borrow()
        );

        advance(&clock, Duration::from_millis(300));
        touch(position, TouchPhase::Started);
        touch(position, TouchPhase::Ended);
        assert_eq!(
            requests.borrow_mut().drain(..).collect::<Vec<_>>(),
            [(MobileIntent::CloseConnection, "1".to_owned())]
        );
    }

    let position = close_position("1");
    for click in 0..3 {
        touch(position, TouchPhase::Started);
        for sample in 0..5 {
            advance(&clock, Duration::from_millis(30));
            let mut same_connection = connections.row_data(0).unwrap();
            same_connection.down = format!("{} B/s", click * 5 + sample).into();
            connections.set_row_data(0, same_connection);
            render();
        }
        touch(position, TouchPhase::Ended);
        assert_eq!(
            requests.borrow_mut().drain(..).collect::<Vec<_>>(),
            [(MobileIntent::CloseConnection, "1".to_owned())]
        );
    }

    let press_return = || {
        let text = slint::platform::Key::Return;
        probe
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        probe
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    };
    let item_tree = ItemRc::new_root(WindowInner::from_pub(probe.window()).component());
    let accessible =
        close_accessibility_item(&item_tree, position).expect("accessible close button");
    press_return();
    accessible.accessible_action(&AccessibilityAction::Default);
    assert_eq!(
        requests.borrow_mut().drain(..).collect::<Vec<_>>(),
        [
            (MobileIntent::CloseConnection, "1".to_owned()),
            (MobileIntent::CloseConnection, "1".to_owned()),
        ]
    );

    let mut updated = connections.row_data(0).unwrap();
    updated.down = "256 B/s".into();
    connections.set_row_data(0, updated);
    render();
    press_return();
    accessible.accessible_action(&AccessibilityAction::Default);
    assert_eq!(
        requests.borrow_mut().drain(..).collect::<Vec<_>>(),
        [
            (MobileIntent::CloseConnection, "1".to_owned()),
            (MobileIntent::CloseConnection, "1".to_owned()),
        ],
        "a speed refresh for the same connection must retain keyboard and accessibility actions"
    );

    connections.set_row_data(0, original[0].clone());
    render();
    advance(&clock, Duration::from_millis(300));
    assert_eq!(close_position("0"), position);
    press_return();
    accessible.accessible_action(&AccessibilityAction::Default);
    assert!(
        requests.borrow().is_empty(),
        "focus and accessibility from before a row replacement must not close the new connection"
    );

    touch(position, TouchPhase::Started);
    touch(position, TouchPhase::Ended);
    let current = close_accessibility_item(&item_tree, position).expect("replacement close button");
    press_return();
    current.accessible_action(&AccessibilityAction::Default);
    assert_eq!(
        requests.borrow_mut().drain(..).collect::<Vec<_>>(),
        [
            (MobileIntent::CloseConnection, "0".to_owned()),
            (MobileIntent::CloseConnection, "0".to_owned()),
            (MobileIntent::CloseConnection, "0".to_owned()),
        ]
    );
    probe.set_protected(true);
    render();
    press_return();
    current.accessible_action(&AccessibilityAction::Default);
    assert!(requests.borrow().is_empty());
    probe.set_protected(false);

    connections.set_vec(original.clone());
    render();
    advance(&clock, Duration::from_millis(300));
    let position = close_position("2");
    touch(position, TouchPhase::Started);
    advance(&clock, Duration::from_millis(30));
    connections.set_vec(Vec::new());
    render();
    advance(&clock, Duration::from_millis(150));
    connections.set_vec(vec![
        original[0].clone(),
        original[1].clone(),
        original[3].clone(),
    ]);
    render();
    advance(&clock, Duration::from_millis(300));
    assert_eq!(close_position("3"), position);
    touch(position, TouchPhase::Ended);
    assert!(
        requests.borrow().is_empty(),
        "a delayed tap must not be replayed onto a new row after the list emptied"
    );
    let first_position = close_position("0");
    touch(first_position, TouchPhase::Started);
    touch(first_position, TouchPhase::Ended);
    assert_eq!(
        requests.borrow().as_slice(),
        &[(MobileIntent::CloseConnection, "0".to_owned())]
    );
    probe.hide().unwrap();
}

#[test]
fn mobile_connections_keep_actions_reachable_and_scroll_with_long_names() {
    let (adapter, clock) = headless(393, 852);
    let probe = MobileConnectionsProbe::new().unwrap();
    let connections = Rc::new(slint::VecModel::from(
        (0..12)
            .map(|index| ConnectionItem {
                id: index.to_string().into(),
                host: "very-long-service-name.api.github.example.com:443".into(),
                detail: "TCP · 10:31:20".into(),
                route: "Proxy → Very long subscription and node name".into(),
                rule: "DOMAIN-SUFFIX very-long-service-name.example.com".into(),
                down: "128.9 MiB/s".into(),
                up: "128.9 KiB/s".into(),
                download: "123.4 GiB".into(),
                upload: "123.4 MiB".into(),
            })
            .collect::<Vec<_>>(),
    ));
    probe.set_connections(connections.clone().into());
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, subject, _| {
            recorded.borrow_mut().push((intent, subject.to_string()));
        });
    probe.show().unwrap();
    let render = || {
        let size = probe.window().size();
        frame(&adapter, size.width as usize, size.height as usize);
        advance(&clock, Duration::from_millis(300));
        targets.borrow_mut().clear();
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        advance(&clock, Duration::ZERO);
        frame(&adapter, size.width as usize, size.height as usize);
    };
    for (width, height, text_scale) in [(393, 852, 1.), (360, 640, 1.3), (1280, 800, 1.)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(text_scale);
        probe.set_query(format!("viewport-{width}").into());
        probe.set_detail(0);
        render();
        let bounds = |key: &str| targets.borrow()[key].clone();
        let panel = bounds("connections-card");
        let list = bounds("connections-list");
        assert!(panel[0] >= 0. && panel[0] + panel[2] <= width as f32 + 1.);
        assert!(list[0] > panel[0] && list[0] + list[2] < panel[0] + panel[2]);
        let first = bounds("connection-row:0");
        let name = bounds("connection-name:0");
        let close = bounds("connection-close:0");
        let sort = bounds("connections-sort");
        let close_all = bounds("connections-close-all");
        assert!(first[1] >= panel[1]);
        assert!(close[2] >= 48. && close[3] >= 48.);
        assert!(name[2] > 0. && name[0] + name[2] <= close[0]);
        for control in [close.clone(), sort, close_all] {
            assert!(control[0] >= panel[0]);
            assert!(control[0] + control[2] <= panel[0] + panel[2] + 1.);
            assert!(control[1] + control[3] <= first[1] + first[3] + 1.);
        }
        let click = |target: &[f32]| {
            let position =
                LogicalPosition::new(target[0] + target[2] / 2., target[1] + target[3] / 2.);
            probe.window().dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
            advance(&clock, Duration::from_millis(50));
            probe.window().dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
            render();
        };
        events.borrow_mut().clear();
        click(&close);
        assert_eq!(
            &*events.borrow(),
            &[(MobileIntent::CloseConnection, "0".to_owned())],
            "close on the settled {width} × {height} layout"
        );
        assert_eq!(probe.get_detail(), 0);
        probe.set_protected(true);
        events.borrow_mut().clear();
        click(&close);
        assert!(events.borrow().is_empty());
        probe.set_protected(false);
        click(&name);
        assert_eq!(probe.get_detail(), 5);
        assert_eq!(
            &*events.borrow(),
            &[(MobileIntent::ConnectionDetail, "0".to_owned())]
        );
        probe.set_detail(0);
        render();
        let start = LogicalPosition::new(list[0] + list[2] / 2., list[1] + list[3] * 0.75);
        let touch = |position: LogicalPosition, phase: i_slint_core::input::TouchPhase| {
            probe.window().dispatch_event(WindowEvent::internal(
                i_slint_core::platform::InternalEvent::Touch {
                    id: 0,
                    position: i_slint_core::lengths::LogicalPoint::new(position.x, position.y),
                    phase,
                    event_time: None,
                    history: Default::default(),
                },
            ));
        };
        touch(start, i_slint_core::input::TouchPhase::Started);
        for step in 1..=6 {
            advance(&clock, Duration::from_millis(16));
            touch(
                LogicalPosition::new(start.x, start.y - step as f32 * 24.),
                i_slint_core::input::TouchPhase::Moved,
            );
            frame(&adapter, width as usize, height as usize);
        }
        touch(
            LogicalPosition::new(start.x, start.y - 144.),
            i_slint_core::input::TouchPhase::Ended,
        );
        render();
        let first_after_drag = targets.borrow().get("connection-row:0").map(|row| row[1]);
        assert!(
            first_after_drag.is_none_or(|top| top < first[1] - 12.),
            "connection rows must scroll under a drag gesture at {width}x{height}"
        );
        assert_eq!(probe.get_detail(), 0);
        for _ in 0..8 {
            probe.window().dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(list[0] + list[2] / 2., list[1] + list[3] / 2.),
                delta_x: 0.,
                delta_y: -(height as f32),
            });
            render();
        }
        let last = bounds("connection-row:11");
        assert!(last[1] >= list[1] - 1.);
        assert!(last[1] + last[3] <= list[1] + list[3] + 1.);
    }
    connections.set_vec(Vec::new());
    probe.set_query("no-matching-connections".into());
    render();
    let search = targets.borrow()["connections-search"].clone();
    assert!(search[2] > 0. && search[3] >= 48.);
    assert!(!targets.borrow().contains_key("connection-row:0"));
    probe.hide().unwrap();
}

#[test]
fn report_sections_share_one_panel_without_gaps_from_hidden_rows() {
    let (adapter, clock) = headless(393, 852);
    let probe = MobileNoticeProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.set_page(8);
    let tones = [0, 1, 3, 2, 3, 1];
    let sections = ["a", "a", "b", "a", "b", "c"];
    probe.set_reports(
        Rc::new(slint::VecModel::from(
            tones
                .iter()
                .zip(sections)
                .map(|(tone, section)| ReportItem {
                    id: section.into(),
                    title: "检测项目".into(),
                    value: "2001:db8:1234:5678:abcd:ef01:2345:6789".into(),
                    country: "香港".into(),
                    flag: "🇨🇳".into(),
                    flagged: true,
                    detail: "说明：检测结果的说明按可用宽度换行。".into(),
                    source: "固定测试来源".into(),
                    delay: "218 ms".into(),
                    delay_tone: 1,
                    tone: *tone,
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        ))
        .into(),
    );
    probe.show().unwrap();
    for (width, height) in [(393, 852), (800, 1280), (1280, 800)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        for section in ["a", "b", "c"] {
            targets.borrow_mut().clear();
            probe.set_claude_section(section.into());
            probe.set_detail(1);
            advance(&clock, Duration::from_millis(300));
            frame(&adapter, width as usize, height as usize);
            let geometry = probe.global::<UiGeometry>();
            geometry.set_revision(geometry.get_revision().wrapping_add(1));
            advance(&clock, Duration::ZERO);
            frame(&adapter, width as usize, height as usize);
            let measured = targets.borrow();
            let panel = &measured["claude-report"];
            let mut previous_bottom: Option<f32> = None;
            for (index, item_tone) in tones.iter().enumerate() {
                let bounds = &measured[&format!("claude-result:{index}")];
                if *item_tone == 0 || sections[index] != section {
                    assert!(bounds[3] < 1., "filtered records must occupy no space");
                    continue;
                }
                assert!(bounds[2] > if width > 1000 { 800. } else { 250. });
                assert!(bounds[3] > 0.);
                assert!((bounds[0] - panel[0]).abs() < 1.);
                assert!((bounds[2] - panel[2]).abs() < 1.);
                if let Some(bottom) = previous_bottom {
                    assert!(
                        (bounds[1] - bottom).abs() < 1.,
                        "visible rows must remain adjacent inside the single panel"
                    );
                } else {
                    assert!((bounds[1] - panel[1]).abs() < 1.);
                }
                previous_bottom = Some(bounds[1] + bounds[3]);
            }
            assert!(
                (previous_bottom.unwrap() - panel[1] - panel[3]).abs() < 1.,
                "the panel must end with the last visible row"
            );
        }
    }
    targets.borrow_mut().clear();
    probe.set_reports(Default::default());
    advance(&clock, Duration::from_millis(300));
    frame(&adapter, 1280, 800);
    let geometry = probe.global::<UiGeometry>();
    geometry.set_revision(geometry.get_revision().wrapping_add(1));
    advance(&clock, Duration::ZERO);
    frame(&adapter, 1280, 800);
    assert!(
        targets.borrow()["claude-report"][3] < 1.,
        "clearing results must not leave an empty report card"
    );
    probe.hide().unwrap();
}

#[test]
fn android_ip_report_stacks_cards_at_their_own_height() {
    let (adapter, clock) = headless(1280, 800);
    let probe = AndroidPreview::new().unwrap();
    probe.set_preview_page(7);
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
    for (width, height, scale, columns) in [(1280, 800, 1., 2), (360, 640, 1.5, 1)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        advance(&clock, Duration::from_millis(300));
        frame(&adapter, width as usize, height as usize);
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, width as usize, height as usize);
        let bounds = targets.borrow();
        let cards = ["AI", "全球", "日本", "香港", "欧洲", "台湾", "美国"]
            .map(|id| &bounds[&format!("ip-category:{id}")]);
        for (index, card) in cards.iter().enumerate().skip(columns) {
            let above = cards[index - columns];
            assert!((card[0] - above[0]).abs() < 1.);
            assert!((card[1] - above[1] - above[3] - 12.).abs() < 1.);
        }
        if columns == 2 {
            assert!((cards[0][1] - cards[1][1]).abs() < 1.);
            assert!(cards[2][1] > cards[3][1]);
        }
    }
    probe.hide().unwrap();
}

#[test]
fn android_report_card_opens_its_section() {
    let (adapter, clock) = headless(393, 1800);
    let probe = AndroidPreview::new().unwrap();
    probe.set_preview_page(8);
    probe.set_preview_dark(true);
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.show().unwrap();
    advance(&clock, Duration::from_millis(300));
    let pixels = frame(&adapter, 393, 1800);
    let save = |path: std::ffi::OsString, pixels: &[slint::Rgb8Pixel]| {
        let mut bytes = b"P6\n393 1800\n255\n".to_vec();
        for pixel in pixels {
            bytes.extend_from_slice(&[pixel.r, pixel.g, pixel.b]);
        }
        std::fs::write(path, bytes).unwrap();
    };
    if let Some(path) = std::env::var_os("COR_CLAUDE_MOBILE_PREVIEW") {
        save(path, &pixels);
    }
    let bounds = targets.borrow()["claude-block:实时保护与异常拦截"].clone();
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
        probe.window().dispatch_event(event);
    }
    advance(&clock, Duration::from_millis(300));
    let pixels = frame(&adapter, 393, 1800);
    assert_eq!(probe.get_preview_detail(), 1);
    assert!(targets.borrow()["claude-result:5"][3] > 0.);
    assert!(targets.borrow()["claude-result:7"][3] < 1.);
    if let Some(path) = std::env::var_os("COR_CLAUDE_MOBILE_DETAIL_PREVIEW") {
        save(path, &pixels);
    }
    probe
        .global::<MobileView>()
        .set_claude_section("出口与 IP 属性".into());
    advance(&clock, Duration::from_millis(300));
    frame(&adapter, 393, 1800);
    let original_height = targets.borrow()["claude-result:10"][3];
    let bounds = targets.borrow()["claude-result-detail:10"].clone();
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
        probe.window().dispatch_event(event);
    }
    advance(&clock, Duration::from_millis(300));
    let pixels = frame(&adapter, 393, 1800);
    assert!(targets.borrow()["claude-result:10"][3] > original_height + 30.);
    if let Some(path) = std::env::var_os("COR_CLAUDE_IP_DETAIL_PREVIEW") {
        save(path, &pixels);
    }
    if let Some(path) = std::env::var_os("COR_IP_MOBILE_PREVIEW") {
        probe.set_preview_detail(0);
        probe.set_preview_page(7);
        advance(&clock, Duration::from_millis(300));
        save(path, &frame(&adapter, 393, 1800));
    }
    if let Some(path) = std::env::var_os("COR_IP_MOBILE_DETAIL_PREVIEW") {
        probe.set_preview_page(7);
        probe.global::<MobileView>().set_category("AI".into());
        probe.set_preview_detail(6);
        advance(&clock, Duration::from_millis(300));
        save(path, &frame(&adapter, 393, 1800));
    }
    probe.hide().unwrap();
}

#[test]
fn mobile_list_stacks_rows_and_keeps_sparse_content_at_the_top() {
    let (adapter, _clock) = headless(300, 240);
    let probe = MobileListProbe::new().unwrap();
    let rows = Rc::new(slint::VecModel::from(vec![48.; 20]));
    probe.set_rows(rows.clone().into());
    probe.show().unwrap();

    let pixels = frame(&adapter, 300, 240);
    assert_eq!(probe.get_horizontal_extent(), probe.get_visible_width());
    assert!(
        probe.get_extent() >= 20. * 48.,
        "all rows must contribute to the scrollable content extent"
    );
    assert_eq!(pixels[10 * 300 + 10], slint::Rgb8Pixel::new(255, 0, 0));
    assert_eq!(pixels[58 * 300 + 10], slint::Rgb8Pixel::new(0, 255, 0));
    assert_eq!(pixels[106 * 300 + 10], slint::Rgb8Pixel::new(0, 0, 255));

    rows.set_vec(vec![48.]);
    let pixels = frame(&adapter, 300, 240);
    assert_eq!(pixels[10 * 300 + 10], slint::Rgb8Pixel::new(255, 0, 0));
    assert!(
        probe.get_extent() < 100.,
        "removed rows must release their scroll extent"
    );

    adapter.set_size(slint::PhysicalSize::new(900, 240));
    assert_eq!(probe.window().size(), slint::PhysicalSize::new(900, 240));
    rows.set_vec(vec![40., 64., 80.]);
    let pixels = frame(&adapter, 900, 240);
    assert_eq!(probe.get_horizontal_extent(), probe.get_visible_width());
    assert_eq!(pixels[5 * 900 + 700], slint::Rgb8Pixel::new(255, 0, 0));
    assert_eq!(pixels[50 * 900 + 700], slint::Rgb8Pixel::new(0, 255, 0));
    assert_eq!(pixels[110 * 900 + 700], slint::Rgb8Pixel::new(0, 0, 255));
    probe.hide().unwrap();
    drop(probe);
}

#[test]
fn mobile_rule_rows_keep_actions_aligned_for_all_sources_and_sizes() {
    let (adapter, clock) = headless(393, 400);
    let probe = MobileRuleRowsProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let requests = Rc::new(RefCell::new(Vec::new()));
    let captured = requests.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, first, second| {
            captured.borrow_mut().push((intent, first, second));
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.show().unwrap();
    for (width, scale) in [(360, 1.), (393, 1.), (800, 1.), (360, 1.3)] {
        adapter.set_size(slint::PhysicalSize::new(width, 400));
        probe.set_text_scale(scale);
        advance(&clock, Duration::from_millis(300));
        targets.borrow_mut().clear();
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, width as usize, 400);
        advance(&clock, Duration::ZERO);
        assert!(
            (probe.get_viewport_width() - width as f32).abs() < 1.,
            "rule probe width {} does not match requested width {width}",
            probe.get_viewport_width()
        );
        let heights = [
            probe.get_custom_height(),
            probe.get_subscription_height(),
            probe.get_shortcut_height(),
        ];
        assert!(heights[0] >= 48.);
        assert!((heights[0] - heights[1]).abs() < 1.);
        assert!((heights[0] - heights[2]).abs() < 1.);
        for id in ["custom", "subscription", "shortcut"] {
            let targets = targets.borrow();
            let toggle = &targets[&format!("rule-switch:{id}")];
            let detail = &targets[&format!("rule-detail:{id}")];
            for target in [toggle, detail] {
                assert!(
                    target[2] >= 48. && target[3] >= 48.,
                    "{id} target is too small at width {width}, scale {scale}: {target:?}"
                );
                assert!(
                    target[0] >= 0. && target[0] + target[2] <= width as f32 + 1.,
                    "{id} target is outside width {width}, scale {scale}: {target:?}"
                );
            }
            assert!(detail[0] + detail[2] <= toggle[0] + 1.);
        }
    }
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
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
            probe.window().dispatch_event(event);
        }
        advance(&clock, Duration::from_millis(50));
    };
    click("rule-switch:custom");
    assert_eq!(requests.borrow().len(), 1);
    assert_eq!(requests.borrow()[0].0, MobileIntent::RuleEnable);
    assert_eq!(requests.borrow()[0].1.as_str(), "custom");
    click("rule-switch:subscription");
    assert_eq!(requests.borrow().len(), 1);
    assert_eq!(probe.get_detail(), 0);
    click("rule-detail:shortcut");
    assert_eq!(probe.get_detail(), 15);
    assert_eq!(probe.get_selected_id().as_str(), "shortcut");
    for (protected, pending) in [(true, false), (false, true), (true, true)] {
        probe.set_detail(0);
        probe.set_protected(protected);
        probe.set_protection_pending(pending);
        frame(&adapter, 360, 400);
        click("rule-switch:custom");
        click("rule-detail:shortcut");
        assert_eq!(requests.borrow().len(), 1);
        assert_eq!(probe.get_detail(), 15);
        assert_eq!(probe.get_selected_id().as_str(), "shortcut");
    }
    probe.hide().unwrap();
}

#[test]
fn mobile_connection_details_gate_rows_and_actions_by_id_request_and_status() {
    let (adapter, clock) = headless(320, 640);
    let probe = AndroidPreview::new().unwrap();
    probe.set_preview_page(3);
    let view = probe.global::<MobileView>();
    let data = probe.global::<MobileData>();
    let fixture = data.get_connection_detail();
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let observed = targets.clone();
    let geometry = probe.global::<UiGeometry>();
    geometry.on_measured(move |key, bounds| {
        observed
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    geometry.set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let dismissals = Rc::new(RefCell::new(Vec::new()));
    let dismissed = dismissals.clone();
    probe
        .global::<MobileActions>()
        .on_dismiss_connection_detail(move |id, request| {
            dismissed.borrow_mut().push((id.to_string(), request));
        });
    probe
        .global::<MobileActions>()
        .on_request(move |intent, subject, value| {
            recorded
                .borrow_mut()
                .push((intent, subject.to_string(), value.to_string()));
        });
    probe.show().unwrap();
    let render = || {
        let size = probe.window().size();
        advance(&clock, Duration::from_millis(100));
        frame(&adapter, size.width as usize, size.height as usize);
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        advance(&clock, Duration::ZERO);
        frame(&adapter, size.width as usize, size.height as usize);
        advance(&clock, Duration::ZERO);
    };
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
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
            probe.window().dispatch_event(event);
            advance(&clock, Duration::from_millis(50));
        }
    };
    let copy = "connection-detail-copy";
    let disconnect = "connection-detail-disconnect";
    let back = "connection-detail-back";
    let check_status = |expected| {
        render();
        for status in ["rows", "loading", "ended", "unavailable"] {
            assert_eq!(
                targets
                    .borrow()
                    .contains_key(&format!("connection-detail-{status}")),
                status == expected,
                "expected {expected}, checked {status}"
            );
        }
    };
    let rows = |id: &str, label: &str| -> slint::ModelRc<DetailItem> {
        Rc::new(slint::VecModel::from(vec![
            DetailItem {
                label: "Destination".into(),
                value: "long-service-name.example.com:443".into(),
            },
            DetailItem {
                label: label.into(),
                value: id.into(),
            },
        ]))
        .into()
    };
    let publish = |id: &str, request, status| {
        data.set_connection_detail(ConnectionDetailSnapshot {
            id: id.into(),
            request,
            status,
            rows: rows(id, "Connection ID"),
        });
    };

    for (width, height, scale) in [(320, 640, 1.3), (800, 1000, 1.), (1280, 800, 1.)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        data.set_connection_detail(fixture.clone());
        view.set_selected_id("1".into());
        view.set_connection_detail_request(1);
        probe.set_preview_detail(5);
        check_status("rows");
        dismissals.borrow_mut().clear();
        click(back);
        assert_eq!(probe.get_preview_detail(), 0);
        assert_eq!(*dismissals.borrow(), [("1".to_owned(), 1)]);
        assert!(view.get_selected_id().is_empty());
        assert_eq!(data.get_connection_detail().rows.row_count(), 0);
        render();
        events.borrow_mut().clear();
        click("connection-name:2");
        assert_eq!(probe.get_preview_detail(), 5);
        let request = view.get_connection_detail_request();
        assert_eq!(request, fixture.request + 1);
        assert_eq!(
            events.borrow().as_slice(),
            &[(
                MobileIntent::ConnectionDetail,
                "2".to_owned(),
                request.to_string()
            )]
        );
        events.borrow_mut().clear();
        data.set_connection_details(rows("2", "Connection ID"));
        publish("1", request, ConnectionDetailStatus::Available);
        check_status("unavailable");
        click(copy);
        click(disconnect);
        assert!(events.borrow().is_empty());

        publish("2", request - 1, ConnectionDetailStatus::Available);
        check_status("unavailable");
        publish("2", request, ConnectionDetailStatus::Loading);
        check_status("loading");
        click(copy);
        click(disconnect);
        assert!(events.borrow().is_empty());

        publish("2", request, ConnectionDetailStatus::Available);
        check_status("rows");
        let bounds = targets.borrow();
        for target in [copy, disconnect, back] {
            let area = &bounds[target];
            assert!(area[0] >= 0. && area[1] >= 0. && area[3] >= 48.);
            assert!(area[0] + area[2] <= width as f32 + 1.);
            assert!(area[1] + area[3] <= height as f32 + 1.);
        }
        drop(bounds);
        for (protected, pending, working) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
            (false, false, false),
        ] {
            data.set_protected(protected);
            data.set_protection_pending(pending);
            data.set_working(working);
            render();
            events.borrow_mut().clear();
            click(copy);
            click(disconnect);
            let mut expected = vec![(MobileIntent::Copy, "connection:2".to_owned(), String::new())];
            if !(protected || pending || working) {
                expected.push((MobileIntent::CloseConnection, "2".to_owned(), String::new()));
            }
            assert_eq!(*events.borrow(), expected);
            assert_eq!(probe.get_preview_detail(), 5);
        }

        events.borrow_mut().clear();
        for (status, label) in [
            (ConnectionDetailStatus::Ended, "ended"),
            (ConnectionDetailStatus::Unavailable, "unavailable"),
        ] {
            publish("2", request, status);
            check_status(label);
            click(copy);
            click(disconnect);
            assert!(events.borrow().is_empty());
        }
        publish("2", request, ConnectionDetailStatus::Available);
        check_status("rows");
        click(disconnect);
        data.set_working(true);
        render();
        dismissals.borrow_mut().clear();
        click(back);
        assert_eq!(probe.get_preview_detail(), 0);
        assert_eq!(*dismissals.borrow(), [("2".to_owned(), request)]);
        assert_eq!(
            *events.borrow(),
            [(MobileIntent::CloseConnection, "2".to_owned(), String::new())]
        );
        data.set_working(false);
        render();
        click("connection-name:2");
        assert_eq!(view.get_connection_detail_request(), request + 1);
        check_status("unavailable");
        click(back);
    }

    events.borrow_mut().clear();
    data.set_connection_detail_snapshots(false);
    view.set_selected_id("2".into());
    probe.set_preview_detail(5);
    data.set_working(true);
    data.set_connection_details(slint::ModelRc::default());
    check_status("unavailable");
    data.set_working(false);
    data.set_connection_details(rows("1", "连接 ID"));
    check_status("unavailable");
    assert!(!targets.borrow().contains_key(disconnect));
    click(copy);
    assert!(events.borrow().is_empty());
    data.set_connection_details(rows("2", "Connection ID"));
    check_status("rows");
    click(copy);
    assert_eq!(
        events.borrow().as_slice(),
        &[(MobileIntent::Copy, "connection:2".to_owned(), String::new())]
    );
    probe.hide().unwrap();
}

#[test]
fn mobile_connections_gate_close_all_on_core_and_protection_state() {
    let (adapter, clock) = headless(360, 640);
    let probe = MobileConnectionsProbe::new().unwrap();
    let data = probe.global::<MobileData>();
    probe.set_text_scale(1.3);
    let position = Rc::new(Cell::new(None));
    let observed = position.clone();
    let geometry = probe.global::<UiGeometry>();
    geometry.on_measured(move |key, bounds| {
        if key == "connections-close-all" {
            let bounds = bounds.iter().collect::<Vec<_>>();
            observed.set(Some(LogicalPosition::new(
                bounds[0] + bounds[2] / 2.,
                bounds[1] + bounds[3] / 2.,
            )));
        }
    });
    geometry.set_enabled(true);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let recorded = requests.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, _, _| recorded.borrow_mut().push(intent));
    probe.show().unwrap();
    advance(&clock, Duration::from_millis(300));
    frame(&adapter, 360, 640);
    let click = || {
        let position = position.get().expect("close all must be visible");
        probe.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        advance(&clock, Duration::from_millis(50));
        probe.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        advance(&clock, Duration::from_millis(50));
    };
    for (running, working, protected, pending) in [
        (false, false, false, false),
        (true, true, false, false),
        (true, false, true, false),
        (true, false, false, true),
    ] {
        data.set_core_running(running);
        data.set_working(working);
        data.set_protected(protected);
        data.set_protection_pending(pending);
        click();
        assert!(requests.borrow().is_empty());
    }
    data.set_protection_pending(false);
    click();
    assert_eq!(requests.borrow().as_slice(), &[MobileIntent::CloseAll]);
    probe.hide().unwrap();
}

#[test]
fn mobile_rules_keep_new_rule_available_when_shortcuts_are_unavailable() {
    let (adapter, clock) = headless(360, 640);
    let probe = AndroidPreview::new().unwrap();
    probe.set_preview_page(4);
    let data = probe.global::<MobileData>();
    data.set_rule_profile("默认直连".into());
    data.set_shortcut_available(Rc::new(slint::VecModel::from(vec![false; 5])).into());

    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let observed = targets.clone();
    let geometry = probe.global::<UiGeometry>();
    geometry.on_measured(move |key, bounds| {
        observed
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    geometry.set_enabled(true);
    let toggles = Rc::new(Cell::new(0));
    let recorded = toggles.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, _, _| {
            if intent == MobileIntent::RuleShortcut {
                recorded.set(recorded.get() + 1);
            }
        });
    probe.show().unwrap();
    let render = || {
        advance(&clock, Duration::from_millis(300));
        frame(&adapter, 360, 640);
    };
    render();
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
        let position = LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
        probe.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        advance(&clock, Duration::from_millis(50));
        probe.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        render();
    };
    click("rule-shortcuts-open");
    assert!(probe.get_preview_shortcuts());
    click("rule-shortcut:0");
    assert_eq!(toggles.get(), 0);
    click("rule-shortcuts-close");
    assert!(!probe.get_preview_shortcuts());
    click("preview-rule-add");
    assert_eq!(probe.get_preview_detail(), 2);
    probe.hide().unwrap();
}

#[test]
fn mobile_rule_editor_reselecting_a_mode_preserves_the_unsaved_rule() {
    let (adapter, clock) = headless(393, 852);
    let probe = AndroidPreview::new().unwrap();
    probe.set_preview_page(4);
    probe.set_preview_detail(2);
    let view = probe.global::<MobileView>();
    view.set_rule_kind("IP-CIDR".into());
    view.set_rule_payload("192.0.2.0/24".into());
    view.set_rule_policy("REJECT".into());
    view.set_rule_no_resolve(true);
    view.set_rule_raw("DOMAIN,original.example.com,DIRECT".into());
    view.set_draft_dirty(true);

    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let observed = targets.clone();
    let geometry = probe.global::<UiGeometry>();
    geometry.on_measured(move |key, bounds| {
        observed
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    geometry.set_enabled(true);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let captured = requests.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, raw, mode| {
            captured.borrow_mut().push((intent, raw, mode));
        });
    probe.show().unwrap();
    advance(&clock, Duration::from_millis(300));
    frame(&adapter, 393, 852);
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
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
            probe.window().dispatch_event(event);
        }
        advance(&clock, Duration::from_millis(50));
    };

    click("rule-editor-form");
    assert!(
        requests.borrow().is_empty(),
        "reselecting Form sent stale rule text to the host"
    );
    assert!(!view.get_rule_text_mode());
    assert!(view.get_draft_dirty());

    click("rule-editor-text");
    assert!(view.get_rule_text_mode());
    assert_eq!(
        view.get_rule_raw().as_str(),
        "IP-CIDR,192.0.2.0/24,REJECT,no-resolve"
    );
    let edited_raw = "DOMAIN,edited.example.com,REJECT";
    view.set_rule_raw(edited_raw.into());
    click("rule-editor-text");
    assert_eq!(view.get_rule_raw().as_str(), edited_raw);
    assert!(requests.borrow().is_empty());

    click("rule-editor-form");
    assert_eq!(
        requests.borrow().as_slice(),
        &[(MobileIntent::RuleTextMode, edited_raw.into(), "form".into())]
    );
    assert!(view.get_rule_text_mode());
    probe.hide().unwrap();
}

#[test]
fn mobile_rules_drag_real_rows_at_phone_pad_and_large_text_sizes() {
    let (adapter, clock) = headless(393, 720);
    let probe = MobileRulesProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let requests = Rc::new(RefCell::new(Vec::new()));
    let captured = requests.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, first, second| {
            captured.borrow_mut().push((intent, first, second));
        });
    probe.show().unwrap();
    probe.global::<UiGeometry>().set_enabled(true);
    for (width, height, scale) in [(393, 720, 1.), (800, 720, 1.), (360, 640, 1.3)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        advance(&clock, Duration::from_millis(300));
        targets.borrow_mut().clear();
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, width as usize, height as usize);
        advance(&clock, Duration::ZERO);
        let bounds = targets.borrow()["mobile-rule-drag"].clone();
        let start = LogicalPosition::new(bounds[0] + 8., bounds[1] + bounds[3] / 2.);
        let end = LogicalPosition::new(start.x, start.y + bounds[3]);
        probe.window().dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button: PointerEventButton::Left,
        });
        advance(&clock, Duration::from_millis(500));
        assert!(probe.get_drag_id().is_empty());
        advance(&clock, Duration::from_millis(200));
        assert_eq!(probe.get_drag_id().as_str(), "first");
        probe
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position: end });
        advance(&clock, Duration::from_millis(20));
        assert_eq!(probe.get_drag_target().as_str(), "second");
        frame(&adapter, width as usize, height as usize);
        probe.window().dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button: PointerEventButton::Left,
        });
        let requests = requests.borrow();
        let last = requests.last().expect("dragging must dispatch a rule move");
        assert_eq!(last.0, MobileIntent::RuleDrop);
        assert_eq!(last.1.as_str(), "first");
        assert_eq!(last.2.as_str(), "second");
        assert!(probe.get_drag_id().is_empty());
    }
    probe.hide().unwrap();
}

#[test]
fn application_controls_distinguish_scope_filter_save_and_protection() {
    let (adapter, clock) = headless(393, 852);
    let probe = ApplicationsProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let captured = requests.clone();
    probe
        .global::<AndroidActions>()
        .on_request(move |intent, value| {
            captured.borrow_mut().push((intent, value.to_string()));
        });
    probe.set_mode(1);
    probe.show().unwrap();
    let click = |key: &str| {
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision() + 1);
        frame(&adapter, 393, 852);
        advance(&clock, Duration::ZERO);
        let bounds = targets.borrow()[key].clone();
        assert!(bounds[2] > 0. && bounds[3] >= 48.);
        assert!(bounds[0] >= 0. && bounds[0] + bounds[2] <= 394.);
        assert!(bounds[1] >= 0. && bounds[1] + bounds[3] <= 853.);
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
            probe.window().dispatch_event(event);
        }
        advance(&clock, Duration::from_millis(50));
    };
    click("preview-applications-save");
    assert!(requests.borrow().is_empty());
    probe.set_dirty(true);
    click("preview-applications-save");
    assert_eq!(
        requests.borrow().last().unwrap().0,
        AndroidIntent::ApplicationSave
    );
    click("preview-applications-revert");
    assert_eq!(
        requests.borrow().last().unwrap().0,
        AndroidIntent::ApplicationRevert
    );
    click("preview-applications-mode:2");
    assert_eq!(
        requests.borrow().last().unwrap(),
        &(AndroidIntent::ApplicationMode, "2".to_string())
    );
    click("preview-applications-filter:1");
    assert_eq!(
        requests.borrow().last().unwrap(),
        &(AndroidIntent::ApplicationFilter, "1".to_string())
    );
    probe.set_mode(0);
    let before = requests.borrow().len();
    targets.borrow_mut().clear();
    let geometry = probe.global::<UiGeometry>();
    geometry.set_revision(geometry.get_revision() + 1);
    frame(&adapter, 393, 852);
    advance(&clock, Duration::ZERO);
    assert!(
        !targets
            .borrow()
            .contains_key("preview-applications-filter:1")
    );
    assert_eq!(requests.borrow().len(), before);
    probe.set_loaded(false);
    probe.set_error("读取应用列表失败".into());
    click("preview-applications-retry");
    assert_eq!(
        requests.borrow().last().unwrap().0,
        AndroidIntent::ApplicationRefresh
    );
    probe.set_error("".into());
    probe.set_loaded(true);
    probe.set_mode(1);
    for pending in [false, true] {
        let before = requests.borrow().len();
        probe.set_protected(!pending);
        probe.set_protection_pending(pending);
        for key in ["preview-applications-save", "preview-applications-mode:1"] {
            click(key);
        }
        assert_eq!(requests.borrow().len(), before);
        click("preview-applications-filter:0");
        assert_eq!(
            requests.borrow().last().unwrap(),
            &(AndroidIntent::ApplicationFilter, "0".to_string())
        );
        click("preview-applications-system");
        assert_eq!(
            requests.borrow().last().unwrap(),
            &(AndroidIntent::ApplicationSystem, "true".to_string())
        );
        assert_eq!(requests.borrow().len(), before + 2);
    }
    probe.hide().unwrap();
}

#[test]
fn applications_reopen_with_active_geometry_observers_across_modes_and_sizes() {
    let (adapter, clock) = headless(393, 852);
    let probe = ApplicationsProbe::new().unwrap();
    probe.set_opened(false);
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.show().unwrap();
    for (width, height, scale) in [(393, 852, 1.), (360, 640, 1.6), (1100, 740, 1.)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        for mode in [0, 1, 2, 1, 0] {
            probe.set_opened(false);
            advance(&clock, Duration::from_millis(50));
            frame(&adapter, width as usize, height as usize);
            targets.borrow_mut().clear();
            probe.set_mode(mode);
            probe.set_opened(true);
            advance(&clock, Duration::from_millis(250));
            frame(&adapter, width as usize, height as usize);
            for button in 0..3 {
                let measured = targets.borrow();
                let bounds = &measured[&format!("preview-applications-mode:{button}")];
                assert_eq!(bounds.len(), 4);
                assert!(bounds[2] > 0. && bounds[3] >= 48.);
                assert!(bounds[0] >= 0. && bounds[0] + bounds[2] <= width as f32 + 1.);
                assert!(bounds[1] >= 0. && bounds[1] + bounds[3] <= height as f32 + 1.);
            }
        }
    }
    probe.hide().unwrap();
}

#[test]
fn application_policy_form_respects_platform_protection_and_scrolls() {
    let (adapter, clock) = headless(393, 852);
    let probe = ApplicationPoliciesProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let requests = Rc::new(RefCell::new(Vec::new()));
    let recorded = requests.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, action, value| {
            recorded
                .borrow_mut()
                .push((intent, action.to_string(), value.to_string()));
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.set_supported(true);
    probe.show().unwrap();
    for (width, height, scale) in [
        (393, 852, 1.),
        (360, 640, 1.5),
        (800, 360, 1.),
        (800, 1280, 1.),
        (360, 640, 1.5),
        (393, 852, 1.),
    ] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        probe.set_offset(0.);
        probe.set_dirty(true);
        for (protected, pending, expected) in [
            (false, false, 1),
            (true, false, 0),
            (false, true, 0),
            (true, true, 0),
            (false, false, 1),
        ] {
            probe.set_protected(protected);
            probe.set_protection_pending(pending);
            requests.borrow_mut().clear();
            advance(&clock, Duration::from_millis(300));
            frame(&adapter, width as usize, height as usize);
            assert!(!probe.get_choosing());
            let bounds = reveal_policy_control(
                &probe,
                &adapter,
                &clock,
                &targets,
                "application-policy-save",
                (width, height),
            );
            let position =
                LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
            assert!(bounds[2] > 0. && bounds[3] >= 48.);
            assert!(
                bounds[2] >= width as f32 * 0.35,
                "save button did not reflow at {width}x{height}: {bounds:?}"
            );
            assert!(position.x > 0. && position.x < width as f32);
            assert!(position.y > 0. && position.y < height as f32);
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
                probe.window().dispatch_event(event);
            }
            advance(&clock, Duration::from_millis(50));
            assert!(
                !probe.get_choosing(),
                "save click opened the application picker"
            );
            assert_eq!(requests.borrow().len(), expected);
            if expected == 1 {
                assert_eq!(
                    requests.borrow()[0],
                    (
                        MobileIntent::ApplicationPolicy,
                        "save".into(),
                        "浏览器规则\n直连\ntrue".into(),
                    )
                );
            }
        }
        probe.set_protection_pending(false);
    }
    probe.set_supported(false);
    probe.set_opened(false);
    frame(&adapter, 393, 852);
    targets.borrow_mut().clear();
    probe.set_opened(true);
    frame(&adapter, 393, 852);
    assert!(!targets.borrow().contains_key("application-policy-save"));
    probe.hide().unwrap();
}

fn reveal_policy_control(
    probe: &ApplicationPoliciesProbe,
    adapter: &MinimalSoftwareWindow,
    clock: &Cell<Duration>,
    targets: &RefCell<std::collections::BTreeMap<String, Vec<f32>>>,
    key: &str,
    size: (u32, u32),
) -> Vec<f32> {
    let (width, height) = size;
    for _ in 0..12 {
        frame(adapter, width as usize, height as usize);
        advance(clock, Duration::from_millis(20));
        assert!(
            (probe.get_viewport_width() - width as f32).abs() < 1.
                && (probe.get_viewport_height() - height as f32).abs() < 1.,
            "policy viewport {}x{} does not match {width}x{height}",
            probe.get_viewport_width(),
            probe.get_viewport_height()
        );
        targets.borrow_mut().remove(key);
        targets.borrow_mut().remove("application-policy-scroll");
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(adapter, width as usize, height as usize);
        advance(clock, Duration::from_millis(20));
        frame(adapter, width as usize, height as usize);
        let scroll = targets
            .borrow()
            .get("application-policy-scroll")
            .expect("the current policy scroll viewport was not measured")
            .clone();
        assert!(
            (scroll[2] - width as f32).abs() < 1.
                && scroll[3] > 0.
                && scroll[1] >= 0.
                && scroll[1] + scroll[3] <= height as f32 + 1.,
            "policy scroll {scroll:?} does not fit {width}x{height}"
        );
        let bounds = targets
            .borrow()
            .get(key)
            .unwrap_or_else(|| panic!("{key} is absent; choosing={}", probe.get_choosing()))
            .clone();
        assert!(
            bounds[2] > 0.
                && bounds[3] > 0.
                && bounds[0] >= scroll[0]
                && bounds[0] + bounds[2] <= scroll[0] + scroll[2] + 1.,
            "{key} {bounds:?} does not fit horizontally inside {scroll:?}"
        );
        if bounds[1] >= scroll[1] && bounds[1] + bounds[3] <= scroll[1] + scroll[3] {
            return bounds;
        }
        probe.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(scroll[0] + scroll[2] - 4., scroll[1] + scroll[3] / 2.),
            delta_x: 0.,
            delta_y: if bounds[1] < scroll[1] { 1. } else { -1. } * scroll[3] / 2.,
        });
        advance(clock, Duration::from_millis(300));
    }
    panic!(
        "{key} cannot be reached at {width}x{height}: {:?}, offset {}, scroll {:?}, choosing {}",
        targets.borrow().get(key),
        probe.get_offset(),
        targets.borrow().get("application-policy-scroll"),
        probe.get_choosing()
    );
}

#[test]
fn application_policy_picker_keeps_the_form_and_rejects_locked_selection() {
    let (adapter, clock) = headless(393, 852);
    let probe = ApplicationPoliciesProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let requests = Rc::new(RefCell::new(Vec::new()));
    let recorded = requests.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, action, value| {
            recorded
                .borrow_mut()
                .push((intent, action.to_string(), value.to_string()));
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.set_supported(true);
    probe.show().unwrap();
    probe.set_choosing(true);
    let applications = Rc::new(slint::VecModel::from(vec![
        ApplicationPolicyApp {
            name: "Browser".into(),
            package: "org.example.browser".into(),
            selected: true,
            available: true,
            ..Default::default()
        },
        ApplicationPolicyApp {
            name: "Other".into(),
            package: "org.example.other".into(),
            available: false,
            assignment: "属于其他规则".into(),
            ..Default::default()
        },
    ]));
    probe
        .global::<AndroidData>()
        .set_policies_applications(applications.into());
    for (width, height, scale) in [
        (393, 852, 1.),
        (360, 640, 1.5),
        (852, 393, 1.),
        (800, 1280, 1.),
    ] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        for (protected, pending, package, expected) in [
            (false, false, "org.example.browser", 1),
            (true, false, "org.example.browser", 0),
            (false, true, "org.example.browser", 0),
            (false, false, "org.example.other", 0),
        ] {
            probe.set_protected(protected);
            probe.set_protection_pending(pending);
            probe.set_offset(0.);
            advance(&clock, Duration::from_millis(300));
            frame(&adapter, width as usize, height as usize);
            let key = format!("application-policy-app:{package}");
            let bounds =
                reveal_policy_control(&probe, &adapter, &clock, &targets, &key, (width, height));
            let position =
                LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
            assert!(position.y >= 0. && position.y < height as f32);
            requests.borrow_mut().clear();
            probe.window().dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
            probe.window().dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
            advance(&clock, Duration::from_millis(50));
            assert_eq!(requests.borrow().len(), expected);
            if expected == 1 {
                assert_eq!(
                    requests.borrow()[0],
                    (
                        MobileIntent::ApplicationPolicy,
                        "toggle".into(),
                        package.into()
                    )
                );
            }
        }
        assert_eq!(
            probe.global::<AndroidData>().get_policies_name(),
            "浏览器规则"
        );
        assert_eq!(probe.global::<AndroidData>().get_policies_target(), "直连");
        assert!(probe.global::<AndroidData>().get_policies_reject_missing());
    }
    targets
        .borrow_mut()
        .remove("application-policy-picker-done");
    let geometry = probe.global::<UiGeometry>();
    geometry.set_revision(geometry.get_revision().wrapping_add(1));
    frame(&adapter, 800, 1280);
    advance(&clock, Duration::from_millis(20));
    frame(&adapter, 800, 1280);
    let bounds = targets.borrow()["application-policy-picker-done"].clone();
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
        probe.window().dispatch_event(event);
    }
    advance(&clock, Duration::from_millis(50));
    assert!(
        !probe.get_choosing(),
        "done did not return to the rule form"
    );
    assert_eq!(
        probe.global::<AndroidData>().get_policies_name(),
        "浏览器规则"
    );
    assert_eq!(probe.global::<AndroidData>().get_policies_target(), "直连");
    assert!(probe.get_dirty());

    let bounds = reveal_policy_control(
        &probe,
        &adapter,
        &clock,
        &targets,
        "application-policy-application",
        (800, 1280),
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
        probe.window().dispatch_event(event);
    }
    advance(&clock, Duration::from_millis(50));
    assert!(probe.get_choosing(), "application picker did not reopen");
    assert!(probe.get_dirty());
    probe.hide().unwrap();
}

#[test]
fn application_rule_entry_remains_reachable_in_landscape() {
    let (adapter, clock) = headless(393, 852);
    let probe = ApplicationsProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.show().unwrap();
    for (width, height, scale) in [
        (393, 852, 1.),
        (873, 301, 1.),
        (852, 240, 1.),
        (360, 640, 1.5),
        (1280, 650, 1.),
    ] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        probe.set_mode(0);
        probe.set_offset(0.);
        let mut visible = None;
        for _ in 0..12 {
            let geometry = probe.global::<UiGeometry>();
            geometry.set_revision(geometry.get_revision().wrapping_add(1));
            advance(&clock, Duration::from_millis(300));
            frame(&adapter, width as usize, height as usize);
            let bounds = targets.borrow()["application-policies-open"].clone();
            let scroll = targets.borrow()["preview-applications-scroll"].clone();
            assert!(scroll[3] > 0.);
            if bounds[1] >= scroll[1] && bounds[1] + bounds[3] <= scroll[1] + scroll[3] {
                visible = Some(bounds);
                break;
            }
            probe.window().dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(
                    scroll[0] + scroll[2] / 2.,
                    scroll[1] + scroll[3] / 2.,
                ),
                delta_x: 0.,
                delta_y: -scroll[3] / 2.,
            });
        }
        let bounds = visible.unwrap_or_else(|| {
            panic!("application rules entry is unreachable at {width}x{height}, scale {scale}")
        });
        probe.set_detail(18);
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
            probe.window().dispatch_event(event);
        }
        advance(&clock, Duration::from_millis(50));
        assert_eq!(probe.get_detail(), 19);
    }
    probe.hide().unwrap();
}

#[test]
fn applications_scroll_across_phone_and_tablet_viewports() {
    let (adapter, clock) = headless(393, 852);
    let probe = ApplicationsProbe::new().unwrap();
    let applications = Rc::new(slint::VecModel::from(
        (0..50)
            .map(|index| ApplicationItem {
                name: format!("Application {index}").into(),
                package: format!("org.example.application{index}").into(),
                selected: false,
                icon: Default::default(),
                has_icon: false,
            })
            .collect::<Vec<_>>(),
    ));
    probe.set_applications(applications.clone().into());
    probe.set_mode(1);
    probe.show().unwrap();
    let scroll = |delta_y| {
        probe.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(24., probe.window().size().height as f32 - 24.),
            delta_x: 0.,
            delta_y,
        });
    };
    for (width, height) in [(393, 852), (852, 240), (800, 1100), (1280, 650)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_offset(0.);
        frame(&adapter, width as usize, height as usize);
        scroll(-160.);
        advance(&clock, Duration::from_secs(1));
        frame(&adapter, width as usize, height as usize);
        assert!(
            probe.get_offset() < 0.,
            "application header and rows must share scrolling at {width}x{height}"
        );
        scroll(-10000.);
        advance(&clock, Duration::from_secs(1));
        frame(&adapter, width as usize, height as usize);
        scroll(10000.);
        advance(&clock, Duration::from_secs(1));
        frame(&adapter, width as usize, height as usize);
        assert_eq!(probe.get_offset(), 0.);
        let drag_start = LogicalPosition::new(width as f32 / 2., height as f32 - 24.);
        probe.window().dispatch_event(WindowEvent::PointerPressed {
            position: drag_start,
            button: PointerEventButton::Left,
        });
        for step in 1..=6 {
            advance(&clock, Duration::from_millis(16));
            probe.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(drag_start.x, drag_start.y - step as f32 * 24.),
            });
            frame(&adapter, width as usize, height as usize);
        }
        probe.window().dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(drag_start.x, drag_start.y - 144.),
            button: PointerEventButton::Left,
        });
        advance(&clock, Duration::from_secs(1));
        frame(&adapter, width as usize, height as usize);
        assert!(
            probe.get_offset() < 0.,
            "application rows must scroll under a drag gesture at {width}x{height}"
        );
        probe.set_text_scale(1.3);
        frame(&adapter, width as usize, height as usize);
        assert!(
            probe.get_offset().is_finite(),
            "changing the system font size must not invalidate the application viewport"
        );
        probe.set_text_scale(1.);
    }
    for mode in [0, 2, 0, 1, 0, 2, 1] {
        probe.set_mode(mode);
        advance(&clock, Duration::from_millis(50));
        frame(&adapter, 1280, 650);
        assert_eq!(probe.get_offset(), 0.);
        scroll(-160.);
        advance(&clock, Duration::from_secs(1));
        frame(&adapter, 1280, 650);
        if mode == 0 {
            assert_eq!(
                probe.get_offset(),
                0.,
                "all applications must hide the list"
            );
        } else {
            assert!(
                probe.get_offset() < 0.,
                "selection modes must show the list"
            );
        }
    }
    scroll(-160.);
    advance(&clock, Duration::from_secs(1));
    frame(&adapter, 1280, 650);
    applications.set_vec(vec![]);
    probe.set_query("no results".into());
    frame(&adapter, 1280, 650);
    assert_eq!(probe.get_offset(), 0.);
    probe.hide().unwrap();
}

#[test]
fn mobile_drag_waits_for_long_press_and_cancels_a_short_tap() {
    let (adapter, clock) = headless(300, 240);
    let drag_probe = MobileDragProbe::new().unwrap();
    drag_probe.show().unwrap();
    frame(&adapter, 300, 240);
    let press = || {
        drag_probe
            .window()
            .dispatch_event(WindowEvent::PointerPressed {
                position: LogicalPosition::new(12., 24.),
                button: PointerEventButton::Left,
            })
    };
    press();
    slint::platform::update_timers_and_animations();
    drag_probe
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(12., 24.),
            button: PointerEventButton::Left,
        });
    advance(&clock, Duration::from_millis(700));
    assert!(
        !drag_probe.get_started(),
        "a normal tap must not start reordering"
    );
    assert_eq!(drag_probe.get_delta(), 99);
    press();
    advance(&clock, Duration::from_millis(500));
    assert!(
        !drag_probe.get_started(),
        "reordering must wait for the long-press threshold"
    );
    advance(&clock, Duration::from_millis(300));
    assert!(
        drag_probe.get_started(),
        "holding the handle must start reordering after the long-press threshold"
    );
    drag_probe
        .window()
        .dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(12., 184.),
        });
    drag_probe
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(12., 184.),
            button: PointerEventButton::Left,
        });
    assert_eq!(drag_probe.get_delta(), 2);
    drag_probe.hide().unwrap();
    drop(drag_probe);
}

#[test]
fn reorder_scroll_preserves_the_lifted_row_and_cancels_stale_content() {
    let (adapter, clock) = headless(300, 240);
    for hold_millis in [550, 0] {
        let scrolling = ReorderScrollProbe::new().unwrap();
        scrolling.set_hold_duration(hold_millis);
        scrolling.show().unwrap();
        frame(&adapter, 300, 240);
        let pointer = |pressed: bool, y: f32| {
            let position = LogicalPosition::new(12., y);
            let event = if pressed {
                WindowEvent::PointerPressed {
                    position,
                    button: PointerEventButton::Left,
                }
            } else {
                WindowEvent::PointerReleased {
                    position,
                    button: PointerEventButton::Left,
                }
            };
            scrolling.window().dispatch_event(event);
        };
        pointer(true, 24.);
        if hold_millis > 0 {
            assert_eq!(
                scrolling.get_preview_index(),
                -1,
                "the row must stay in place before the long press"
            );
        }
        advance(&clock, Duration::from_millis(700));
        assert!(scrolling.get_dragging());
        assert_eq!(scrolling.get_source(), 0);
        assert_eq!(scrolling.get_preview_index(), 0);
        assert_eq!(scrolling.get_preview_y(), 0.);
        scrolling
            .window()
            .dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(12., 120.),
            });
        assert_eq!(
            scrolling.get_preview_y(),
            96.,
            "the lifted row must preserve the original pointer offset"
        );
        let pixels = frame(&adapter, 300, 240);
        assert_eq!(
            pixels[120 * 300 + 100],
            slint::Rgb8Pixel::new(255, 0, 0),
            "the actual lifted row must render at the pointer"
        );
        assert_ne!(
            pixels[24 * 300 + 100],
            slint::Rgb8Pixel::new(255, 0, 0),
            "the source row must remain as a dim placeholder"
        );
        assert_ne!(
            pixels[200 * 300 + 100],
            slint::Rgb8Pixel::new(255, 0, 0),
            "the preview must use the row height and leave later rows visible"
        );
        scrolling
            .window()
            .dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(12., 232.),
            });
        let lifted_y = scrolling.get_preview_y();
        advance(&clock, Duration::from_secs(10));
        frame(&adapter, 300, 240);
        assert!(scrolling.get_scroll_y() < -800.);
        assert_eq!(
            scrolling.get_target(),
            39,
            "edge scrolling must reach the final rule"
        );
        assert!(
            scrolling.get_dragging(),
            "recycling the source row must retain the gesture"
        );
        assert_eq!(scrolling.get_preview_index(), 0);
        assert_eq!(
            scrolling.get_preview_y(),
            lifted_y,
            "auto-scroll must not pull the lifted row away from the pointer"
        );
        let pixels = frame(&adapter, 300, 240);
        assert_eq!(
            pixels[200 * 300 + 100],
            slint::Rgb8Pixel::new(255, 0, 0),
            "the preview must survive recycling the source row"
        );
        let near_bottom = scrolling.get_scroll_y();
        let lower_target = scrolling.get_target();
        scrolling
            .window()
            .dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(12., 8.),
            });
        advance(&clock, Duration::from_secs(1));
        assert!(scrolling.get_scroll_y() > near_bottom);
        assert!(scrolling.get_target() < lower_target);
        scrolling
            .window()
            .dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(12., 120.),
            });
        let centered = scrolling.get_scroll_y();
        advance(&clock, Duration::from_millis(500));
        assert_eq!(
            scrolling.get_scroll_y(),
            centered,
            "the center must not auto-scroll"
        );
        pointer(false, 120.);
        assert_eq!(scrolling.get_source(), 0);
        assert_eq!(scrolling.get_drop_count(), 1);
        assert!(!scrolling.get_dragging());
        assert_eq!(scrolling.get_preview_index(), -1);
        let pixels = frame(&adapter, 300, 240);
        assert_ne!(
            pixels[120 * 300 + 100],
            slint::Rgb8Pixel::new(255, 0, 0),
            "dropping must remove the lifted row"
        );
        advance(&clock, Duration::from_millis(700));
        assert_eq!(scrolling.get_scroll_y(), centered);

        pointer(true, 120.);
        advance(&clock, Duration::from_millis(700));
        assert!(scrolling.get_dragging());
        scrolling.set_context("filtered".into());
        assert!(!scrolling.get_dragging());
        assert_eq!(scrolling.get_preview_index(), -1);
        pointer(false, 120.);
        assert_eq!(
            scrolling.get_drop_count(),
            1,
            "a context change must cancel the pending drop"
        );
        pointer(true, 120.);
        advance(&clock, Duration::from_millis(700));
        assert!(scrolling.get_dragging());
        scrolling.set_reorder_enabled(false);
        assert!(!scrolling.get_dragging());
        assert_eq!(scrolling.get_preview_index(), -1);
        pointer(false, 120.);
        assert_eq!(
            scrolling.get_drop_count(),
            1,
            "disabling a gesture must cancel the pending drop"
        );
        scrolling.set_reorder_enabled(true);
        pointer(true, 120.);
        advance(&clock, Duration::from_millis(700));
        assert!(scrolling.get_dragging());
        scrolling.window().dispatch_event(WindowEvent::KeyPressed {
            text: slint::platform::Key::Escape.into(),
        });
        assert!(!scrolling.get_dragging());
        assert_eq!(scrolling.get_preview_index(), -1);
        pointer(false, 120.);
        assert_eq!(scrolling.get_drop_count(), 1, "Escape must cancel the drop");
        if hold_millis > 0 {
            pointer(true, 120.);
            scrolling
                .window()
                .dispatch_event(WindowEvent::PointerMoved {
                    position: LogicalPosition::new(12., 200.),
                });
            advance(&clock, Duration::from_millis(700));
            assert!(
                !scrolling.get_dragging(),
                "an ordinary swipe must not start reordering"
            );
            assert!(scrolling.get_scroll_y() > centered);
            pointer(false, 200.);
            assert_eq!(scrolling.get_drop_count(), 1);
            pointer(true, 120.);
            scrolling.set_scroll_y(scrolling.get_scroll_y() - 16.);
            advance(&clock, Duration::from_millis(700));
            assert!(
                !scrolling.get_dragging(),
                "scrolling before the long press must cancel the pending lift"
            );
            assert_eq!(scrolling.get_preview_index(), -1);
            pointer(false, 120.);
            assert_eq!(scrolling.get_drop_count(), 1);
        }
        scrolling.hide().unwrap();
        drop(scrolling);
    }
}

#[test]
fn reorder_header_is_excluded_from_drag_targets() {
    let (adapter, clock) = headless(300, 240);
    let header = ReorderScrollProbe::new().unwrap();
    header.set_header_height(120.);
    header.show().unwrap();
    frame(&adapter, 300, 240);
    header.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(12., 24.),
        button: PointerEventButton::Left,
    });
    advance(&clock, Duration::from_millis(700));
    assert!(
        !header.get_dragging(),
        "inline toolbars must not start a rule drag"
    );
    header
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(12., 24.),
            button: PointerEventButton::Left,
        });
    header.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(12., 144.),
        button: PointerEventButton::Left,
    });
    advance(&clock, Duration::from_millis(700));
    assert!(header.get_dragging());
    assert_eq!(header.get_source(), 0);
    assert_eq!(
        header.get_preview_y(),
        120.,
        "the toolbar height must be included in the lifted row origin"
    );
    header
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(12., 144.),
            button: PointerEventButton::Left,
        });
    assert_eq!(header.get_drop_count(), 1);
    header.hide().unwrap();
}

#[test]
fn search_header_retains_focus_during_keyboard_and_model_changes() {
    let (adapter, clock) = headless(300, 600);
    let search = HeaderSearchProbe::new().unwrap();
    let search_rows = Rc::new(slint::VecModel::from(vec![80.; 8]));
    search.set_rows(search_rows.clone().into());
    search.show().unwrap();
    frame(&adapter, 300, 600);
    for event in [
        WindowEvent::PointerPressed {
            position: LogicalPosition::new(24., 24.),
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position: LogicalPosition::new(24., 24.),
            button: PointerEventButton::Left,
        },
    ] {
        search.window().dispatch_event(event);
    }
    advance(&clock, Duration::from_millis(100));
    let type_text = |text: &str| {
        search
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        search
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    };
    type_text("a");
    assert_eq!(search.get_query().as_str(), "a");
    search.set_available_height(240.);
    search_rows.set_vec(vec![80.; 4]);
    frame(&adapter, 300, 600);
    type_text("b");
    assert_eq!(
        search.get_query().as_str(),
        "ab",
        "keyboard resizing and replacing virtual rows must retain search focus"
    );
    search_rows.set_vec(vec![]);
    frame(&adapter, 300, 600);
    advance(&clock, Duration::from_millis(50));
    type_text("c");
    assert_eq!(
        search.get_query().as_str(),
        "abc",
        "empty search results must retain the editable header"
    );
    assert!(search.get_header_visible_height() >= 48.);

    // Slint releases focus when a field scrolls out of view. Exercise scrolling
    // separately from keyboard/model changes that must retain an editable field.
    search.set_available_height(600.);
    search_rows.set_vec(vec![80.; 8]);
    frame(&adapter, 300, 600);
    search
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(24., 24.),
            delta_x: 0.,
            delta_y: -120.,
        });
    frame(&adapter, 300, 600);
    assert!(
        search.get_scroll_y() < 0.,
        "scrolling over the search header must scroll the shared list"
    );
    assert_eq!(search.get_header_visible_height(), 0.);
    search
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(24., 24.),
            delta_x: 0.,
            delta_y: 120.,
        });
    frame(&adapter, 300, 600);
    assert_eq!(search.get_scroll_y(), 0.);
    search.set_scroll_y(-80.);
    frame(&adapter, 300, 600);
    assert_eq!(search.get_header_visible_height(), 0.);
    search_rows.set_vec(vec![]);
    frame(&adapter, 300, 600);
    assert!(search.get_header_visible_height() >= 48.);
    search.hide().unwrap();
}

#[test]
fn locked_pages_block_clicks_and_scrolling() {
    let (adapter, _clock) = headless(300, 240);
    let locked = LockedPageProbe::new().unwrap();
    locked.show().unwrap();
    frame(&adapter, 300, 240);
    let click = || {
        for event in [
            WindowEvent::PointerPressed {
                position: LogicalPosition::new(20., 20.),
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position: LogicalPosition::new(20., 20.),
                button: PointerEventButton::Left,
            },
        ] {
            locked.window().dispatch_event(event);
        }
    };
    click();
    assert_eq!(locked.get_clicks(), 1);
    locked.set_locked(true);
    frame(&adapter, 300, 240);
    click();
    locked
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(20., 20.),
            delta_x: 0.,
            delta_y: -80.,
        });
    frame(&adapter, 300, 240);
    assert_eq!(
        locked.get_clicks(),
        1,
        "locked desktop/mobile pages must swallow pointer input"
    );
    assert_eq!(locked.get_scroll_y(), 0., "locked pages must not scroll");
    locked.set_locked(false);
    frame(&adapter, 300, 240);
    click();
    assert_eq!(locked.get_clicks(), 2);
    locked.hide().unwrap();
}

#[test]
fn mobile_input_composition_and_horizontal_scroll() {
    use i_slint_core::{
        accessibility::{AccessibleStringProperty, accessible_descendents},
        input::TouchPhase,
        items::ItemRc,
        lengths::LogicalPoint,
        platform::InternalEvent,
        window::WindowInner,
    };

    let (adapter, clock) = headless(320, 160);
    let field = MobileInputProbe::new().unwrap();
    field.show().unwrap();
    assert!(field.get_test_icon().size().width > 0);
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
                .is_some_and(|label| label == "Mobile placeholder")
        })
        .unwrap();
    let origin_x = || input.map_to_window(Default::default()).x;
    let press = |key: slint::platform::Key| {
        field
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    };
    let left = origin_x();
    let suffix = format!(" https://example.test/{}終🦀", "a".repeat(200));
    composition("", &suffix, true);
    let draft = format!("拼音 🙂{suffix}");
    assert_eq!(field.get_text(), draft);
    assert!(origin_x() < left - 300.);
    press(slint::platform::Key::Home);
    assert_eq!(origin_x(), left);
    let touch = |x, phase| {
        field
            .window()
            .dispatch_event(WindowEvent::internal(InternalEvent::Touch {
                id: 0,
                position: LogicalPoint::new(x, 20.),
                phase,
                event_time: None,
                history: Default::default(),
            }));
        advance(&clock, Duration::from_millis(16));
    };
    touch(250., TouchPhase::Started);
    for step in 1..=6 {
        touch(250. - step as f32 * 24., TouchPhase::Moved);
    }
    touch(106., TouchPhase::Ended);
    assert!(origin_x() < left - 100.);
    assert_eq!(field.get_text(), draft);
    press(slint::platform::Key::End);
    press(slint::platform::Key::Backspace);
    assert_eq!(field.get_text(), draft.strip_suffix('🦀').unwrap());
    field.set_text("".into());
    frame(&adapter, 320, 160);
    assert!(field.get_placeholder());
    assert_eq!(origin_x(), left);
    field.hide().unwrap();
}

#[test]
fn notice_countdown_restarts_and_expires_after_five_seconds() {
    let (adapter, clock) = headless(300, 80);
    let countdown = CountdownProbe::new().unwrap();
    countdown.show().unwrap();
    advance(&clock, Duration::from_millis(30));
    assert!(
        (0.98..1.).contains(&countdown.get_remaining()),
        "the countdown must move before the old 100 ms timer would tick"
    );
    advance(&clock, Duration::from_millis(2470));
    assert!((countdown.get_remaining() - 0.5).abs() < 0.03);
    countdown.set_revision(1);
    advance(&clock, Duration::ZERO);
    frame(&adapter, 300, 80);
    assert_eq!(countdown.get_remaining(), 1.);
    countdown.set_elapsed(4.);
    advance(&clock, Duration::ZERO);
    frame(&adapter, 300, 80);
    assert!((countdown.get_remaining() - 0.2).abs() < 0.001);
    advance(&clock, Duration::from_millis(1100));
    assert_eq!(countdown.get_remaining(), 0.);
    countdown.hide().unwrap();
    drop(countdown);
}

#[test]
fn protected_mobile_core_recovery_is_reachable_and_respects_pending_operations() {
    let (adapter, clock) = headless(393, 852);
    let probe = MobileStartupProbe::new().unwrap();
    probe.set_protected(true);
    probe.set_page(0);
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let requests = Rc::new(RefCell::new(Vec::new()));
    let captured = requests.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, _, _| captured.borrow_mut().push(intent));
    probe.global::<UiGeometry>().set_enabled(true);
    probe.show().unwrap();
    for use_ios in [false, true] {
        probe.set_use_ios(use_ios);
        for (width, height) in [(393, 852), (800, 1280)] {
            adapter.set_size(slint::PhysicalSize::new(width, height));
            for modal in [false, true] {
                probe.set_notice_error(modal);
                probe.set_notice_critical(modal);
                probe.set_notice(if modal { "内核启动失败" } else { "" }.into());
                let key = if modal {
                    "notice-retry-core"
                } else {
                    "retry-core"
                };
                for (pending, working, allowed) in [
                    (false, false, true),
                    (false, true, false),
                    (true, false, false),
                    (false, false, true),
                ] {
                    probe.set_protection_pending(pending);
                    probe.set_working(working);
                    targets.borrow_mut().clear();
                    let geometry = probe.global::<UiGeometry>();
                    geometry.set_revision(geometry.get_revision().wrapping_add(1));
                    advance(&clock, Duration::from_millis(300));
                    frame(&adapter, width as usize, height as usize);
                    requests.borrow_mut().clear();
                    let bounds = targets.borrow().get(key).cloned();
                    if let Some(bounds) = bounds {
                        assert!(bounds[2] > 0. && bounds[3] >= 48.);
                        let position = LogicalPosition::new(
                            bounds[0] + bounds[2] / 2.,
                            bounds[1] + bounds[3] / 2.,
                        );
                        assert!(position.x >= 0. && position.x < width as f32);
                        assert!(position.y >= 0. && position.y < height as f32);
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
                            probe.window().dispatch_event(event);
                        }
                        advance(&clock, Duration::from_millis(50));
                    } else {
                        assert!(!allowed, "A stopped protected core must expose {key}");
                    }
                    assert_eq!(requests.borrow().len(), usize::from(allowed));
                    if allowed {
                        assert_eq!(requests.borrow()[0], MobileIntent::RestartCore);
                    }
                    assert!(probe.get_protected());
                }
            }
        }
    }
    probe.hide().unwrap();
}

#[test]
fn android_application_entry_tracks_update_banner_layout_and_opens_the_correct_page() {
    let (adapter, clock) = headless(393, 852);
    let probe = MobileStartupProbe::new().unwrap();
    probe.set_page(9);
    probe.set_core_running(true);
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let requests = Rc::new(RefCell::new(Vec::new()));
    let captured = requests.clone();
    probe
        .global::<AndroidActions>()
        .on_request(move |intent, _| captured.borrow_mut().push(intent));
    probe.global::<UiGeometry>().set_enabled(true);
    probe.show().unwrap();
    for (width, height) in [(393, 852), (800, 1280), (1280, 800)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        for available in [false, true, false] {
            probe
                .global::<AndroidData>()
                .set_update_available(available);
            advance(&clock, Duration::from_millis(300));
            frame(&adapter, width as usize, height as usize);
            let geometry = probe.global::<UiGeometry>();
            geometry.set_revision(geometry.get_revision().wrapping_add(1));
            advance(&clock, Duration::ZERO);
            frame(&adapter, width as usize, height as usize);
            let bounds = targets.borrow()["preview-application-routing"].clone();
            assert!(bounds[2] > 0. && bounds[3] >= 48.);
            let position =
                LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
            assert!(position.x >= 0. && position.x < width as f32);
            assert!(position.y >= 0. && position.y < height as f32);
            requests.borrow_mut().clear();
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
                probe.window().dispatch_event(event);
            }
            advance(&clock, Duration::from_millis(50));
            assert_eq!(
                requests.borrow().as_slice(),
                &[AndroidIntent::ApplicationRouting]
            );
        }
    }
    probe.hide().unwrap();
}

#[test]
fn mobile_update_banner_survives_notice_expiry_and_respects_protection() {
    let (adapter, clock) = headless(393, 852);
    let probe = MobileNoticeProbe::new().unwrap();
    probe.set_update_available(true);
    probe.set_update_status("发现新版本 0.6.8".into());
    probe.show().unwrap();
    for (width, height) in [(393, 852), (800, 1280), (852, 393)] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        for page in [0, 1, 2, 9] {
            probe.set_page(page);
            frame(&adapter, width as usize, height as usize);
            assert!(probe.get_update_height() >= 48.);
        }
        probe.invoke_notify("已完成检查".into());
        advance(&clock, Duration::from_millis(5100));
        frame(&adapter, width as usize, height as usize);
        assert!(probe.get_notice().is_empty());
        assert!(probe.get_update_height() >= 48.);
        probe.set_protected(true);
        frame(&adapter, width as usize, height as usize);
        assert_eq!(probe.get_update_height(), 0.);
        probe.set_protected(false);
        probe.set_protection_pending(true);
        frame(&adapter, width as usize, height as usize);
        assert_eq!(probe.get_update_height(), 0.);
        probe.set_protection_pending(false);
        probe.set_update_downloading(true);
        probe.set_update_progress(0.5);
        frame(&adapter, width as usize, height as usize);
        assert!(probe.get_update_height() >= 48.);
        probe.set_update_downloading(false);
    }
    probe.set_update_available(false);
    frame(&adapter, 852, 393);
    assert_eq!(probe.get_update_height(), 0.);
    probe.hide().unwrap();
}

#[test]
fn mobile_notices_reflow_and_preserve_the_underlying_draft() {
    let (adapter, clock) = headless(393, 852);
    let notice = MobileNoticeProbe::new().unwrap();
    notice.set_detail(3);
    notice.set_draft("Unchanged subscription draft".into());
    notice.show().unwrap();
    notice.set_notice_error(false);
    notice.set_notice_critical(false);
    notice.invoke_notify("已保存".into());
    frame(&adapter, 393, 852);
    advance(&clock, Duration::from_secs(4));
    assert_eq!(notice.get_notice(), "已保存");
    notice.invoke_notify("已保存".into());
    advance(&clock, Duration::from_secs(4));
    assert_eq!(notice.get_notice(), "已保存");
    advance(&clock, Duration::from_millis(1100));
    assert!(notice.get_notice().is_empty());
    for critical in [false, true] {
        notice.set_notice_error(true);
        notice.set_notice_critical(critical);
        notice.set_notice("A recoverable or critical error".into());
        frame(&adapter, 393, 852);
        for recovery in [true, false, true] {
            notice.set_recover_network(recovery);
            notice.set_vpn_connected(recovery);
            notice.set_core_running(recovery);
            for width in [360, 740, 393] {
                adapter.set_size(slint::PhysicalSize::new(width, 852));
                advance(&clock, Duration::from_millis(250));
                frame(&adapter, width as usize, 852);
                let close = notice.get_close_target();
                assert_eq!(close.row_count(), 4);
                let coordinates = close.iter().collect::<Vec<f32>>();
                assert!(coordinates[2] > 0. && coordinates[3] >= 48.);
                assert!(coordinates[0] >= 0. && coordinates[1] >= 0.);
                assert!(coordinates[0] + coordinates[2] <= width as f32 + 1.);
                assert!(coordinates[1] + coordinates[3] <= 853.);
            }
        }
        advance(&clock, Duration::from_secs(6));
        assert!(!notice.get_notice().is_empty());
        let pressed = notice
            .window()
            .dispatch_event_with_result(WindowEvent::KeyPressed {
                text: slint::platform::Key::Back.into(),
            })
            .unwrap();
        let released = notice
            .window()
            .dispatch_event_with_result(WindowEvent::KeyReleased {
                text: slint::platform::Key::Back.into(),
            })
            .unwrap();
        assert!(
            matches!(pressed, WindowEventDispatchResult::Accepted)
                || matches!(released, WindowEventDispatchResult::Accepted),
            "Android Back must be consumed instead of finishing the Activity"
        );
        assert!(notice.get_notice().is_empty());
        assert_eq!(notice.get_detail(), 3);
        assert_eq!(notice.get_draft().as_str(), "Unchanged subscription draft");
    }
    notice.hide().unwrap();
    drop(notice);
}

#[test]
fn compact_mobile_buttons_keep_their_touch_targets() {
    let (adapter, _clock) = headless(200, 100);
    let compact = CompactButtonProbe::new().unwrap();
    compact.show().unwrap();
    let pixels = frame(&adapter, 200, 100);
    assert!(compact.get_target_height() >= 48.);
    assert_eq!(pixels[21 * 200 + 60], slint::Rgb8Pixel::new(1, 2, 3));
    assert_ne!(pixels[26 * 200 + 60], slint::Rgb8Pixel::new(1, 2, 3));
    for enabled in [true, false] {
        compact.set_enabled(enabled);
        for event in [
            WindowEvent::PointerPressed {
                position: LogicalPosition::new(60., 21.),
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position: LogicalPosition::new(60., 21.),
                button: PointerEventButton::Left,
            },
        ] {
            compact.window().dispatch_event(event);
        }
        assert_eq!(compact.get_clicks(), 1);
    }
    compact.hide().unwrap();
    drop(compact);
}

#[test]
fn mobile_log_row_does_not_open_or_copy_a_replacement_received_mid_press() {
    let (adapter, clock) = headless(393, 240);
    let probe = MobileLogRowProbe::new().unwrap();
    probe.show().unwrap();
    let view = probe.global::<MobileView>();
    let row = LogicalPosition::new(40., 70.);
    let copy = LogicalPosition::new(350., 35.);
    let press = |position| {
        probe.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
    };
    let release = |position| {
        probe.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    };
    let show = |message: &str| {
        probe.set_entry(LogItem {
            message: message.into(),
            level: "INFO".into(),
            ..Default::default()
        });
        advance(&clock, Duration::from_millis(40));
        frame(&adapter, 393, 240);
    };
    let copied = Rc::new(RefCell::new(Vec::new()));
    let captured = copied.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, value, _| {
            if intent == MobileIntent::Copy {
                captured.borrow_mut().push(value);
            }
        });
    show("original entry");
    press(row);
    release(row);
    assert_eq!(view.get_log_message(), "original entry");
    view.set_detail(0);
    view.set_log_message("".into());
    press(row);
    show("replacement entry");
    release(row);
    assert_eq!(view.get_detail(), 0);
    assert!(view.get_log_message().is_empty());
    press(row);
    release(row);
    assert_eq!(view.get_log_message(), "replacement entry");
    view.set_detail(0);
    press(copy);
    show("newest entry");
    release(copy);
    assert!(copied.borrow().is_empty());
    press(copy);
    release(copy);
    assert_eq!(copied.borrow().as_slice(), ["newest entry"]);
    probe.hide().unwrap();
}

#[test]
fn mobile_pages_start_cold_without_geometry_observers() {
    let (adapter, clock) = headless(393, 852);
    for use_ios in [false, true] {
        let startup = MobileStartupProbe::new().unwrap();
        startup.set_use_ios(use_ios);
        let observations = Rc::new(Cell::new(0));
        let reported = observations.clone();
        startup
            .global::<UiGeometry>()
            .on_measured(move |_, _| reported.set(reported.get() + 1));
        assert!(!startup.global::<UiGeometry>().get_enabled());
        startup.show().unwrap();
        for (width, height, scale) in [(393, 852, 1.), (360, 640, 2.), (1100, 740, 1.)] {
            adapter.set_size(slint::PhysicalSize::new(width, height));
            startup.set_text_scale(scale);
            for core_running in [false, true] {
                startup.set_core_running(core_running);
                for page in 0..=10 {
                    startup.set_page(page);
                    advance(&clock, Duration::from_millis(250));
                    frame(&adapter, width as usize, height as usize);
                }
            }
        }
        assert_eq!(observations.get(), 0);
        startup.set_page(0);
        startup.global::<UiGeometry>().set_enabled(true);
        advance(&clock, Duration::from_millis(250));
        frame(&adapter, 1100, 740);
        assert!(observations.get() > 0);
        startup.hide().unwrap();
    }
}

#[test]
fn mobile_navigation_preserves_the_current_page_search_until_the_page_changes() {
    let (_adapter, _clock) = headless(393, 852);
    let groups = MobileGroupsProbe::new().unwrap();
    let view = groups.global::<MobileView>();
    view.set_page(1);
    view.set_query("Hong Kong".into());
    view.invoke_navigate(1);
    assert_eq!(view.get_page(), 1);
    assert_eq!(view.get_query(), "Hong Kong");
    view.invoke_navigate(2);
    assert_eq!(view.get_page(), 2);
    assert_eq!(view.get_query(), "");
}

#[test]
fn mobile_subscription_search_and_pagination_remain_available_during_protection() {
    let (adapter, clock) = headless(393, 852);
    let profiles = MobileProfilesProbe::new().unwrap();
    profiles.set_protected(true);
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured_targets = targets.clone();
    profiles
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            measured_targets
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect::<Vec<f32>>());
        });
    profiles.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    profiles
        .global::<MobileActions>()
        .on_request(move |intent, first, second| {
            recorded.borrow_mut().push((intent, first, second))
        });
    profiles.show().unwrap();
    let render = || {
        targets.borrow_mut().clear();
        let geometry = profiles.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision() + 1);
        frame(&adapter, 393, 852);
    };
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
        assert!(bounds[2] >= 48. && bounds[3] >= 48.);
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
            profiles.window().dispatch_event(event);
            advance(&clock, Duration::from_millis(100));
        }
    };
    advance(&clock, Duration::from_secs(1));
    render();
    click("profiles-pagination");
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::ProfilePagination, "true".into(), "".into())
    );
    profiles.set_paginated(true);
    profiles.set_page_index(1);
    profiles.set_previous(true);
    profiles.set_next(true);
    advance(&clock, Duration::from_millis(300));
    render();
    click("profiles-page:previous");
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::ProfilePage, "0".into(), "".into())
    );
    click("profiles-page:next");
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::ProfilePage, "2".into(), "".into())
    );
    click("profiles-search");
    profiles
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: "x".into() });
    profiles
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text: "x".into() });
    assert_eq!(profiles.get_query(), "x");
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::Query, "profiles".into(), "x".into())
    );
    profiles.hide().unwrap();
}

#[test]
fn mobile_new_subscription_entry_keeps_a_pasted_link_and_starts_a_fresh_draft() {
    let (adapter, clock) = headless(393, 852);
    let profiles = MobileProfilesProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured_targets = targets.clone();
    profiles
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            measured_targets
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect::<Vec<f32>>());
        });
    profiles.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    profiles
        .global::<MobileActions>()
        .on_request(move |intent, first, second| {
            recorded.borrow_mut().push((intent, first, second))
        });
    profiles.show().unwrap();
    let view = profiles.global::<MobileView>();
    view.set_profile_source("https://example.com/subscription".into());
    advance(&clock, Duration::from_secs(1));
    frame(&adapter, 393, 852);
    let bounds = targets.borrow()["profile-add"].clone();
    let position = LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
    profiles
        .window()
        .dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
    advance(&clock, Duration::from_millis(50));
    profiles
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    advance(&clock, Duration::from_millis(50));
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::ProfileNew, "".into(), "".into())
    );
    assert_eq!(profiles.get_detail(), 3);
    assert!(profiles.get_selected_id().is_empty());
    assert!(view.get_profile_name().is_empty());
    assert_eq!(
        view.get_profile_source().as_str(),
        "https://example.com/subscription"
    );
    profiles.hide().unwrap();
}

#[test]
fn mobile_group_search_and_pagination_remain_available_during_protection() {
    let (adapter, clock) = headless(393, 852);
    let groups = MobileGroupsProbe::new().unwrap();
    groups.set_protected(true);
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured_targets = targets.clone();
    groups
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            measured_targets
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect::<Vec<f32>>());
        });
    groups.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    groups
        .global::<MobileActions>()
        .on_request(move |intent, first, second| {
            recorded.borrow_mut().push((intent, first, second))
        });
    let view_changes = Rc::new(RefCell::new(Vec::new()));
    let recorded_views = view_changes.clone();
    groups
        .global::<MobileView>()
        .on_page_views_changed(move |nodes, profiles| {
            recorded_views.borrow_mut().push((nodes, profiles))
        });
    groups.show().unwrap();
    let render = || {
        targets.borrow_mut().clear();
        let geometry = groups.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision() + 1);
        frame(&adapter, 393, 852);
    };
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
        assert!(bounds[2] >= 48. && bounds[3] >= 48.);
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
            groups.window().dispatch_event(event);
            advance(&clock, Duration::from_millis(100));
        }
    };
    advance(&clock, Duration::from_secs(1));
    render();
    click("nodes-view");
    click("nodes-view");
    assert_eq!(*view_changes.borrow(), [(true, false), (false, false)]);
    assert!(events.borrow().is_empty());
    click("groups-pagination");
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::GroupPagination, "true".into(), "".into())
    );
    groups.set_paginated(true);
    groups.set_page_index(1);
    groups.set_previous(true);
    groups.set_next(true);
    advance(&clock, Duration::from_millis(300));
    render();
    click("groups-page:previous");
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::GroupPage, "0".into(), "".into())
    );
    click("groups-page:next");
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::GroupPage, "2".into(), "".into())
    );
    click("groups-search");
    groups
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: "x".into() });
    groups
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text: "x".into() });
    assert_eq!(groups.get_query(), "x");
    assert_eq!(
        events.borrow().last().unwrap(),
        &(MobileIntent::Query, "proxies".into(), "x".into())
    );
    groups.hide().unwrap();
}

#[test]
fn mobile_node_pagination_returns_to_its_group_on_a_narrow_touchscreen() {
    use i_slint_core::{input::TouchPhase, lengths::LogicalPoint, platform::InternalEvent};

    let (adapter, clock) = headless(360, 640);
    let window = MobileGroupsProbe::new().unwrap();
    window.set_text_scale(1.5);
    window.set_core_running(true);
    window.global::<Motion>().set_initialized(true);
    let node = |index| NodeItem {
        group: "Proxy".into(),
        name: format!("node-{index}").into(),
        kind: "Direct".into(),
        valid: true,
        ..Default::default()
    };
    let pairs = move |first, last| {
        (first..=last)
            .step_by(2)
            .map(|index| NodePair {
                left: node(index),
                right: if index < last {
                    node(index + 1)
                } else {
                    NodeItem::default()
                },
            })
            .collect::<Vec<_>>()
    };
    let nodes = Rc::new(slint::VecModel::from(pairs(1, 48)));
    let group = GroupItem {
        id: "Proxy".into(),
        title: "Proxy".into(),
        nodes: nodes.clone().into(),
        expanded: true,
        next: true,
        ..Default::default()
    };
    let groups = Rc::new(slint::VecModel::from(vec![
        GroupItem {
            id: "earlier".into(),
            title: "Earlier group".into(),
            ..Default::default()
        },
        group.clone(),
    ]));
    window.set_groups(groups.clone().into());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured = targets.clone();
    let geometry = window.global::<UiGeometry>();
    geometry.set_enabled(true);
    geometry.on_measured(move |key, bounds| {
        measured
            .borrow_mut()
            .insert(key.to_string(), bounds.iter().collect::<Vec<_>>());
    });
    let turns = Rc::new(Cell::new(0));
    let dispatched = turns.clone();
    window
        .global::<MobileActions>()
        .on_request(move |intent, id, direction| {
            if intent == MobileIntent::NodePage {
                assert_eq!(id, "Proxy");
                assert_eq!(direction, "1");
                dispatched.set(dispatched.get() + 1);
                let mut group = group.clone();
                group.next = false;
                group.previous = true;
                let next = pairs(49, 61);
                let length = next.len();
                for (index, pair) in next.into_iter().enumerate() {
                    nodes.set_row_data(index, pair);
                }
                while nodes.row_count() > length {
                    nodes.remove(nodes.row_count() - 1);
                }
                groups.set_row_data(1, group);
            }
        });
    window.show().unwrap();
    let render = || {
        targets.borrow_mut().clear();
        geometry.set_revision(geometry.get_revision() + 1);
        frame(&adapter, 360, 640);
        advance(&clock, Duration::ZERO);
    };
    advance(&clock, Duration::from_millis(300));
    render();
    window
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(180., 510.),
            delta_x: 0.,
            delta_y: -10_000.,
        });
    advance(&clock, Duration::from_secs(1));
    render();
    let next = targets.borrow()["group-node-page:Proxy:next"].clone();
    let start = targets.borrow()["proxy-node:Proxy/node-1"][1];
    assert!(
        start < -400. && next[1] >= 0. && next[1] + next[3] <= 640.,
        "{start} {next:?}"
    );
    let position = LogicalPoint::new(next[0] + next[2] / 2., next[1] + next[3] / 2.);
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        window
            .window()
            .dispatch_event(WindowEvent::internal(InternalEvent::Touch {
                id: 1,
                position,
                phase,
                event_time: None,
                history: Default::default(),
            }));
        advance(&clock, Duration::from_millis(80));
    }
    render();
    assert_eq!(turns.get(), 0);
    assert!((start..0.).contains(&targets.borrow()["proxy-node:Proxy/node-1"][1]));
    advance(&clock, Duration::from_millis(240));
    render();
    assert_eq!(turns.get(), 1);
    let first = targets.borrow()["proxy-node:Proxy/node-49"].clone();
    assert!(first[1] >= -1. && first[1] + first[3] <= 640., "{first:?}");
    assert!(targets.borrow()["proxy-group:earlier"][1] < 0.);
    window.hide().unwrap();
}

#[test]
fn mobile_group_expansion_follows_the_current_group_after_replacing_a_row() {
    let (adapter, clock) = headless(393, 852);
    let groups = MobileGroupsProbe::new().unwrap();
    let items = Rc::new(slint::VecModel::from(vec![GroupItem {
        id: "first".into(),
        title: "First group".into(),
        expanded: true,
        ..Default::default()
    }]));
    groups.set_groups(items.clone().into());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured_targets = targets.clone();
    groups
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            measured_targets
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect::<Vec<f32>>());
        });
    groups.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    groups
        .global::<MobileActions>()
        .on_request(move |intent, first, second| {
            recorded.borrow_mut().push((intent, first, second))
        });
    groups.show().unwrap();
    for name in ["first", "second"] {
        advance(&clock, Duration::from_millis(300));
        frame(&adapter, 393, 852);
        targets.borrow_mut().clear();
        let geometry = groups.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, 393, 852);
        let bounds = targets.borrow()[&format!("proxy-group:{name}")].clone();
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
            groups.window().dispatch_event(event);
            advance(&clock, Duration::from_millis(100));
        }
        assert!(!items.row_data(0).unwrap().expanded);
        assert_eq!(
            events.borrow().last().unwrap(),
            &(MobileIntent::GroupExpansion, name.into(), "false".into())
        );
        items.set_row_data(
            0,
            GroupItem {
                id: "second".into(),
                title: "Second group".into(),
                expanded: true,
                ..Default::default()
            },
        );
    }
    groups.hide().unwrap();
}

#[test]
fn mobile_group_header_keeps_its_title_and_speed_test_reachable() {
    let (adapter, clock) = headless(320, 640);
    let groups = MobileGroupsProbe::new().unwrap();
    groups.set_groups(
        Rc::new(slint::VecModel::from(vec![GroupItem {
            id: "test-group".into(),
            title: "Proxy Strategy".into(),
            detail: "Selector · 6 nodes".into(),
            ..Default::default()
        }]))
        .into(),
    );
    groups.set_core_running(true);
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured_targets = targets.clone();
    groups
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            measured_targets
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect::<Vec<f32>>());
        });
    groups.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    groups
        .global::<MobileActions>()
        .on_request(move |intent, first, _| recorded.borrow_mut().push((intent, first)));
    groups.show().unwrap();
    for (width, height, scale, narrow) in [
        (320, 640, 1.3, true),
        (393, 852, 1.0, false),
        (800, 1280, 1.0, false),
    ] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        groups.set_text_scale(scale);
        advance(&clock, Duration::from_millis(300));
        frame(&adapter, width as usize, height as usize);
        targets.borrow_mut().clear();
        let geometry = groups.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, width as usize, height as usize);
        let (heading, action) = {
            let targets = targets.borrow();
            (
                targets["proxy-group:test-group"].clone(),
                targets["preview-measure-group:test-group"].clone(),
            )
        };
        assert!(heading[2] >= if narrow { 180. } else { 100. });
        assert!(action[2] >= 48. && action[3] >= 48.);
        assert!(action[0] + action[2] <= width as f32 + 1.);
        assert!(action[1] + action[3] <= height as f32 + 1.);
        if narrow {
            assert!(action[1] >= heading[1] + heading[3] - 1.);
        } else {
            assert!(action[0] >= heading[0] + heading[2] - 1.);
        }
        let position = LogicalPosition::new(action[0] + action[2] / 2., action[1] + action[3] / 2.);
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
            groups.window().dispatch_event(event);
            advance(&clock, Duration::from_millis(100));
        }
        assert_eq!(
            events.borrow().last().unwrap(),
            &(MobileIntent::GroupDelay, "test-group".into())
        );
    }
    groups.hide().unwrap();
}

#[test]
fn mobile_subscriptions_reflow_and_keep_local_profile_actions() {
    let (adapter, clock) = headless(740, 1100);
    let profiles = MobileProfilesProbe::new().unwrap();
    let profile_items = Rc::new(slint::VecModel::from(vec![
        ProfileItem {
            id: "imported".into(),
            name: "Imported file".into(),
            local: true,
            active: true,
            ..Default::default()
        },
        ProfileItem {
            id: "builtin".into(),
            name: "默认直连".into(),
            source: "default.yaml".into(),
            local: true,
            builtin: true,
            ..Default::default()
        },
    ]));
    profiles.set_profiles(profile_items.clone().into());
    let targets = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let measured_targets = targets.clone();
    profiles
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            measured_targets
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect::<Vec<f32>>());
        });
    profiles.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    profiles
        .global::<MobileActions>()
        .on_request(move |intent, first, second| {
            recorded.borrow_mut().push((intent, first, second))
        });
    let view_changes = Rc::new(RefCell::new(Vec::new()));
    let recorded_views = view_changes.clone();
    profiles
        .global::<MobileView>()
        .on_page_views_changed(move |nodes, profiles| {
            recorded_views.borrow_mut().push((nodes, profiles))
        });
    profiles.show().unwrap();
    let render = || {
        targets.borrow_mut().clear();
        let geometry = profiles.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision() + 1);
        let size = profiles.window().size();
        frame(&adapter, size.width as usize, size.height as usize);
    };
    advance(&clock, Duration::from_secs(1));
    render();
    let mut renamed = profile_items.row_data(0).unwrap();
    renamed.name = "Renamed imported file".into();
    profile_items.set_row_data(0, renamed);
    profile_items.push(ProfileItem {
        id: "temporary".into(),
        name: "Temporary remote subscription".into(),
        ..Default::default()
    });
    advance(&clock, Duration::from_secs(1));
    render();
    {
        let targets = targets.borrow();
        let first = &targets["profile:imported"];
        let third = &targets["profile:temporary"];
        assert!(third[1] >= first[1] + first[3]);
        assert!((third[0] - first[0]).abs() < 1.);
    }
    profile_items.remove(2);
    let restored = profile_items.iter().collect::<Vec<_>>();
    profile_items.set_vec(Vec::new());
    advance(&clock, Duration::from_secs(1));
    render();
    profile_items.set_vec(restored);
    advance(&clock, Duration::from_secs(1));
    render();
    let bounds = |key: &str| targets.borrow()[key].clone();
    for width in [360, 740] {
        adapter.set_size(slint::PhysicalSize::new(width, 1100));
        advance(&clock, Duration::from_secs(1));
        render();
        let first = bounds("profile:imported");
        let second = bounds("profile:builtin");
        assert!(first[0] >= 0. && first[0] + first[2] <= width as f32 + 1.);
        assert!(second[0] >= 0. && second[0] + second[2] <= width as f32 + 1.);
        if width == 360 {
            assert!(second[1] >= first[1] + first[3]);
        } else {
            assert!((first[1] - second[1]).abs() < 1.);
        }
    }
    let click = |key: &str| {
        let bounds = bounds(key);
        let position = LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
        profiles
            .window()
            .dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
        advance(&clock, Duration::from_millis(50));
        profiles
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
        advance(&clock, Duration::from_secs(1));
        render();
    };
    assert!((bounds("profile:imported")[1] - bounds("profile:builtin")[1]).abs() < 1.);
    for profile in ["imported", "builtin"] {
        for action in ["update", "edit", "delete"] {
            assert!(
                !targets
                    .borrow()
                    .contains_key(&format!("profile-{action}:{profile}")),
                "{action} must stay inside the subscription details"
            );
        }
    }
    click("profile-use:imported");
    assert!(events.borrow().is_empty());
    assert_eq!(profiles.get_detail(), 0);
    click("profile-detail:imported");
    click("profile-update:imported");
    assert!(events.borrow().is_empty());
    click("profile-edit:imported");
    assert_eq!(profiles.get_detail(), 3);
    assert_eq!(profiles.get_selected_id(), "imported");
    profiles.set_detail(0);
    profiles.set_selected_id("".into());
    click("profile-detail:imported");
    click("profiles-view");
    assert!(profiles.get_list_view());
    assert_eq!(*view_changes.borrow(), [(false, true)]);
    assert!(events.borrow().is_empty());
    let mut renamed = profile_items.row_data(0).unwrap();
    renamed.name = "A very long subscription name ".repeat(8).into();
    profile_items.set_row_data(0, renamed);
    for width in [360, 740] {
        adapter.set_size(slint::PhysicalSize::new(width, 1100));
        advance(&clock, Duration::from_secs(1));
        render();
        let first = bounds("profile:imported");
        let second = bounds("profile:builtin");
        assert!(first[0] >= 0. && first[0] + first[2] <= width as f32 + 1.);
        assert!((first[0] - second[0]).abs() < 1.);
        assert!(second[1] >= first[1] + first[3]);
        assert!(
            first[3] < 110.,
            "{width}px mobile list rows must stay compact: {first:?}"
        );
        let use_action = bounds("profile-use:imported");
        let detail_action = bounds("profile-detail:imported");
        assert!(detail_action[0] >= use_action[0] + use_action[2]);
        assert!(detail_action[0] + detail_action[2] <= first[0] + first[2]);
        assert!(use_action[3] >= 48. && detail_action[3] >= 48.);
    }
    let imported = bounds("profile:imported");
    let builtin = bounds("profile:builtin");
    assert!(
        imported[3] < 110.,
        "mobile list rows must stay compact: {imported:?}"
    );
    assert!((imported[0] - builtin[0]).abs() < 1.);
    assert!(builtin[1] >= imported[1] + imported[3]);
    click("profile-detail:imported");
    assert!(targets.borrow().contains_key("profile-delete:imported"));
    click("profile-detail:builtin");
    assert!(!targets.borrow().contains_key("profile-edit:imported"));
    assert!(!targets.borrow().contains_key("profile-update:imported"));
    assert!(targets.borrow().contains_key("profile-delete:builtin"));
    for action in ["update", "edit", "delete"] {
        click(&format!("profile-{action}:builtin"));
    }
    assert_eq!(profiles.get_detail(), 0);
    assert!(profiles.get_selected_id().is_empty());
    assert!(events.borrow().is_empty());
    click("profile-detail:imported");
    click("profile-delete:imported");
    assert_eq!(profiles.get_detail(), 4);
    assert_eq!(profiles.get_selected_id(), "imported");
    profiles.set_detail(0);
    profiles.set_selected_id("".into());
    click("profile-detail:imported");
    profile_items.push(ProfileItem {
        id: "remote".into(),
        name: "Remote subscription".into(),
        source: "https://example.com/subscription.yaml".into(),
        ..Default::default()
    });
    advance(&clock, Duration::from_secs(1));
    render();
    assert!(!targets.borrow().contains_key("profile-update:remote"));
    click("profile-detail:remote");
    click("profile-update:remote");
    assert_eq!(
        events.borrow().as_slice(),
        &[(MobileIntent::UpdateProfile, "remote".into(), "".into())]
    );
    events.borrow_mut().clear();
    for protected in [true, false] {
        profiles.set_protected(protected);
        profiles.set_busy(!protected);
        render();
        for action in ["update", "edit", "delete"] {
            click(&format!("profile-{action}:remote"));
        }
        assert!(events.borrow().is_empty());
        assert_eq!(profiles.get_detail(), 0);
        assert!(profiles.get_selected_id().is_empty());
    }
    profiles.set_busy(false);
    click("profile-edit:remote");
    assert_eq!(profiles.get_detail(), 3);
    assert_eq!(profiles.get_selected_id(), "remote");
    profiles.hide().unwrap();
}

#[test]
fn mobile_accent_picker_remains_usable_while_protected() {
    let (adapter, clock) = headless(393, 852);
    let probe = MobileAccentProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, subject, _| {
            recorded.borrow_mut().push((intent, subject.to_string()));
        });
    probe.show().unwrap();
    let render = || {
        advance(&clock, Duration::from_millis(300));
        let size = probe.window().size();
        frame(&adapter, size.width as usize, size.height as usize);
        targets.borrow_mut().clear();
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        advance(&clock, Duration::ZERO);
        frame(&adapter, size.width as usize, size.height as usize);
    };
    for (protected, pending) in [(false, false), (false, true), (true, false), (true, true)] {
        probe.set_protected(protected);
        probe.set_protection_pending(pending);
        events.borrow_mut().clear();
        render();
        let swatch = targets.borrow()["appearance-accent:2"].clone();
        assert!(swatch[2] >= 48. && swatch[3] >= 48.);
        let position = LogicalPosition::new(swatch[0] + swatch[2] / 2., swatch[1] + swatch[3] / 2.);
        probe.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        advance(&clock, Duration::from_millis(50));
        probe.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        render();
        assert_eq!(
            events.borrow().as_slice(),
            &[(MobileIntent::Accent, "2".to_owned())],
            "protected={protected}, pending={pending}"
        );
    }
}

#[test]
fn mobile_appearance_settings_reopen_with_geometry_and_protection() {
    let (adapter, clock) = headless(393, 852);
    let probe = AppearanceSettingsProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, subject, _| {
            recorded.borrow_mut().push((intent, subject.to_string()));
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.show().unwrap();
    let render = || {
        advance(&clock, Duration::from_millis(300));
        let size = probe.window().size();
        frame(&adapter, size.width as usize, size.height as usize);
        targets.borrow_mut().clear();
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        advance(&clock, Duration::ZERO);
        frame(&adapter, size.width as usize, size.height as usize);
    };
    for (width, height, scale) in [
        (393, 852, 1.),
        (360, 640, 1.5),
        (852, 393, 1.),
        (800, 1280, 1.),
    ] {
        adapter.set_size(slint::PhysicalSize::new(width, height));
        probe.set_text_scale(scale);
        for (protected, pending) in [(false, false), (false, true), (true, false), (true, true)] {
            probe.set_protected(protected);
            probe.set_protection_pending(pending);
            for _ in 0..2 {
                probe.set_opened(false);
                render();
                assert!(targets.borrow().is_empty());
                probe.set_opened(true);
                render();
                for (action, prefix, count) in [
                    (MobileIntent::Appearance, "appearance-theme", 3),
                    (MobileIntent::Accent, "appearance-accent", 6),
                ] {
                    for index in 0..count {
                        let key = format!("{prefix}:{index}");
                        let bounds = targets.borrow()[&key].clone();
                        let position = LogicalPosition::new(
                            bounds[0] + bounds[2] / 2.,
                            bounds[1] + bounds[3] / 2.,
                        );
                        assert!(bounds[2] >= 48. && bounds[3] >= 48., "{key}: {bounds:?}");
                        assert!(bounds[0] >= 0. && bounds[0] + bounds[2] <= width as f32 + 1.);
                        assert!(bounds[1] >= 0. && bounds[1] + bounds[3] <= height as f32 + 1.);
                        events.borrow_mut().clear();
                        probe.window().dispatch_event(WindowEvent::PointerPressed {
                            position,
                            button: PointerEventButton::Left,
                        });
                        advance(&clock, Duration::from_millis(50));
                        probe.window().dispatch_event(WindowEvent::PointerReleased {
                            position,
                            button: PointerEventButton::Left,
                        });
                        render();
                        assert_eq!(
                            events.borrow().as_slice(),
                            &[(action, index.to_string())],
                            "{key}: protected={protected}, pending={pending}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn android_back_closes_network_tool_and_tablet_fake_ip_uses_full_screen_subpage() {
    let (adapter, clock) = headless(393, 852);
    let preview = AndroidPreview::new().unwrap();
    let view = preview.global::<MobileView>();
    let data = preview.global::<MobileData>();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    preview
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    preview
        .global::<MobileActions>()
        .on_request(move |intent, subject, _| {
            recorded.borrow_mut().push((intent, subject.to_string()));
        });
    preview.global::<UiGeometry>().set_enabled(true);
    preview.show().unwrap();
    let render = |w: u32, h: u32| {
        adapter.set_size(slint::PhysicalSize::new(w, h));
        advance(&clock, Duration::from_millis(300));
        targets.borrow_mut().clear();
        let geometry = preview.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, w as usize, h as usize);
        advance(&clock, Duration::ZERO);
    };

    // Phone: opening a network tool then invoking top-bar back must return to the tool menu,
    // not jump out of the Network Diagnostics page.
    view.set_page(6);
    data.set_network_tool(1);
    view.set_network_open(true);
    render(393, 852);
    events.borrow_mut().clear();
    let back = targets.borrow()["mobile-header-back"].clone();
    let pos = LogicalPosition::new(back[0] + back[2] / 2., back[1] + back[3] / 2.);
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
        preview.window().dispatch_event(event);
    }
    render(393, 852);
    assert_eq!(view.get_page(), 6);
    assert!(!view.get_network_open());
    assert!(
        events
            .borrow()
            .iter()
            .any(|(intent, _)| *intent == MobileIntent::ProbeCancel)
    );

    // Tablet: Fake-IP exclusions (detail == 14) must open as a full-screen subpage matching
    // Appearance/Applications, rather than a narrow right-side pane.
    view.set_page(9);
    view.set_detail(14);
    render(1024, 768);
    assert!(
        targets.borrow().contains_key("mobile-header-back"),
        "tablet Fake-IP subpage must show unified header back button"
    );
    preview.hide().unwrap();
}

#[test]
fn android_settings_navigation_tracks_scroll_in_single_and_two_column_layouts() {
    let (adapter, clock) = headless(393, 852);
    let probe = AndroidSettingsProbe::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.show().unwrap();
    let render = |w: u32, h: u32| {
        adapter.set_size(slint::PhysicalSize::new(w, h));
        advance(&clock, Duration::from_millis(300));
        targets.borrow_mut().clear();
        let geometry = probe.global::<UiGeometry>();
        geometry.set_revision(geometry.get_revision().wrapping_add(1));
        frame(&adapter, w as usize, h as usize);
        advance(&clock, Duration::ZERO);
    };

    // Narrow phone keeps the quick navigation bar hidden.
    render(393, 852);
    assert!(!targets.borrow().contains_key("settings-section:0"));

    // Single-column wide viewport: scrolling updates active-section across all 6 sections.
    probe.set_scroll_y(0.);
    render(620, 600);
    assert!(targets.borrow().contains_key("settings-section:0"));
    assert_eq!(probe.get_active_section(), 0);
    for (delta_y, expected) in [
        (-72., vec![0, 1, 2, 3, 4, 5]),
        (72., vec![5, 4, 3, 2, 1, 0]),
    ] {
        let mut visited = vec![probe.get_active_section()];
        for _ in 0..80 {
            let previous = probe.get_scroll_y();
            probe.window().dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(310., 320.),
                delta_x: 0.,
                delta_y,
            });
            advance(&clock, Duration::from_millis(40));
            frame(&adapter, 620, 600);
            let active = probe.get_active_section();
            if active != *visited.last().unwrap() {
                visited.push(active);
            }
            if probe.get_scroll_y() == previous {
                break;
            }
        }
        assert_eq!(visited, expected, "single-column scroll delta={delta_y}");
    }

    // Two-column tablet viewport: scrolling tracks the active column rather than staying fixed.
    probe.set_scroll_y(0.);
    render(960, 560);
    assert_eq!(probe.get_active_section(), 0);
    let mut left_visited = vec![probe.get_active_section()];
    for _ in 0..60 {
        let previous = probe.get_scroll_y();
        probe.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(300., 320.),
            delta_x: 0.,
            delta_y: -72.,
        });
        advance(&clock, Duration::from_millis(40));
        frame(&adapter, 960, 560);
        let active = probe.get_active_section();
        if active != *left_visited.last().unwrap() {
            left_visited.push(active);
        }
        if probe.get_scroll_y() == previous {
            break;
        }
    }
    assert_eq!(left_visited, vec![0, 1, 2], "two-column left track");

    // Clicking a right-column section switches tracking to the right column [3, 4, 5].
    let appearance_btn = targets.borrow()["settings-section:3"].clone();
    let pos = LogicalPosition::new(
        appearance_btn[0] + appearance_btn[2] / 2.,
        appearance_btn[1] + appearance_btn[3] / 2.,
    );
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
        probe.window().dispatch_event(event);
    }
    render(960, 560);
    assert_eq!(probe.get_active_section(), 3);
    let mut right_visited = vec![probe.get_active_section()];
    for _ in 0..60 {
        let previous = probe.get_scroll_y();
        probe.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(700., 320.),
            delta_x: 0.,
            delta_y: -72.,
        });
        advance(&clock, Duration::from_millis(40));
        frame(&adapter, 960, 560);
        let active = probe.get_active_section();
        if active != *right_visited.last().unwrap() {
            right_visited.push(active);
        }
        if probe.get_scroll_y() == previous {
            break;
        }
    }
    assert_eq!(right_visited, vec![3, 4, 5], "two-column right track");
    probe.hide().unwrap();
}

#[test]
fn turning_off_the_sharing_password_waits_three_seconds() {
    let (adapter, clock) = headless(393, 852);
    let probe = AndroidPreview::new().unwrap();
    let confirm = Rc::new(RefCell::new(Vec::<f32>::new()));
    let observed = confirm.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            if key == "mobile-modal-confirm" {
                *observed.borrow_mut() = bounds.iter().collect();
            }
        });
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, value, _| {
            recorded.borrow_mut().push((intent, value.to_string()));
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.set_preview_page(9);
    probe.show().unwrap();
    let click = || {
        for _ in 0..2 {
            let geometry = probe.global::<UiGeometry>();
            geometry.set_revision(geometry.get_revision().wrapping_add(1));
            advance(&clock, Duration::from_millis(300));
            frame(&adapter, 393, 852);
        }
        let bounds = confirm.borrow().clone();
        let position = LogicalPosition::new(bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
        probe.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        advance(&clock, Duration::from_millis(50));
        probe.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    };
    let wait = || {
        for _ in 0..4 {
            advance(&clock, Duration::from_millis(1000));
            frame(&adapter, 393, 852);
        }
    };
    // Reopening the dialog must restart the wait.
    for _ in 0..2 {
        probe.global::<MobileView>().set_detail(21);
        frame(&adapter, 393, 852);
        events.borrow_mut().clear();
        click();
        assert!(events.borrow().is_empty());
        assert_eq!(probe.global::<MobileView>().get_detail(), 21);
        wait();
        click();
        assert_eq!(
            *events.borrow(),
            [(MobileIntent::LanAuth, "false".to_string())]
        );
        assert_eq!(probe.global::<MobileView>().get_detail(), 22);
        advance(&clock, Duration::from_millis(500));
        frame(&adapter, 393, 852);
    }
}

#[test]
fn tailscale_offers_the_action_that_fits_its_state() {
    let (adapter, clock) = headless(393, 852);
    let probe = AndroidPreview::new().unwrap();
    let targets = Rc::new(RefCell::new(
        std::collections::BTreeMap::<String, Vec<f32>>::new(),
    ));
    let observed = targets.clone();
    probe
        .global::<UiGeometry>()
        .on_measured(move |key, bounds| {
            observed
                .borrow_mut()
                .insert(key.to_string(), bounds.iter().collect());
        });
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    probe
        .global::<MobileActions>()
        .on_request(move |intent, value, _| {
            recorded.borrow_mut().push((intent, value.to_string()));
        });
    probe.global::<UiGeometry>().set_enabled(true);
    probe.set_preview_page(9);
    probe.show().unwrap();
    probe.global::<MobileView>().set_detail(23);
    let data = probe.global::<AndroidData>();
    let render = || {
        for _ in 0..2 {
            advance(&clock, Duration::from_millis(300));
            frame(&adapter, 393, 852);
            targets.borrow_mut().clear();
            let geometry = probe.global::<UiGeometry>();
            geometry.set_revision(geometry.get_revision().wrapping_add(1));
            frame(&adapter, 393, 852);
        }
    };
    let click = |key: &str| {
        let bounds = targets.borrow()[key].clone();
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
            probe.window().dispatch_event(event);
            advance(&clock, Duration::from_millis(50));
        }
    };
    for (state, login, logout) in [
        ("starting", false, false),
        ("failed", false, false),
        ("login", true, false),
        ("approval", false, true),
        ("connected", false, true),
    ] {
        data.set_tailscale_state(state.into());
        render();
        assert_eq!(
            targets.borrow().contains_key("tailscale-login"),
            login,
            "{state}"
        );
        assert_eq!(
            targets.borrow().contains_key("tailscale-logout"),
            logout,
            "{state}"
        );
    }
    events.borrow_mut().clear();
    click("tailscale-logout");
    data.set_tailscale_state("login".into());
    render();
    click("tailscale-login");
    assert_eq!(
        *events.borrow(),
        [
            (MobileIntent::TailscaleLogout, String::new()),
            (MobileIntent::TailscaleLogin, String::new()),
        ]
    );
    // Protection pauses Tailscale and locks its controls.
    probe.global::<MobileData>().set_protected(true);
    render();
    assert!(!targets.borrow().contains_key("tailscale-login"));
    probe.hide().unwrap();
}
