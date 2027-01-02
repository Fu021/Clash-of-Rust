use super::form::{self, Form};
use super::model::Page;
use crate::messages;
use anyhow::{Context, Result, ensure};
use clash_client_core::cores::{CoreStatus, Selection};
use clash_client_core::{
    config::{Language, LanguagePreference},
    proxy_order::NodeSort,
};
use clash_client_runtime::control::{Command, Poll, Remote};
use clash_client_runtime::engine::ProxyMode;
use clash_client_runtime::platform::Autostart;
use serde_json::{Value, json};

pub(super) const KEYS: &[&str] = &[
    "run_mode",
    "proxy_mode",
    "claude_protection",
    "autostart",
    "tui_node_sort",
    "language",
    "hardware_acceleration",
    "mixed_port",
    "lan_sharing",
    "lan_proxy_when_off",
    "lan_port",
    "lan_password_required",
    "lan_username",
    "lan_password",
    "dns_override",
    "fake_ip",
    "fake_ip_exclusions",
    "ipv6",
    "udp",
    "core_version",
    "core_update",
    "update_prereleases",
    "geo_data",
    "update_check_interval_minutes",
    "mihomo_update_interval_minutes",
    "delay_interval_minutes",
    "subscription_update_interval_minutes",
];

pub(super) const RULE_KEYS: &[&str] = &[
    "shortcut_ads",
    "shortcut_private_domain",
    "shortcut_private_ip",
    "shortcut_cn_domain",
    "shortcut_cn_ip",
];

const NETWORK_KEYS: &[&str] = &[
    "mixed_port",
    "lan_sharing",
    "lan_proxy_when_off",
    "lan_port",
    "lan_password_required",
    "lan_username",
    "lan_password",
    "dns_override",
    "fake_ip",
    "fake_ip_exclusions",
    "fake_ip_disabled_defaults",
    "ipv6",
    "udp",
];

pub(super) fn category(key: &str, language: Language) -> &'static str {
    match key {
        "run_mode"
        | "proxy_mode"
        | "claude_protection"
        | "autostart"
        | "tui_node_sort"
        | "language"
        | "hardware_acceleration" => messages::tui_settings_category_general(language),
        key if NETWORK_KEYS.contains(&key) => messages::tui_settings_category_network(language),
        "core_version" | "core_update" => messages::tui_settings_category_core(language),
        "update_prereleases" | "geo_data" => messages::tui_settings_category_updates(language),
        "active_profile" => messages::tui_settings_category_subscriptions(language),
        key if key.starts_with("shortcut_") => {
            messages::tui_settings_category_rule_shortcuts(language)
        }
        _ => messages::tui_settings_category_scheduled_tasks(language),
    }
}

pub(super) fn matches_query(key: &str, query: &str, language: Language) -> bool {
    let category = category(key, language);
    [
        key,
        title(key, language),
        category,
        if NETWORK_KEYS.contains(&key) {
            "DNS"
        } else {
            ""
        },
    ]
    .iter()
    .any(|value| value.to_lowercase().contains(query))
}

/// Settings that live outside the saved configuration, read while the settings
/// page is open.
#[derive(Clone)]
pub(super) struct System {
    /// Absent when reading failed.
    pub autostart: Option<Autostart>,
    pub core: Option<CoreStatus>,
    sampled: std::time::Instant,
}

impl System {
    pub fn new(autostart: Option<Autostart>, core: Option<CoreStatus>) -> Self {
        Self {
            autostart,
            core,
            sampled: std::time::Instant::now(),
        }
    }

    pub fn demo() -> Self {
        Self::new(
            Some(Autostart::Off),
            Some(CoreStatus {
                bundled_version: Some("v1.19.36".into()),
                selection: Selection::Auto,
                active_download: None,
                versions: Vec::new(),
            }),
        )
    }
}

