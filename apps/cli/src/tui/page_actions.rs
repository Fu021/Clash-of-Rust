use super::{
    form::{self, Form},
    input::Key,
    model::{Page, State},
    render::BodyLine,
};
use clash_client_core::config::Language;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PageAction {
    AddProfile,
    EditProfile,
    UpdateProfile,
    RemoveProfile,
    UpdateProfiles,
    ProfileSource,
    GlobalOverride,
    TestSelection,
    TestNode,
    TestAll,
    CloseConnection,
    CloseAll,
    Diagnose,
    Logs,
    GeoStatus,
    GeoUpdate,
    CoreList,
    CoreUse,
    CoreUpdate,
    Autostart,
}

impl PageAction {
    fn key(self) -> char {
        match self {
            Self::AddProfile => 'a',
            Self::EditProfile => 'e',
            Self::UpdateProfile => 'u',
            Self::RemoveProfile | Self::CloseConnection => 'x',
            Self::UpdateProfiles => 'U',
            Self::ProfileSource => 's',
            Self::GlobalOverride => 'o',
            Self::TestSelection => 't',
            Self::TestNode => 'n',
            Self::TestAll => 'T',
            Self::CloseAll => 'X',
            Self::Diagnose => 'd',
            Self::Logs => 'l',
            Self::GeoStatus => 'i',
            Self::GeoUpdate => 'u',
            Self::CoreList => 'm',
            Self::CoreUse => 'v',
            Self::CoreUpdate => 'U',
            Self::Autostart => 'a',
        }
    }

    pub fn title(self, language: Language, group: bool) -> &'static str {
        let (zh, en) = match self {
            Self::AddProfile => ("新增订阅", "Add subscription"),
            Self::EditProfile => ("编辑订阅", "Edit subscription"),
            Self::UpdateProfile => ("更新订阅", "Update subscription"),
            Self::RemoveProfile => ("删除订阅", "Delete subscription"),
            Self::UpdateProfiles => ("更新全部订阅", "Update all subscriptions"),
            Self::ProfileSource => ("查看源码", "View YAML"),
            Self::GlobalOverride => ("全局覆写", "Global override"),
            Self::TestSelection if group => ("测当前组", "Test current group"),
            Self::TestSelection => ("测所选组", "Test selected group"),
            Self::TestNode => ("测所选节点", "Test selected node"),
            Self::TestAll => ("测全部节点", "Test all nodes"),
            Self::CloseConnection => ("关闭连接", "Close connection"),
            Self::CloseAll => ("关闭全部连接", "Close all connections"),
            Self::Diagnose => ("诊断", "Diagnostics"),
            Self::Logs => ("日志", "Logs"),
            Self::GeoStatus => ("Geo 状态", "Geo status"),
            Self::GeoUpdate => ("更新 Geo", "Update Geo"),
            Self::CoreList => ("内核版本", "Core versions"),
            Self::CoreUse => ("切换内核", "Switch core"),
            Self::CoreUpdate => ("更新内核", "Update core"),
            Self::Autostart => ("自启动", "Autostart"),
        };
        language.text(zh, en)
    }

    fn command(self) -> &'static str {
        match self {
            Self::AddProfile => "profile add",
            Self::EditProfile => "profile edit",
            Self::UpdateProfile | Self::UpdateProfiles => "profile update",
            Self::RemoveProfile => "profile remove",
            Self::ProfileSource => "profile source",
            Self::GlobalOverride => unreachable!("opens the YAML editor directly"),
            Self::TestSelection | Self::TestNode | Self::TestAll => "node test",
            Self::CloseConnection | Self::CloseAll => "connection close",
            Self::Diagnose => "diagnose",
            Self::Logs => "logs",
            Self::GeoStatus => "geo status",
            Self::GeoUpdate => "geo update",
            Self::CoreList => "core list",
            Self::CoreUse => "core use",
            Self::CoreUpdate => "core update",
            Self::Autostart => "autostart",
        }
    }

    pub fn saves_profile(self) -> bool {
        matches!(
            self,
            Self::AddProfile | Self::EditProfile | Self::UpdateProfile | Self::RemoveProfile
        )
    }

    pub fn open(self, state: &State) -> Form {
        let language = state.language;
        let mut form = Form::new_in(
            form::commands()
                .find(|spec| spec.path == self.command())
                .unwrap(),
            language,
        );
        let items = state.items();
        let selected = items.get(state.selected).copied();
        let mut target = None;
        let mut lock = |index: usize, value: &str| {
            form.fields[index].value = value.into();
            form.fields[index].locked = true;
        };
        match self {
            Self::EditProfile | Self::UpdateProfile | Self::RemoveProfile | Self::ProfileSource => {
                let id = selected.unwrap();
                let poll = state.poll.as_ref().unwrap();
                let profile = poll
                    .meta
                    .profiles
                    .iter()
                    .find(|profile| profile.id == id)
                    .unwrap();
                target = Some(profile.display_name(language).into());
                lock(0, id);
                if self == Self::UpdateProfile {
                    lock(1, "");
                }
            }
            Self::UpdateProfiles | Self::TestAll | Self::CloseAll => {
                let option = if self == Self::TestAll { 2 } else { 1 };
                lock(0, "");
                if self == Self::TestAll {
                    lock(1, "");
                }
                lock(option, "true");
            }
            Self::TestSelection => {
                let group = state.group.as_deref().or(selected).unwrap();
                target = Some(group.into());
                lock(0, "");
                lock(1, group);
                lock(2, "");
            }
            Self::TestNode => {
                let node = selected.unwrap();
                target = Some(node.into());
                lock(0, node);
                lock(1, "");
                lock(2, "");
            }
            Self::CloseConnection => {
                let id = state.connection.as_deref().or(selected).unwrap();
                target = Some(
                    state
                        .poll
                        .as_ref()
                        .and_then(|poll| {
                            poll.snapshot
                                .connections
                                .connections
                                .iter()
                                .find(|connection| connection.id.as_ref() == id)
                        })
                        .map(clash_client_core::connection::name)
                        .filter(|name| !name.is_empty())
                        .unwrap_or(id)
                        .into(),
                );
                lock(0, id);
                lock(1, "");
            }
            _ => {}
        }
        match self {
            Self::AddProfile => {
                form.fields[0].label = language.text("名称（必填）", "Name (required)").into();
                form.fields[1].label = language
                    .text(
                        "订阅网址或本地 YAML 路径（必填）",
                        "Subscription URL or local YAML path (required)",
                    )
                    .into();
            }
            Self::EditProfile => {
                form.fields[1].label = language
                    .text("新名称（选填）", "New name (optional)")
                    .into();
                form.fields[2].label = language
                    .text(
                        "新网址或本地 YAML 路径（选填）",
                        "New URL or local YAML path (optional)",
                    )
                    .into();
            }
            Self::ProfileSource => form.fields[1].value = "original".into(),
            Self::CoreUse => {
                form.fields[0].label = language
                    .text(
                        "版本号，或 auto（最新）、bundled（内置）",
                        "Version, or auto (newest) or bundled",
                    )
                    .into();
            }
            Self::Autostart => {
                form.fields[0].label = language.text("自启动", "Autostart").into();
                form.fields[0].choices = [
                    ("", language.text("查看状态", "Show status")),
                    ("off", language.text("关闭", "Off")),
                    ("login", language.text("登录后启动", "At login")),
                    ("boot", language.text("开机即启动", "At boot")),
                ]
                .into_iter()
                .filter(|(value, _)| {
                    *value != "boot" || clash_client_runtime::platform::Autostart::BOOT_SUPPORTED
                })
                .map(|(value, label)| (value.into(), label.into()))
                .collect();
            }
            _ => {}
        }
        form.selected = form
            .fields
            .iter()
            .position(|field| !field.locked)
            .unwrap_or(form.fields.len());
        if matches!(self, Self::Diagnose | Self::Logs) {
            form.selected = form.fields.len();
        }
        form.page_action = Some((self, target, state.group.is_some()));
        form
    }
}

