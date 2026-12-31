mod catalog;
mod fake_ip;
mod form;
mod home;
mod input;
mod model;
mod network;
mod override_editor;
mod page_actions;
mod panels;
mod pointer;
mod render;
mod rules;
mod settings;
mod terminal;
#[cfg(test)]
mod tests;

use crate::{args::Args, backend};
use anyhow::{Context, Result, ensure};
use clash_client_core::config::{Language, LanguagePreference, Store};
use clash_client_runtime::{
    control::{Command, Poll},
    engine::Scope,
    update::{Available, Check},
};
use input::Key;
use model::{Action, Page, State, Target};
use pointer::{Click, Hits};
use std::{io::IsTerminal, time::Duration};
use tokio::{sync::mpsc::UnboundedReceiver, task::JoinHandle};

enum Reply {
    Snapshot(Option<Box<Poll>>, Option<catalog::Shortcuts>),
    Settings(Box<Poll>, Box<settings::System>),
    Saved(
        Box<Poll>,
        Option<catalog::Shortcuts>,
        Option<Box<settings::System>>,
    ),
    LanguageSaved(LanguagePreference),
    ProfileSaved(page_actions::PageAction, Option<Box<Poll>>),
    Network(Box<Result<clash_client_core::network_tools::Report>>),
    Exported(Result<String>),
}

struct Request<T = Reply>(JoinHandle<Result<T>>);

impl<T> Drop for Request<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn check_update(state: &mut State, scheduled: bool) -> Result<Request<Check<Available>>> {
    let (ports, channel) = home::begin_check(state, std::time::Instant::now())?;
    Ok(Request(tokio::spawn(async move {
        clash_client_core::runtime::diagnostics::track(
            "update_check",
            scheduled,
            clash_client_runtime::update::check_with_prereleases(ports, channel),
        )
        .await
    })))
}

async fn read(
    args: &Args,
    page: Page,
    cached: Option<catalog::Shortcuts>,
    system: Option<settings::System>,
    include_rules: bool,
    language: Language,
) -> Result<Reply> {
    tokio::time::timeout(Duration::from_secs(4), async {
        let Some((remote, poll)) = backend::observed_snapshot(args, page.scope()).await? else {
            return Ok(Reply::Snapshot(None, None));
        };
        if page == Page::Settings {
            let system = settings::read_system(&remote, system).await;
            return Ok(Reply::Settings(Box::new(poll), Box::new(system)));
        }
        let shortcuts = if page == Page::Rules {
            catalog::read_shortcuts(&remote, &poll, cached, include_rules).await
        } else {
            None
        };
        Ok(Reply::Snapshot(Some(Box::new(poll)), shortcuts))
    })
    .await
    .context(language.text(
        "读取后台超时；按 r 重试，或退出后导出诊断",
        "Backend read timed out; press r to retry or export diagnostics",
    ))?
}

async fn select(args: &Args, target: Target, language: Language) -> Result<Option<Poll>> {
    tokio::time::timeout(Duration::from_secs(10), async {
        let remote = backend::connect(args, false)
            .await?
            .context(language.text("后台已退出，未切换节点", "Backend exited; node not changed"))?;
        let current: Poll = remote
            .request(Command::Snapshot {
                scope: Scope::Proxies,
                header: true,
            })
            .await?;
        target.validate_in(&current, language)?;
        let _: serde_json::Value = remote
            .request(Command::Select {
                group: target.group,
                node: target.node,
            })
            .await?;
        remote
            .request(Command::Snapshot {
                scope: Scope::Proxies,
                header: true,
            })
            .await
            .map(Some)
    })
    .await
    .context(language.text(
        "节点切换等待超时；实际选择以刷新结果为准",
        "Node selection timed out; refresh to see the actual selection",
    ))?
}

async fn set_node_sort(
    args: &Args,
    mode: clash_client_core::proxy_order::NodeSort,
    language: Language,
) -> Result<Option<Poll>> {
    tokio::time::timeout(Duration::from_secs(10), async {
        let remote = backend::connect(args, false).await?.context(language.text(
            "后台已退出，未保存节点排序",
            "Backend exited; node order not saved",
        ))?;
        let _: serde_json::Value = remote
            .request(Command::ConfigSet {
                key: "tui_node_sort".into(),
                value: serde_json::to_value(mode)?,
            })
            .await?;
        remote
            .request(Command::Snapshot {
                scope: Scope::Proxies,
                header: true,
            })
            .await
            .map(Some)
    })
    .await
    .context(language.text(
        "保存节点排序等待超时；实际状态以刷新结果为准",
        "Saving node order timed out; refresh to see the actual state",
    ))?
}