pub(super) async fn read_system(remote: &Remote, cached: Option<System>) -> System {
    #[derive(serde::Deserialize)]
    struct Startup {
        mode: Autostart,
    }
    #[derive(serde::Deserialize)]
    struct Core {
        status: CoreStatus,
    }
    if let Some(cached) =
        cached.filter(|cached| cached.sampled.elapsed() < std::time::Duration::from_secs(5))
    {
        return cached;
    }
    let startup = remote.request::<Startup>(Command::Autostart {
        enabled: None,
        boot: false,
    });
    let core = remote.request::<Core>(Command::MihomoStatus);
    let (startup, core) = tokio::join!(startup, core);
    System::new(
        startup.ok().map(|startup| startup.mode),
        core.ok().map(|core| core.status),
    )
}

fn autostart_label(mode: Autostart, language: Language) -> &'static str {
    match mode {
        Autostart::Login if Autostart::BOOT_SUPPORTED => {
            messages::tui_settings_autostart_login(language)
        }
        Autostart::Boot => messages::tui_settings_autostart_boot(language),
        mode => enabled_label(mode != Autostart::Off, language),
    }
}

/// The value shown in the list, wherever it is kept.
pub(super) fn current(state: &super::model::State, key: &str) -> String {
    let language = state.language;
    let Some(poll) = &state.poll else {
        return messages::tui_settings_disconnected(language).into();
    };
    let system = state.system.as_ref();
    let unread = || match system {
        Some(_) => messages::tui_settings_unavailable(language).into(),
        None => messages::tui_settings_reading(language).into(),
    };
    match key {
        "autostart" => system
            .and_then(|system| system.autostart)
            .map_or_else(unread, |mode| autostart_label(mode, language).into()),
        "core_version" => system
            .and_then(|system| system.core.as_ref())
            .map_or_else(unread, |core| core.display_status(language)),
        _ => display(poll, key, language),
    }
}

/// Entries that run a command instead of holding a value.
pub(super) fn action(key: &str) -> Option<super::page_actions::PageAction> {
    match key {
        "core_update" => Some(super::page_actions::PageAction::CoreUpdate),
        "geo_data" => Some(super::page_actions::PageAction::GeoUpdate),
        _ => None,
    }
}

/// Everything here is refused during protection; say so before opening a form.
pub(super) fn locked(poll: &Poll, key: &str) -> Result<()> {
    if matches!(key, "autostart" | "core_version") || action(key).is_some() {
        poll.meta.settings.require_mutable()?;
    }
    Ok(())
}

fn system_form(state: &super::model::State, key: &str) -> Result<Form> {
    let language = state.language;
    let system = state
        .system
        .as_ref()
        .context(messages::tui_settings_reading(language))?;
    let (path, value, choices) = if key == "autostart" {
        let mode = system
            .autostart
            .context(messages::tui_settings_unavailable(language))?;
        let modes = [Autostart::Off, Autostart::Login, Autostart::Boot];
        let choices = modes
            .into_iter()
            .filter(|mode| *mode != Autostart::Boot || Autostart::BOOT_SUPPORTED)
            .map(|mode| {
                (
                    startup_value(mode).into(),
                    autostart_label(mode, language).into(),
                )
            })
            .collect();
        ("autostart", startup_value(mode).to_owned(), choices)
    } else {
        let core = system
            .core
            .as_ref()
            .context(messages::tui_settings_unavailable(language))?;
        let mut choices = vec![(
            Selection::Auto.as_str().to_owned(),
            messages::tui_settings_core_auto(language).to_owned(),
        )];
        choices.extend(
            core.versions
                .iter()
                .map(|version| (version.tag.clone(), version.tag.clone())),
        );
        if let Some(version) = &core.bundled_version {
            choices.push((
                Selection::Bundled.as_str().to_owned(),
                messages::tui_settings_core_bundled(language, version),
            ));
        }
        ("core use", core.selection.as_str().to_owned(), choices)
    };
    let mut form = Form::new_in(
        form::commands().find(|spec| spec.path == path).unwrap(),
        language,
    );
    form.fields.truncate(1);
    form.fields[0].label = messages::tui_settings_value(language).into();
    form.fields[0].value = value;
    form.fields[0].choices = choices;
    form.setting = Some(key.into());
    Ok(form)
}

/// The word that the `autostart` command documents on this platform.
fn startup_value(mode: Autostart) -> &'static str {
    match mode {
        Autostart::Login if !Autostart::BOOT_SUPPORTED => "on",
        mode => mode.name(),
    }
}