fn actions(state: &State) -> Vec<PageAction> {
    use PageAction::*;
    let protected = state
        .poll
        .as_ref()
        .is_some_and(|poll| poll.meta.settings.claude_protection.is_some());
    let running = state
        .poll
        .as_ref()
        .is_some_and(|poll| poll.snapshot.running);
    let mut actions = Vec::new();
    match state.page {
        Page::Profiles => {
            if !protected {
                actions.push(AddProfile);
            }
            if let Some(id) = state.items().get(state.selected)
                && let Some(profile) = state
                    .poll
                    .as_ref()
                    .and_then(|poll| poll.meta.profiles.iter().find(|profile| profile.id == *id))
            {
                if !protected && !profile.is_default() && state.error.is_none() {
                    actions.extend([EditProfile, UpdateProfile, RemoveProfile]);
                }
                actions.push(ProfileSource);
            }
            if !protected
                && state.error.is_none()
                && state.poll.as_ref().is_some_and(|poll| {
                    poll.meta
                        .profiles
                        .iter()
                        .filter(|profile| !profile.is_default())
                        .take(2)
                        .count()
                        > 1
                })
            {
                actions.push(UpdateProfiles);
            }
            if !protected {
                actions.push(GlobalOverride);
            }
        }
        Page::Nodes if running && state.error.is_none() => {
            if state.group.is_some() || !state.items().is_empty() {
                actions.push(TestSelection);
            }
            if state.group.is_some() && !state.items().is_empty() {
                actions.push(TestNode);
            }
            actions.push(TestAll);
        }
        Page::Connections if !protected && state.error.is_none() => {
            if state.connection.is_some() || !state.items().is_empty() {
                actions.push(CloseConnection);
            }
            if state.connection.is_none()
                && state
                    .poll
                    .as_ref()
                    .is_some_and(|poll| !poll.snapshot.connections.connections.is_empty())
            {
                actions.push(CloseAll);
            }
        }
        Page::Network => actions.extend([Diagnose, Logs]),
        Page::Settings => {
            actions.push(GeoStatus);
            if !protected {
                actions.push(GeoUpdate);
            }
            actions.push(CoreList);
            if !protected {
                actions.extend([CoreUse, CoreUpdate, Autostart]);
            }
        }
        _ => {}
    }
    actions
}

pub(super) fn shortcut(state: &State, key: &Key) -> Option<PageAction> {
    let Key::Char(key) = key else {
        return None;
    };
    actions(state)
        .into_iter()
        .find(|action| action.key() == *key)
}

pub(super) fn toolbar(state: &State, width: usize) -> Vec<BodyLine> {
    if width <= 2 {
        return Vec::new();
    }
    let text = actions(state)
        .into_iter()
        .map(|action| {
            let title = action.title(state.language, state.group.is_some());
            let label = super::render::fit(title, width - 2);
            format!("{} {}", action.key(), label.trim_end())
        })
        .collect::<Vec<_>>()
        .join(" · ");
    super::render::shortcut_lines(&text, width)
}