async fn save_setting(
    context: &Args,
    operation: &Args,
    language: Language,
    connected: bool,
) -> Result<Reply> {
    let command = settings::command_in(operation, language)?;
    if !connected
        && let Command::ConfigSet { key, value } = &command
        && key == "language"
    {
        let remote =
            tokio::time::timeout(Duration::from_secs(20), backend::connect(context, false))
                .await
                .context(language.text(
                    "读取后台超时，草稿保留；请刷新后重试",
                    "Backend read timed out; the draft is retained. Refresh and try again",
                ))??;
        if remote.is_none() {
            let preference = value
                .as_str()
                .and_then(LanguagePreference::from_tag)
                .context(language.text("语言无效", "Invalid language"))?;
            let root = backend::data_root(context)?;
            return tokio::task::spawn_blocking(move || {
                let store = Store::at(root)?;
                let _owner = store.instance_lock().context(language.text(
                    "后台正在启动或运行，请刷新后重试",
                    "The backend is starting or running; refresh and try again",
                ))?;
                let current = store.load_settings()?;
                let mut next = current.clone();
                next.language = preference;
                current.require_settings_change(&next)?;
                store.save_settings(&next)?;
                Ok(Reply::LanguageSaved(preference))
            })
            .await?;
        }
    }
    save_command(
        context,
        command,
        operation.path == "rule shortcut",
        false,
        language,
    )
    .await
}

async fn save_command(
    context: &Args,
    command: Command,
    shortcut: bool,
    include_rules: bool,
    language: Language,
) -> Result<Reply> {
    let system = matches!(
        command,
        Command::Autostart { .. } | Command::MihomoSelect { .. }
    );
    // Changing the core restarts it, and Windows may ask about an old startup task.
    let limit = Duration::from_secs(if system { 60 } else { 20 });
    tokio::time::timeout(limit, async {
        let remote = backend::connect(context, false)
            .await?
            .context(language.text(
                "后台已退出，未保存更改",
                "Backend exited; changes not saved",
            ))?;
        let _: serde_json::Value = remote.request(command).await.map_err(|error| {
            if shortcut
                && error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|cause| cause.kind() == std::io::ErrorKind::UnexpectedEof)
            {
                error.context(language.text(
                    "后台已断开；若仍为旧版，请退出旧版 GUI／cor 后台后重试",
                    "Backend disconnected; close an older GUI or cor backend and retry",
                ))
            } else {
                error
            }
        })?;
        let poll: Poll = remote
            .request(Command::Snapshot {
                scope: Scope::Other,
                header: true,
            })
            .await?;
        let shortcuts = if shortcut {
            catalog::read_shortcuts(&remote, &poll, None, include_rules).await
        } else {
            None
        };
        let system = if system {
            Some(Box::new(settings::read_system(&remote, None).await))
        } else {
            None
        };
        Ok(Reply::Saved(Box::new(poll), shortcuts, system))
    })
    .await
    .context(language.text(
        "保存或读取结果超时；实际状态以刷新结果为准，草稿仍保留",
        "Save or read timed out; the draft is retained. Refresh to see the actual state",
    ))?
}