pub(super) fn open_in(state: &super::model::State, key: &str) -> Result<Form> {
    if matches!(key, "autostart" | "core_version") {
        return system_form(state, key);
    }
    open(
        state
            .poll
            .as_ref()
            .context(messages::tui_settings_disconnected(state.language))?,
        key,
        state.language,
    )
}

struct Shortcut {
    setting: &'static str,
    command: &'static str,
    title: fn(Language) -> &'static str,
}

const SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        setting: "shortcut_ads",
        command: "ads",
        title: messages::tui_settings_shortcut_ads,
    },
    Shortcut {
        setting: "shortcut_private_domain",
        command: "private-domain",
        title: messages::tui_settings_shortcut_private_domain,
    },
    Shortcut {
        setting: "shortcut_private_ip",
        command: "private-ip",
        title: messages::tui_settings_shortcut_private_ip,
    },
    Shortcut {
        setting: "shortcut_cn_domain",
        command: "cn-domain",
        title: messages::tui_settings_shortcut_cn_domain,
    },
    Shortcut {
        setting: "shortcut_cn_ip",
        command: "cn-ip",
        title: messages::tui_settings_shortcut_cn_ip,
    },
];

pub(super) fn title(key: &str, language: Language) -> &str {
    SHORTCUTS
        .iter()
        .find(|shortcut| shortcut.setting == key)
        .map_or_else(
            || form::setting_title(key, language),
            |shortcut| (shortcut.title)(language),
        )
}

pub(super) fn language_display(preference: LanguagePreference, language: Language) -> &'static str {
    preference.explicit().map_or_else(
        || clash_client_core::messages::settings_language_follow_system(language),
        Language::native_name,
    )
}

pub(super) fn language_form(preference: LanguagePreference, language: Language) -> Form {
    let mut form = Form::setting("language", &json!(preference.tag()), language);
    form.fields[1].choices = LanguagePreference::TAGS
        .iter()
        .filter_map(|tag| LanguagePreference::from_tag(tag))
        .map(|choice| {
            (
                choice.tag().into(),
                language_display(choice, language).into(),
            )
        })
        .collect();
    form
}

fn enabled_label(enabled: bool, language: Language) -> &'static str {
    if enabled {
        messages::tui_settings_enabled(language)
    } else {
        messages::tui_settings_disabled(language)
    }
}

fn proxy_mode_label(mode: ProxyMode, language: Language) -> &'static str {
    match mode {
        ProxyMode::Off => enabled_label(false, language),
        ProxyMode::System => messages::tui_settings_system_proxy(language),
        ProxyMode::Tun => "TUN",
    }
}

fn routing_mode_label(mode: &str, language: Language) -> &str {
    match mode {
        "rule" => messages::tui_settings_mode_rule(language),
        "global" => messages::tui_settings_mode_global(language),
        "direct" => messages::tui_settings_mode_direct(language),
        _ => mode,
    }
}

pub(super) fn value(poll: &Poll, key: &str, language: Language) -> Value {
    if let Some(index) = SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.setting == key)
    {
        json!(
            poll.meta
                .profiles
                .iter()
                .find(|profile| Some(&profile.id) == poll.meta.settings.active_profile.as_ref())
                .is_some_and(|profile| {
                    clash_client_core::rule_manager::ProfileRules::for_profile(
                        &poll.meta.settings,
                        &profile.id,
                        profile.builtin,
                    )
                    .enabled[index]
                })
        )
    } else {
        match key {
            "proxy_mode" => json!(poll.snapshot.proxy_mode()),
            "run_mode" if !poll.snapshot.mode.is_empty() => json!(poll.snapshot.mode),
            "fake_ip" => json!(poll.meta.settings.fake_ip_enabled()),
            _ => form::setting_value(&poll.meta.settings, key, language),
        }
    }
}

pub(super) fn display(poll: &Poll, key: &str, language: Language) -> String {
    if key.starts_with("shortcut_")
        && !poll.meta.profiles.iter().any(|profile| {
            Some(&profile.id) == poll.meta.settings.active_profile.as_ref() && !profile.builtin
        })
    {
        return messages::tui_settings_shortcut_unavailable(language).into();
    }
    let value = value(poll, key, language);
    match key {
        "core_update" => messages::tui_settings_core_update(language).into(),
        "geo_data" => {
            clash_client_core::geodata::localize_status(&poll.meta.geo.display_status(), language)
                .replace('\n', " · ")
        }
        "active_profile" => poll
            .meta
            .profiles
            .iter()
            .find(|profile| Some(&profile.id) == poll.meta.settings.active_profile.as_ref())
            .map_or_else(
                || messages::tui_settings_profile_none(language).into(),
                |profile| profile.display_name(language).into(),
            ),
        "tui_node_sort" => node_sort_label(poll.meta.settings.tui_node_sort, language).into(),
        "language" => language_display(poll.meta.settings.language, language).into(),
        "fake_ip" if !poll.meta.settings.dns_override => {
            messages::tui_settings_fake_ip_disabled(language).into()
        }
        "fake_ip_exclusions" => {
            let custom = poll.meta.settings.fake_ip_exclusions.len();
            let active = poll.meta.settings.fake_ip_exclusion_entries().len();
            messages::tui_fake_ip_custom_count(language, active, custom)
        }
        "fake_ip_disabled_defaults" => {
            let disabled = poll.meta.settings.fake_ip_disabled_defaults.len();
            let defaults = clash_client_core::config::DEFAULT_FAKE_IP_EXCLUSIONS.len();
            messages::tui_fake_ip_disabled_count(language, defaults, disabled)
        }
        "lan_password" if poll.meta.settings.lan_password.is_empty() => {
            messages::tui_settings_lan_password_unset(language).into()
        }
        "lan_proxy_when_off"
            if poll.meta.settings.lan_proxy_when_off && !poll.meta.settings.lan_sharing =>
        {
            messages::tui_settings_lan_proxy_when_off_inactive(language).into()
        }
        "run_mode" => routing_mode_label(value.as_str().unwrap_or(""), language).into(),
        "proxy_mode" => {
            let actual = poll.snapshot.proxy_mode();
            let label = |mode| proxy_mode_label(mode, language);
            if actual == poll.meta.settings.proxy_mode {
                match actual {
                    ProxyMode::Off if poll.meta.settings.routes_direct() => {
                        enabled_label(false, language)
                    }
                    ProxyMode::Off if poll.meta.settings.lan_keeps_proxy() => {
                        messages::tui_settings_proxy_lan_only(language)
                    }
                    ProxyMode::Off if poll.snapshot.running => {
                        messages::output_value_proxy_off(language)
                    }
                    mode => label(mode),
                }
                .into()
            } else {
                let current = label(actual);
                let preferred = label(poll.meta.settings.proxy_mode);
                messages::tui_proxy_startup_preference(language, current, preferred)
            }
        }
        _ => match value {
            Value::Bool(enabled) => enabled_label(enabled, language).into(),
            Value::String(value) => value,
            other => other.to_string(),
        },
    }
}

fn node_sort_label(sort: NodeSort, language: Language) -> &'static str {
    match sort {
        NodeSort::Original => messages::tui_node_sort_original(language),
        NodeSort::Name => messages::tui_node_sort_name(language),
        NodeSort::LatencyAscending => messages::tui_node_sort_latency_ascending(language),
        NodeSort::LatencyDescending => messages::tui_node_sort_latency_descending(language),
    }
}

pub(super) fn hint(key: &str, language: Language) -> &'static str {
    match key {
        "proxy_mode" | "claude_protection" => messages::tui_settings_hint_authorize(language),
        "autostart" if !Autostart::BOOT_SUPPORTED => messages::tui_settings_hint_edit(language),
        "autostart" => messages::tui_settings_hint_autostart(language),
        "core_version" => messages::tui_settings_hint_core(language),
        "mihomo_update_interval_minutes" => messages::tui_settings_hint_core_interval(language),
        "active_profile" => messages::tui_settings_hint_profile(language),
        "fake_ip_exclusions" => messages::tui_settings_hint_exclusions(language),
        "fake_ip" => messages::tui_settings_hint_fake_ip(language),
        "lan_proxy_when_off" => messages::tui_settings_hint_lan_proxy_when_off(language),
        "tui_node_sort" => messages::tui_settings_hint_node_sort(language),
        "language" => "",
        key if key.starts_with("shortcut_") => messages::tui_settings_hint_shortcut(language),
        _ => messages::tui_settings_hint_edit(language),
    }
}