async fn save_profile(args: &Args, action: page_actions::PageAction) -> Result<Reply> {
    use page_actions::PageAction::*;
    let language = args.language();
    let source_path = |source: &str| {
        ensure!(
            source != "-",
            "{}",
            language.text(
                "请输入订阅网址或本地文件路径",
                "Enter a subscription URL or local file path"
            )
        );
        crate::commands::source_path(args, source)
    };
    let (remote, command) = if action == AddProfile {
        backend::store(args)?.load_settings()?.require_mutable()?;
        let source = source_path(&args.positional[1])?;
        let command = Command::Import {
            name: args.positional[0].clone(),
            source,
            id: None,
            expect_current: false,
        };
        (backend::remote(args).await?, command)
    } else {
        let remote = backend::connect(args, false).await?.context(language.text(
            "后台已退出，未修改订阅",
            "Backend exited; subscription unchanged",
        ))?;
        let id = &args.positional[0];
        let command = match action {
            RemoveProfile => Command::DeleteProfile { id: id.clone() },
            EditProfile | UpdateProfile => {
                let meta: clash_client_runtime::control::Meta =
                    remote.request(Command::Meta).await?;
                let profile = meta
                    .profiles
                    .into_iter()
                    .find(|profile| profile.id == *id && !profile.is_default())
                    .context(language.text(
                        "订阅已不存在，请重新选择",
                        "Subscription no longer exists; select again",
                    ))?;
                if action == EditProfile {
                    ensure!(
                        args.get("name").is_some() || args.get("source").is_some(),
                        "{}",
                        language.text("请填写新名称或新来源", "Enter a new name or source")
                    );
                    Command::EditProfile {
                        id: profile.id,
                        name: args.get("name").map_or(profile.name, str::to_owned),
                        source: args
                            .get("source")
                            .map(source_path)
                            .transpose()?
                            .unwrap_or(profile.source),
                    }
                } else {
                    Command::Import {
                        name: profile.name,
                        source: profile.source,
                        id: Some(profile.id),
                        expect_current: true,
                    }
                }
            }
            _ => unreachable!("only page-local subscription writes are submitted here"),
        };
        (remote, command)
    };
    let _: serde_json::Value = remote.request(command).await?;
    let poll = tokio::time::timeout(
        Duration::from_secs(4),
        remote.request(Command::Snapshot {
            scope: Scope::Other,
            header: true,
        }),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .map(Box::new);
    Ok(Reply::ProfileSaved(action, poll))
}

fn operation_failure(error: &anyhow::Error, language: Language) -> String {
    format!(
        "{}{}",
        language.text("操作失败：", "Operation failed: "),
        crate::output::localized_error(error, language)
    )
}

pub async fn edit_override(args: &Args) -> Result<()> {
    let language = args.language();
    ensure!(
        !crate::output::writes_json(args)
            && std::io::stdin().is_terminal()
            && std::io::stdout().is_terminal(),
        "{}",
        language.text(
            "交互编辑需要终端；脚本可用 cor config override apply -",
            "Editing requires an interactive terminal; scripts can use cor config override apply -"
        )
    );
    let mut terminal = terminal::Terminal::enter(!args.flag("no-color"), language, false)?;
    if override_editor::open(args, &mut terminal, false).await? {
        drop(terminal);
        println!(
            "{}",
            language.text("已应用全局覆写", "Global override applied")
        );
    }
    Ok(())
}

pub async fn run(args: &Args) -> Result<()> {
    ensure!(
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
        "{}",
        args.language().text(
            "cor ui 需要交互终端；脚本请使用 cor --json status",
            "cor ui requires an interactive terminal; scripts can use cor --json status"
        )
    );
    let mut terminal = Some(terminal::Terminal::enter(
        !args.flag("no-color"),
        args.language(),
        true,
    )?);
    let mut current_args = args.clone();
    let mut follow_preference = !args.flag("lang") && !args.flag("demo");
    let mut state = State::new(args.flag("demo"));
    state.language = args.language();
    settings::set_session_language(&mut current_args, state.language);
    let settings_root = (!state.demo)
        .then(|| backend::data_root(args).ok())
        .flatten();
    if let Some(root) = &settings_root {
        state.language_preference = LanguagePreference::read(root).unwrap_or_default();
    }
    let mut input = input::Decoder::default();
    let mut request: Option<Request> = None;
    let mut network_updates = None;
    let mut update_request: Option<Request<Check<Available>>> = None;
    let mut last_refresh = tokio::time::Instant::now() - Duration::from_secs(5);
    let mut dirty = true;
    let mut hits = Hits::default();
    let mut previous_size = (0, 0);
    loop {
        let size = terminal.as_ref().unwrap().size(state.language)?;
        if size != previous_size {
            if state.page == Page::Network && previous_size != (0, 0) {
                network::resize(
                    &mut state,
                    render::content_width(previous_size.0, previous_size.1),
                    render::content_width(size.0, size.1),
                );
            }
            previous_size = size;
            dirty = true;
        }
        let keys = input.feed(
            &terminal.as_mut().unwrap().read(state.language)?,
            std::time::Instant::now(),
        );
        for key in keys {
            let (key, item) = match key {
                Key::Pointer(kind, column, row) if !dirty => match hits.target(kind, column, row) {
                    Some(Click::Key(key))
                        if matches!(key, Key::Enter | Key::Escape) || !state.entering_text() =>
                    {
                        (key, None)
                    }
                    Some(Click::Item(index)) => (Key::Enter, Some(index)),
                    _ => continue,
                },
                Key::Pointer(..) => continue,
                key => (key, None),
            };
            if key == Key::Interrupt || (key == Key::Char('q') && !state.entering_text()) {
                return Ok(());
            }
            if request.is_some()
                && state.saving
                && !(state.page == Page::Network
                    && state.form.is_none()
                    && matches!(
                        key,
                        Key::Tab
                            | Key::Escape
                            | Key::Left
                            | Key::Right
                            | Key::Char('1'..='8' | '[' | ']' | 'o' | 'd' | 'l')
                    ))
            {
                continue;
            }
            let page = state.page;
            let action = match item {
                Some(index) => pointer::select(&mut state, index),
                None => state.key(key),
            };
            match action {
                Action::None => {}
                Action::EditOverride => {
                    request = None;
                    update_request = None;
                    state.updates.checking = false;
                    let terminal = terminal.as_mut().unwrap();
                    terminal.set_mouse_capture(false)?;
                    let result = override_editor::open(&current_args, terminal, state.demo).await;
                    terminal.set_mouse_capture(true)?;
                    state.message = match result {
                        Ok(true) => Some(
                            state
                                .language
                                .text("已应用全局覆写", "Global override applied")
                                .into(),
                        ),
                        Ok(false) => None,
                        Err(error) => Some(operation_failure(&error, state.language)),
                    };
                    input = input::Decoder::default();
                    last_refresh -= Duration::from_secs(5);
                    dirty = true;
                    break;
                }
                Action::ReviewForm => {
                    if state.form.as_ref().and_then(|form| form.network)
                        == Some(network::Editor::Export)
                    {
                        match network::prepare_export(&state) {
                            Ok(export) => {
                                state.saving = true;
                                state.message = None;
                                request = Some(Request(tokio::spawn(async move {
                                    Ok(Reply::Exported(
                                        tokio::task::spawn_blocking(move || export.save()).await?,
                                    ))
                                })));
                            }
                            Err(error) => state.message = Some(format!("{error:#}")),
                        }
                    } else if state
                        .form
                        .as_ref()
                        .is_some_and(|form| form.network.is_some())
                    {
                        if let Err(error) = network::apply(&mut state) {
                            state.message = Some(format!("{error:#}"));
                        }
                    } else if let Some(form) = &state.form {
                        match form.args(&current_args) {
                            Ok(operation) => {
                                state.execution = Some(operation);
                                state.message = None;
                            }
                            Err(error) => {
                                state.message =
                                    Some(crate::output::localized_error(&error, state.language))
                            }
                        }
                    }
                }
                Action::Execute(operation) => {
                    let page_action = state
                        .form
                        .as_ref()
                        .is_some_and(|form| form.page_action.is_some());
                    request = None;
                    update_request = None;
                    state.updates.checking = false;
                    state.saving = false;
                    drop(terminal.take());
                    eprintln!(
                        "\ncor {} · {}\n",
                        operation.path,
                        state.language.text(
                            "使用相同账户和数据目录",
                            "Using the same account and data directory"
                        )
                    );
                    let result = Box::pin(crate::commands::execute(&operation)).await;
                    if operation.path == "update install" {
                        eprintln!(
                            "\n{}",
                            state.language.text(
                                "已退出 TUI 以释放程序文件；安装结果请用 cor update status 查看",
                                "TUI closed for installation; check the result with cor update status"
                            )
                        );
                        return result;
                    }
                    match result {
                        Ok(()) => eprintln!(
                            "\n{}",
                            state.language.text("命令已完成", "Command completed")
                        ),
                        Err(error) => {
                            eprintln!("\n{}", operation_failure(&error, state.language));
                            crate::diagnostics::failure_hint(Some(&operation));
                        }
                    }
                    crate::output::read_line(state.language.text(
                        "按 Enter 返回 TUI；Ctrl+C 退出：",
                        "Press Enter to return to the TUI, or Ctrl+C to exit: ",
                    ))
                    .await?;
                    terminal = Some(terminal::Terminal::enter(
                        !args.flag("no-color"),
                        state.language,
                        true,
                    )?);
                    input = input::Decoder::default();
                    state.form = None;
                    state.execution = None;
                    state.system = None;
                    if !page_action {
                        state.release_page();
                    }
                    last_refresh -= Duration::from_secs(5);
                    dirty = true;
                    break;
                }
                Action::SaveProfile(operation, action) => {
                    state.saving = true;
                    state.message = None;
                    request = Some(Request(tokio::spawn(async move {
                        save_profile(&operation, action).await
                    })));
                }
                Action::ApplySetting(operation) => {
                    let args = current_args.clone();
                    let language = state.language;
                    let connected = state.poll.is_some();
                    state.saving = true;
                    state.message = None;
                    request = Some(Request(tokio::spawn(async move {
                        save_setting(&args, &operation, language, connected).await
                    })));
                }
                Action::SaveFakeIp(command) => {
                    let args = current_args.clone();
                    let language = state.language;
                    state.saving = true;
                    state.message = None;
                    request = Some(Request(tokio::spawn(async move {
                        save_command(&args, *command, false, false, language).await
                    })));
                }
                Action::SaveRules(command) => {
                    let args = current_args.clone();
                    let language = state.language;
                    state.saving = true;
                    request = Some(Request(tokio::spawn(async move {
                        save_command(&args, *command, true, true, language).await
                    })));
                }
                Action::ScrollDetail(down) => {
                    let width = render::content_width(size.0, size.1);
                    let limit = panels::connection_rows(&state, width)
                        .len()
                        .saturating_sub(1);
                    state.detail_offset = if down {
                        state.detail_offset.saturating_add(1).min(limit)
                    } else {
                        state.detail_offset.min(limit).saturating_sub(1)
                    };
                }
                Action::ScrollNetwork(down) => {
                    network::scroll(&mut state, render::content_width(size.0, size.1), down);
                }
                Action::Refresh => last_refresh -= Duration::from_secs(5),
                Action::Select(target) => {
                    let args = current_args.clone();
                    let language = state.language;
                    state.saving = true;
                    request = Some(Request(tokio::spawn(async move {
                        select(&args, target, language)
                            .await
                            .map(|poll| Reply::Snapshot(poll.map(Box::new), None))
                    })));
                }
                Action::SetNodeSort(mode) => {
                    let args = current_args.clone();
                    let language = state.language;
                    state.saving = true;
                    request = Some(Request(tokio::spawn(async move {
                        set_node_sort(&args, mode, language)
                            .await
                            .map(|poll| Reply::Snapshot(poll.map(Box::new), None))
                    })));
                }
                Action::CancelNetwork => {
                    request = None;
                    state.saving = false;
                    if state.network_progress.is_some() {
                        state.clear_network_outcome();
                    }
                }
                Action::CheckNetwork(tool, target, options) => {
                    let args = current_args.clone();
                    let (updates, received) = tokio::sync::mpsc::unbounded_channel();
                    network_updates = Some(received);
                    state.saving = true;
                    request = Some(Request(tokio::spawn(async move {
                        Ok(Reply::Network(Box::new(
                            crate::commands::inspection::network_tool(
                                &args,
                                tool,
                                &target,
                                options,
                                Some(updates),
                            )
                            .await,
                        )))
                    })));
                }
                Action::CheckUpdate => match check_update(&mut state, false) {
                    Ok(job) => update_request = Some(job),
                    Err(error) => state.message = Some(format!("{error:#}")),
                },
                Action::InstallUpdate(available) => {
                    drop(request.take());
                    drop(update_request.take());
                    drop(terminal.take());
                    let language = state.language;
                    drop(state);
                    let operation = form::Form::new_in(
                        form::commands()
                            .find(|spec| spec.path == "update install")
                            .unwrap(),
                        language,
                    )
                    .args(&current_args)?;
                    let result =
                        crate::commands::install_selected_update(&operation, *available).await;
                    eprintln!(
                        "\n{}",
                        language.text(
                            "已退出 TUI；安装结果请用 cor update status 查看",
                            "TUI closed; check the result with cor update status"
                        )
                    );
                    return result;
                }
            }
            if state.page != page {
                request = None;
                state.saving = false;
                state.release_page();
                last_refresh -= Duration::from_secs(5);
            }
            dirty = true;
        }
        if let Some(progress) = &mut state.network_progress {
            let mut changed = false;
            while let Some(entry) = network_updates
                .as_mut()
                .and_then(|updates: &mut UnboundedReceiver<_>| updates.try_recv().ok())
            {
                progress.push(entry);
                changed = true;
            }
            if changed {
                network::refresh_result(&mut state);
                dirty = true;
            }
        }
        if request.as_ref().is_some_and(|job| job.0.is_finished()) {
            let mut completed = request.take().unwrap();
            last_refresh = tokio::time::Instant::now();
            match (&mut completed.0).await {
                Ok(Ok(Reply::Snapshot(poll, shortcuts))) => {
                    if poll.is_none()
                        && let Some(root) = &settings_root
                        && let Ok(preference) = LanguagePreference::read(root)
                    {
                        state.language_preference = preference;
                    }
                    state.accept(poll.map(|poll| *poll));
                    state.shortcuts = shortcuts;
                    rules::sync(&mut state);
                }
                Ok(Ok(Reply::Settings(poll, system))) => {
                    state.accept(Some(*poll));
                    state.system = Some(*system);
                }
                Ok(Ok(Reply::Saved(poll, shortcuts, system))) => {
                    let fake_ip = state.fake_ip.is_some();
                    let rule_selection = state
                        .rules
                        .as_ref()
                        .and_then(|rules| rules.menu.as_ref().map(|(id, _)| id.clone()));
                    let added_rule = state
                        .rules
                        .as_ref()
                        .and_then(|rules| rules.input.as_ref())
                        .filter(|input| input.id.is_none())
                        .map(|input| input.raw.clone());
                    let key = state.form.as_ref().and_then(|form| form.setting.clone());
                    settings::apply_saved_language(
                        &mut state,
                        &poll,
                        key.as_deref(),
                        &mut current_args,
                    );
                    if key.as_deref() == Some("language") {
                        follow_preference = true;
                    }
                    state.accept(Some(*poll));
                    if let Some(system) = system {
                        state.system = Some(*system);
                    }
                    let message = key.map(|key| {
                        format!(
                            "{} · {}{}{}",
                            state.language.text("已保存", "Saved"),
                            settings::title(&key, state.language),
                            state.language.text("：", ": "),
                            settings::current(&state, &key)
                        )
                    });
                    state.shortcuts = shortcuts;
                    let saved_rules = state.rules.as_ref().is_some_and(rules::Browser::busy)
                        && !state.shortcuts_open;
                    if saved_rules {
                        state.rules = None;
                    }
                    rules::sync(&mut state);
                    if saved_rules {
                        let selected = rule_selection.or_else(|| {
                            state
                                .rules
                                .as_ref()?
                                .rows
                                .iter()
                                .find(|row| {
                                    row.source == clash_client_core::rule_manager::Source::Custom
                                        && row.enabled
                                        && added_rule.as_deref() == Some(row.raw.as_ref())
                                })
                                .map(|row| row.id.clone())
                        });
                        if let Some(index) = selected.and_then(|id| {
                            state.items().iter().position(|candidate| *candidate == id)
                        }) {
                            state.selected = index;
                        }
                    }
                    state.form = None;
                    state.execution = None;
                    if fake_ip {
                        if let Some(editor) = &mut state.fake_ip
                            && editor.saving_addition
                        {
                            editor.draft.clear();
                            editor.saving_addition = false;
                        }
                        state.message = Some(
                            state
                                .language
                                .text("已保存 Fake-IP 排除项", "Fake-IP exclusions saved")
                                .into(),
                        );
                    } else if saved_rules {
                        state.message =
                            Some(state.language.text("已保存规则", "Rules saved").into());
                    } else {
                        state.message = message;
                    }
                }
                Ok(Ok(Reply::ProfileSaved(action, poll))) => {
                    use page_actions::PageAction::*;
                    state.form = None;
                    state.execution = None;
                    if let Some(poll) = poll {
                        state.accept(Some(*poll));
                    } else {
                        last_refresh -= Duration::from_secs(5);
                    }
                    state.message = Some(
                        match action {
                            AddProfile => state.language.text("已新增订阅", "Subscription added"),
                            EditProfile => state.language.text("已编辑订阅", "Subscription edited"),
                            UpdateProfile => {
                                state.language.text("已更新订阅", "Subscription updated")
                            }
                            RemoveProfile => {
                                state.language.text("已删除订阅", "Subscription deleted")
                            }
                            _ => unreachable!(
                                "only page-local subscription writes are submitted here"
                            ),
                        }
                        .into(),
                    );
                }
                Ok(Ok(Reply::LanguageSaved(preference))) => {
                    settings::apply_language(&mut state, preference, &mut current_args);
                    follow_preference = true;
                    state.form = None;
                    state.execution = None;
                    state.message = Some(format!(
                        "{} · {}{}{}",
                        state.language.text("已保存", "Saved"),
                        settings::title("language", state.language),
                        state.language.text("：", ": "),
                        settings::language_display(preference, state.language)
                    ));
                }
                Ok(Ok(Reply::Network(result))) => {
                    state.network_outcome = Some(*result);
                    state.network_progress = None;
                    network::refresh_result(&mut state);
                }
                Ok(Ok(Reply::Exported(result))) => match result {
                    Ok(path) => {
                        state.form = None;
                        state.message = Some(format!(
                            "{}{path}",
                            state.language.text("已导出：", "Exported: ")
                        ));
                    }
                    Err(error) => {
                        state.message = Some(network::export_failure(&error, state.language));
                    }
                },
                Ok(Err(error))
                    if state.saving
                        && state
                            .form
                            .as_ref()
                            .and_then(|form| form.page_action.as_ref())
                            .is_some_and(|(action, _, _)| action.saves_profile()) =>
                {
                    state.message = Some(operation_failure(&error, state.language));
                }
                Ok(Err(error)) => {
                    let detail = crate::output::localized_error(&error, state.language);
                    if state.saving
                        && (state.fake_ip.is_some()
                            || state.rules.as_ref().is_some_and(rules::Browser::busy)
                            || state
                                .form
                                .as_ref()
                                .is_some_and(|form| form.setting.is_some()))
                    {
                        state.message = Some(format!(
                            "{}{detail}",
                            state.language.text(
                                "保存失败或结果未确认，草稿保留：",
                                "Save failed or was not confirmed; draft retained: "
                            )
                        ));
                    }
                    state.failure(detail);
                }
                Err(error) => {
                    state.network_progress = None;
                    state.failure(format!(
                        "{}{error}",
                        state.language.text("读取任务失败：", "Read task failed: ")
                    ));
                }
            }
            state.saving = false;
            dirty = true;
        }
        if settings::sync_language(
            &mut state,
            &mut current_args,
            follow_preference,
            render::content_width(size.0, size.1),
        ) {
            dirty = true;
        }
        if home::sync(&mut state) {
            update_request = None;
            dirty = true;
        }
        if update_request
            .as_ref()
            .is_some_and(|job| job.0.is_finished())
        {
            let mut completed = update_request.take().unwrap();
            let result = match (&mut completed.0).await {
                Ok(result) => {
                    result.map_err(|error| home::CheckFailure::Check(format!("{error:#}")))
                }
                Err(error) => Err(home::CheckFailure::Task(error.to_string())),
            };
            home::accept_check(&mut state, result);
            dirty = true;
        }
        if update_request.is_none() && home::due(&mut state, std::time::Instant::now()) {
            match check_update(&mut state, true) {
                Ok(job) => update_request = Some(job),
                Err(error) => {
                    state.updates.result =
                        Some(Err(home::CheckFailure::Check(format!("{error:#}"))))
                }
            }
            dirty = true;
        }
        if !state.demo && request.is_none() && last_refresh.elapsed() >= Duration::from_secs(1) {
            let args = current_args.clone();
            let page = state.page;
            let cached = state.shortcuts.clone();
            let system = state.system.clone();
            let include_rules = !state.shortcuts_open;
            let language = state.language;
            request = Some(Request(tokio::spawn(async move {
                read(&args, page, cached, system, include_rules, language).await
            })));
            last_refresh = tokio::time::Instant::now();
        }
        if dirty {
            let (frame, next_hits) = render::interactive_frame(&state, size.0, size.1);
            terminal.as_mut().unwrap().draw(&frame)?;
            hits = next_hits;
            dirty = false;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}