pub(super) fn apply_saved_language(
    state: &mut super::model::State,
    poll: &Poll,
    key: Option<&str>,
    args: &mut crate::args::Args,
) {
    if key != Some("language") {
        return;
    }
    apply_language(state, poll.meta.settings.language, args);
}

pub(super) fn apply_language(
    state: &mut super::model::State,
    preference: LanguagePreference,
    args: &mut crate::args::Args,
) {
    state.language_preference = preference;
    state.set_language(preference.resolve_desktop());
    set_session_language(args, state.language);
}

pub(super) fn set_session_language(args: &mut crate::args::Args, language: Language) {
    args.options.insert("lang".into(), language.tag().into());
}

pub(super) fn sync_language(
    state: &mut super::model::State,
    args: &mut crate::args::Args,
    follow_preference: bool,
    width: usize,
) -> bool {
    if !follow_preference
        || state.form.is_some()
        || state.language == state.language_preference.resolve_desktop()
    {
        return false;
    }
    apply_language(state, state.language_preference, args);
    if state.page == Page::Network {
        super::network::relocalize_result(state, width);
    }
    true
}

fn choices(form: &mut Form, index: usize, values: &[(&str, &str)]) {
    form.fields[index].choices = values
        .iter()
        .map(|(value, title)| ((*value).into(), (*title).into()))
        .collect();
}

pub(super) fn open(poll: &Poll, key: &str, language: Language) -> Result<Form> {
    ensure!(
        (KEYS.contains(&key) && key != "fake_ip_exclusions")
            || RULE_KEYS.contains(&key)
            || key == "active_profile",
        "{}",
        messages::tui_settings_use_command(language)
    );
    if key == "language" {
        return Ok(language_form(poll.meta.settings.language, language));
    }
    let value = value(poll, key, language);
    let mut form = Form::setting(key, &value, language);
    let off = enabled_label(false, language);
    let on = enabled_label(true, language);
    match key {
        "run_mode" | "proxy_mode" | "claude_protection" | "active_profile" => {
            let path = match key {
                "run_mode" => "mode",
                "proxy_mode" => "proxy",
                "claude_protection" => "claude protect",
                _ => "profile use",
            };
            form = Form::new_in(
                form::commands().find(|spec| spec.path == path).unwrap(),
                language,
            );
            form.fields.truncate(1);
            form.fields[0].label = messages::tui_settings_value(language).into();
            form.setting = Some(key.into());
            match key {
                "run_mode" => {
                    form.fields[0].value = value
                        .as_str()
                        .context(messages::tui_settings_invalid_routing_mode(language))?
                        .into();
                    choices(
                        &mut form,
                        0,
                        &["rule", "global", "direct"]
                            .map(|mode| (mode, routing_mode_label(mode, language))),
                    );
                }
                "proxy_mode" => {
                    form.fields[0].value = value
                        .as_str()
                        .context(messages::tui_settings_invalid_proxy_mode(language))?
                        .into();
                    choices(
                        &mut form,
                        0,
                        &[
                            ("off", off),
                            ("system", proxy_mode_label(ProxyMode::System, language)),
                            ("tun", "TUN"),
                        ],
                    );
                }
                "claude_protection" => {
                    form.fields[0].value = if poll.meta.settings.claude_protection.is_some() {
                        "on"
                    } else {
                        "off"
                    }
                    .into();
                    choices(&mut form, 0, &[("off", off), ("on", on)]);
                }
                _ => {
                    ensure!(
                        !poll.meta.profiles.is_empty(),
                        "{}",
                        messages::tui_settings_add_profile_first(language)
                    );
                    form.fields[0].value = poll
                        .meta
                        .settings
                        .active_profile
                        .clone()
                        .unwrap_or_default();
                    form.fields[0].choices = poll
                        .meta
                        .profiles
                        .iter()
                        .map(|profile| (profile.id.clone(), profile.display_name(language).into()))
                        .collect();
                }
            }
        }
        "tui_node_sort" => choices(
            &mut form,
            1,
            &[
                ("original", node_sort_label(NodeSort::Original, language)),
                ("name", messages::tui_settings_sort_node_name(language)),
                (
                    "latency_ascending",
                    node_sort_label(NodeSort::LatencyAscending, language),
                ),
                (
                    "latency_descending",
                    node_sort_label(NodeSort::LatencyDescending, language),
                ),
            ],
        ),
        key if key.starts_with("shortcut_") => {
            let shortcut = SHORTCUTS
                .iter()
                .find(|shortcut| shortcut.setting == key)
                .unwrap();
            let id = poll
                .meta
                .settings
                .active_profile
                .as_ref()
                .context(messages::tui_settings_profile_required(language))?;
            ensure!(
                poll.meta
                    .profiles
                    .iter()
                    .any(|profile| profile.id == *id && !profile.builtin),
                "{}",
                messages::tui_settings_shortcut_requires_profile(language)
            );
            form = Form::new_in(
                form::commands()
                    .find(|spec| spec.path == "rule shortcut")
                    .unwrap(),
                language,
            );
            form.setting = Some(key.into());
            form.fields[0].value = shortcut.command.into();
            form.fields[0].locked = true;
            form.fields[1].label = messages::tui_settings_value(language).into();
            form.fields[1].value = if value == true { "on" } else { "off" }.into();
            form.fields[2].value = id.clone();
            form.fields[2].locked = true;
            choices(&mut form, 1, &[("off", off), ("on", on)]);
            form.selected = 1;
        }
        _ if value.is_boolean() => choices(&mut form, 1, &[("false", off), ("true", on)]),
        _ => {}
    }
    Ok(form)
}

/// Whether the change can be made without leaving for the terminal, which is
/// where an administrator approves TUN.
pub(super) fn inline(args: &crate::args::Args, poll: Option<&Poll>) -> bool {
    let tun = poll.is_some_and(|poll| poll.meta.settings.proxy_mode == ProxyMode::Tun);
    match args.path.as_str() {
        "config set" | "mode" | "profile use" | "rule shortcut" => true,
        "autostart" => !tun || args.positional.first().is_none_or(|mode| mode != "boot"),
        "core use" => !tun,
        _ => false,
    }
}

#[cfg(test)]
pub(super) fn command(args: &crate::args::Args) -> Result<Command> {
    command_in(args, Language::SimplifiedChinese)
}

pub(super) fn command_in(args: &crate::args::Args, language: Language) -> Result<Command> {
    let first = args
        .positional
        .first()
        .context(messages::tui_settings_missing_value(language))?;
    Ok(match args.path.as_str() {
        "config set" => {
            ensure!(
                KEYS.contains(&first.as_str())
                    && clash_client_core::config::MUTABLE_SETTINGS.contains(&first.as_str()),
                "{}",
                messages::tui_settings_use_dedicated_action(language)
            );
            let raw = args
                .positional
                .get(1)
                .context(messages::tui_settings_missing_value(language))?;
            Command::ConfigSet {
                key: first.clone(),
                value: serde_json::from_str(raw).unwrap_or_else(|_| json!(raw)),
            }
        }
        "mode" => Command::Mode {
            mode: first.clone(),
        },
        "profile use" => Command::Activate { id: first.clone() },
        "autostart" => {
            let mode =
                Autostart::parse(first).context(messages::tui_settings_missing_value(language))?;
            Command::Autostart {
                enabled: Some(mode != Autostart::Off),
                boot: mode == Autostart::Boot,
            }
        }
        "core use" => Command::MihomoSelect {
            version: Selection::parse(first)?,
        },
        "rule shortcut" => Command::ActiveShortcut {
            id: args
                .get("profile")
                .context(messages::tui_settings_missing_profile_id(language))?
                .into(),
            index: SHORTCUTS
                .iter()
                .position(|shortcut| shortcut.command == first.as_str())
                .context(messages::tui_settings_unknown_shortcut(language))?,
            enabled: args
                .positional
                .get(1)
                .context(messages::tui_settings_missing_switch_state(language))?
                == "on",
        },
        _ => anyhow::bail!(
            "{}",
            messages::tui_settings_requires_authorization(language)
        ),
    })
}
