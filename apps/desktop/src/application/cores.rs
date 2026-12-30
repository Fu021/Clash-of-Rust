//! Check, download, choose and remove core versions.
use super::*;
use clash_client_core::cores::{CheckOutcome, CoreRelease, CoreStatus, Selection, UpdateOutcome};
use clash_desktop_protocol::{CoreItem, CoreReleaseItem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Operation {
    Update,
    Install(String),
    Select(Selection),
    Remove(String),
}

/// What is on disk for each core.
#[derive(Debug, Clone, Default)]
pub(super) struct Statuses {
    pub(super) mihomo: CoreStatus,
    pub(super) oxidepath: CoreStatus,
}

impl Statuses {
    pub(super) fn read(engine: &Engine) -> Self {
        Self {
            mihomo: engine.core_status(CoreEngine::Mihomo),
            oxidepath: engine.core_status(CoreEngine::Oxidepath),
        }
    }
}

pub(super) struct Cores {
    /// The core whose manager page is open.
    pub(super) open: Option<CoreEngine>,
    pub(super) mihomo: State,
    pub(super) oxidepath: State,
}

impl Cores {
    pub(super) fn new(statuses: Statuses) -> Self {
        Self {
            open: None,
            mihomo: State::new(CoreEngine::Mihomo, statuses.mihomo),
            oxidepath: State::new(CoreEngine::Oxidepath, statuses.oxidepath),
        }
    }

    pub(super) fn get(&self, kind: CoreEngine) -> &State {
        match kind {
            CoreEngine::Mihomo => &self.mihomo,
            CoreEngine::Oxidepath => &self.oxidepath,
        }
    }

    pub(super) fn get_mut(&mut self, kind: CoreEngine) -> &mut State {
        match kind {
            CoreEngine::Mihomo => &mut self.mihomo,
            CoreEngine::Oxidepath => &mut self.oxidepath,
        }
    }

    pub(super) fn set_statuses(&mut self, statuses: Statuses) {
        self.mihomo.status = statuses.mihomo;
        self.oxidepath.status = statuses.oxidepath;
    }

    fn busy(&self) -> bool {
        self.mihomo.busy() || self.oxidepath.busy()
    }
}

pub(super) struct State {
    kind: CoreEngine,
    schedule: update::schedule::Schedule,
    pub(super) status: CoreStatus,
    pub(super) checking: bool,
    pub(super) operation: Option<Operation>,
    pub(super) available: Option<(String, CoreRelease)>,
    pub(super) releases: Vec<CoreRelease>,
    pub(super) loading: bool,
    pub(super) error: String,
}

impl State {
    fn new(kind: CoreEngine, status: CoreStatus) -> Self {
        Self {
            kind,
            schedule: Default::default(),
            status,
            checking: false,
            operation: None,
            available: None,
            releases: Vec::new(),
            loading: false,
            error: String::new(),
        }
    }

    fn label(&self) -> &'static str {
        self.kind.family().label
    }

    fn supported(&self, tag: &str) -> bool {
        self.kind.family().supported(tag)
    }

    fn canonical_tag(&self, version: &str) -> Option<String> {
        self.kind.family().canonical_tag(version)
    }

    fn busy(&self) -> bool {
        self.checking || self.operation.is_some()
    }

    /// The version a running selection change leads to, for its row.
    fn switching_to(&self) -> Option<&str> {
        match self.operation.as_ref()? {
            Operation::Select(Selection::Version(tag)) => Some(tag),
            Operation::Select(Selection::Bundled) => self.status.bundled_version.as_deref(),
            Operation::Select(Selection::Auto) => {
                let bundled = self.status.bundled_version.as_deref();
                let newest = self
                    .status
                    .versions
                    .iter()
                    .map(|item| item.tag.as_str())
                    .find(|tag| self.supported(tag));
                match (newest, bundled) {
                    (Some(newest), Some(bundled)) if !newer(newest, bundled) => Some(bundled),
                    (Some(newest), _) => Some(newest),
                    (None, bundled) => bundled,
                }
            }
            _ => None,
        }
    }

    pub(super) fn status_text(&self, language: Language) -> String {
        if self.checking {
            return messages::core_checking(language, self.label());
        }
        match &self.operation {
            None => self.status.display_status(language),
            Some(Operation::Select(_)) => messages::core_switching(language, self.label()),
            Some(Operation::Remove(tag)) => messages::core_removing(language, self.label(), tag),
            Some(Operation::Update | Operation::Install(_)) => self.banner(language),
        }
    }

    /// Downloads take a while and continue on every page, so they and pending
    /// updates use the strip below the title.
    pub(super) fn banner(&self, language: Language) -> String {
        match (&self.operation, &self.available) {
            (Some(Operation::Install(tag)), _) => {
                messages::core_downloading(language, self.label(), tag)
            }
            (Some(Operation::Update), Some((_, latest))) => {
                messages::core_updating_version(language, self.label(), &latest.tag)
            }
            (Some(Operation::Update), None) => messages::core_updating(language, self.label()),
            (Some(_), _) | (None, None) => String::new(),
            // The check compares with the newest local version; a pinned one may
            // be older, and the strip names the version in use.
            (None, Some((_, latest))) => match self.status.current_version() {
                Some(current) => {
                    messages::core_update_available(language, current, &latest.tag, self.label())
                }
                None => messages::core_download_available(language, self.label(), &latest.tag),
            },
        }
    }

    /// `lagging` is the version TUN still runs while the selected one waits for
    /// authorization. Nothing is in use while the other core runs the proxy.
    pub(super) fn version_items(
        &self,
        in_use: bool,
        lagging: Option<&str>,
        language: Language,
    ) -> Vec<CoreItem> {
        let current = self.status.current_version();
        let switching = self.switching_to();
        let item = |tag: &str, detail: String, selected, removable| CoreItem {
            id: if removable { tag } else { "bundled" }.into(),
            title: tag.into(),
            detail: if switching == Some(tag) {
                messages::core_switching(language, self.label()).into()
            } else {
                detail.into()
            },
            selected,
            active: in_use && lagging.or(current) == Some(tag),
            locked: in_use && current == Some(tag),
            removable,
            usable: !removable || self.supported(tag),
        };
        let mut items = Vec::with_capacity(self.status.versions.len() + 1);
        let bundled = self.status.bundled_version.as_deref();
        let mut pending = bundled.map(|tag| {
            item(
                tag,
                messages::core_bundled(language).into(),
                self.status.selection == Selection::Bundled,
                false,
            )
        });
        for version in &self.status.versions {
            if bundled.is_some_and(|bundled| !newer(&version.tag, bundled)) {
                items.extend(pending.take());
            }
            let mut detail = vec![
                messages::core_downloaded(language).to_owned(),
                bytes(version.size),
            ];
            detail.extend(published(version.published_at.as_deref(), language));
            if !self.supported(&version.tag) {
                detail.push(messages::core_incompatible(language).into());
            }
            items.push(item(
                &version.tag,
                detail.join(" · "),
                self.status.selection == Selection::Version(version.tag.clone()),
                true,
            ));
        }
        items.extend(pending);
        items
    }

    /// Official versions that are not on this computer yet.
    pub(super) fn release_items(&self, language: Language) -> Vec<CoreReleaseItem> {
        let bundled = self
            .status
            .bundled_version
            .as_deref()
            .and_then(|version| self.canonical_tag(version));
        self.releases
            .iter()
            .filter(|release| {
                bundled.as_ref() != Some(&release.tag)
                    && !self
                        .status
                        .versions
                        .iter()
                        .any(|item| item.tag == release.tag)
            })
            .map(|release| {
                let mut detail: Vec<String> = published(release.published_at.as_deref(), language)
                    .into_iter()
                    .collect();
                detail.push(messages::core_download_size(
                    language,
                    bytes(release.asset_size),
                ));
                CoreReleaseItem {
                    id: release.tag.as_str().into(),
                    title: release.tag.as_str().into(),
                    detail: detail.join(" · ").into(),
                    downloading: self.operation == Some(Operation::Install(release.tag.clone())),
                }
            })
            .collect()
    }

    /// TUN keeps the administrator-approved copy until the user approves the
    /// new one, so the running version can lag behind the selection.
    pub(super) fn lagging(&self, snapshot: &Snapshot, tun: bool) -> Option<String> {
        let selected = self.status.current_version()?;
        (tun && !self.busy() && snapshot.running)
            .then(|| self.canonical_tag(&snapshot.version))?
            .filter(|running| running != selected)
    }

    pub(super) fn note(&self, lagging: Option<&str>, language: Language) -> String {
        match (lagging, self.status.current_version()) {
            (Some(running), Some(selected)) => {
                messages::core_tun_pending(language, running, selected)
            }
            _ => String::new(),
        }
    }
}

fn newer(tag: &str, other: &str) -> bool {
    clash_client_core::cores::parse_version(tag) > clash_client_core::cores::parse_version(other)
}

fn published(value: Option<&str>, language: Language) -> Option<String> {
    value?
        .get(..10)
        .map(|date| messages::core_published(language, date))
}

impl App {
    pub(super) fn core_in_use(&self) -> CoreEngine {
        clash_client_core::config::effective_core_engine(
            &self.settings,
            self.installation_root.as_deref(),
        )
    }

    pub(super) fn oxidepath_preview(&self) -> bool {
        clash_client_core::config::oxidepath_preview_enabled(
            &self.settings,
            self.installation_root.as_deref(),
        )
    }

    pub(super) fn core_reminder_minutes(&self, kind: CoreEngine) -> u32 {
        match kind {
            CoreEngine::Mihomo => self.settings.mihomo_update_interval_minutes,
            CoreEngine::Oxidepath => self.settings.oxidepath_update_interval_minutes,
        }
    }

    pub(super) fn auto_check_core(
        &mut self,
        kind: CoreEngine,
        now: std::time::Instant,
    ) -> Task<Message> {
        let minutes = self.core_reminder_minutes(kind);
        if kind == CoreEngine::Oxidepath
            && (self.cores.oxidepath.status.current_version().is_none()
                || !self.oxidepath_preview())
            || !self.cores.get_mut(kind).schedule.due(minutes, now)
            || self.working
            || !self.queued_actions.is_empty()
        {
            return Task::none();
        }
        self.start_core_check(kind, true)
    }

    /// The engine when a core operation may start now.
    fn core_engine_handle(&self) -> Option<Arc<tokio::sync::Mutex<Engine>>> {
        if self.settings.claude_protection.is_some()
            || self.claude.protection_pending.is_some()
            || self.cores.busy()
            || self.busy
            || self.exiting
            || self.updates.install_pending
            || self.updates.installing.is_some()
        {
            return None;
        }
        self.engine.clone()
    }

    pub(super) fn start_core_check(&mut self, kind: CoreEngine, scheduled: bool) -> Task<Message> {
        let Some(engine) = self.core_engine_handle() else {
            return Task::none();
        };
        let core = self.cores.get_mut(kind);
        core.schedule.checked(std::time::Instant::now());
        core.checking = true;
        Task::perform(
            async move {
                let result = Engine::check_core_update_shared(&engine, kind).await;
                recorded(&engine, result).await
            },
            move |result| Message::CoreCheckFinished(kind, scheduled, result),
        )
    }

    pub(super) fn finish_core_check(
        &mut self,
        kind: CoreEngine,
        scheduled: bool,
        result: Result<CheckOutcome, String>,
    ) {
        let language = self.presentation_language;
        let core = self.cores.get_mut(kind);
        core.checking = false;
        if self.exiting {
            return;
        }
        match result {
            Ok(CheckOutcome::UpToDate { current }) => {
                core.available = None;
                if !scheduled {
                    let text = match core.status.current_version() {
                        Some(active) if active != current => {
                            messages::core_newest_available(language, active, &current)
                        }
                        _ => messages::core_up_to_date(language, core.label(), &current),
                    };
                    self.show_notice(text, false);
                }
            }
            Ok(CheckOutcome::Available { current, latest }) => {
                core.available = Some((current, latest));
            }
            Err(error) if !scheduled => self.show_notice(error, true),
            Err(_) => {}
        }
    }

    pub(super) fn open_cores(&mut self, open: Option<CoreEngine>) -> Task<Message> {
        self.cores.open =
            open.filter(|kind| *kind == CoreEngine::Mihomo || self.oxidepath_preview());
        self.refresh_core_releases()
    }

    /// The previous list stays visible until the new one arrives.
    pub(super) fn refresh_core_releases(&mut self) -> Task<Message> {
        let Some(kind) = self.cores.open else {
            return Task::none();
        };
        let Some(engine) = self.engine.clone() else {
            return Task::none();
        };
        let core = self.cores.get_mut(kind);
        if core.loading {
            return Task::none();
        }
        core.loading = true;
        core.error.clear();
        Task::perform(
            async move {
                let result = Engine::core_releases_shared(&engine, kind).await;
                recorded(&engine, result).await
            },
            move |result| Message::CoreReleases(kind, result),
        )
    }

    pub(super) fn finish_core_releases(
        &mut self,
        kind: CoreEngine,
        result: Result<Vec<CoreRelease>, String>,
    ) {
        let core = self.cores.get_mut(kind);
        core.loading = false;
        match result {
            Ok(releases) => core.releases = releases,
            Err(error) => core.error = error,
        }
    }

    pub(super) fn start_core_operation(
        &mut self,
        kind: CoreEngine,
        operation: Operation,
    ) -> Task<Message> {
        if matches!(&operation, Operation::Select(selection) if *selection == self.cores.get(kind).status.selection)
        {
            return Task::none();
        }
        let Some(engine) = self.core_engine_handle() else {
            return Task::none();
        };
        let core = self.cores.get_mut(kind);
        if operation == Operation::Update {
            core.schedule.checked(std::time::Instant::now());
        }
        core.operation = Some(operation.clone());
        Task::perform(
            async move {
                let result = match operation {
                    Operation::Update => Engine::update_core_shared(&engine, kind).await.map(Some),
                    Operation::Install(version) => {
                        Engine::install_core_shared(&engine, kind, version)
                            .await
                            .map(Some)
                    }
                    Operation::Select(selection) => {
                        Engine::select_core_shared(&engine, kind, selection)
                            .await
                            .map(|()| None)
                    }
                    Operation::Remove(version) => {
                        Engine::remove_core_shared(&engine, kind, version)
                            .await
                            .map(|()| None)
                    }
                };
                let result = recorded(&engine, result).await;
                let status = engine.lock().await.core_status(kind);
                result.map(|outcome| (outcome, status))
            },
            move |result| Message::CoreFinished(kind, result),
        )
    }

    pub(super) fn finish_core_operation(
        &mut self,
        kind: CoreEngine,
        result: Result<(Option<UpdateOutcome>, CoreStatus), String>,
    ) -> Task<Message> {
        let in_use = self.core_in_use() == kind;
        let language = self.presentation_language;
        let core = self.cores.get_mut(kind);
        let operation = core.operation.take();
        if self.exiting {
            return Task::none();
        }
        match (operation, result) {
            (_, Err(error)) => self.show_notice(error, true),
            (Some(operation), Ok((outcome, status))) => {
                let name = core.label();
                let first = core.status.current_version().is_none();
                let active = status.current_version().unwrap_or("-");
                let text = match (operation, outcome) {
                    (_, Some(UpdateOutcome::UpToDate { version })) if version != active => {
                        messages::core_newest_available(language, active, &version)
                    }
                    (_, Some(UpdateOutcome::UpToDate { version })) => {
                        messages::core_up_to_date(language, name, &version)
                    }
                    (_, Some(UpdateOutcome::Installed { installed, .. })) if first => {
                        messages::core_first_download(language, name, &installed.tag)
                    }
                    (_, Some(UpdateOutcome::Installed { installed, .. }))
                        if installed.tag == active =>
                    {
                        messages::core_updated(language, name, active)
                    }
                    (_, Some(UpdateOutcome::Installed { installed, .. })) => {
                        messages::core_added(language, name, &installed.tag)
                    }
                    (Operation::Select(Selection::Auto), None) => {
                        messages::core_automatic(language, active)
                    }
                    (Operation::Remove(version), None) => {
                        messages::core_removed(language, name, &version)
                    }
                    (_, None) if in_use => messages::core_selected(language, name, active),
                    (_, None) => messages::core_chosen(language, name, active),
                };
                if core.available.as_ref().is_some_and(|(_, latest)| {
                    status.versions.iter().any(|item| item.tag == latest.tag)
                }) {
                    core.available = None;
                }
                core.status = status;
                self.show_notice(text, false);
            }
            (None, Ok(_)) => {}
        }
        self.dispatch(Action::Refresh)
    }
}

/// Keep the reason in the local log before the notice shortens it.
async fn recorded<T>(
    engine: &tokio::sync::Mutex<Engine>,
    result: anyhow::Result<T>,
) -> Result<T, String> {
    let result = result.map_err(|error| format!("{error:#}"));
    if let Err(error) = &result {
        engine.lock().await.record_failure(error);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ui_tests::fixture;
    use clash_client_core::cores::InstalledCore;

    fn installed(tag: &str) -> InstalledCore {
        InstalledCore {
            tag: tag.into(),
            version: tag.trim_start_matches('v').into(),
            asset: String::new(),
            sha256: String::new(),
            published_at: Some("2026-12-24T08:00:00Z".into()),
            installed_at: 0,
            size: 60 * 1024 * 1024,
        }
    }

    fn release(tag: &str) -> CoreRelease {
        CoreRelease {
            tag: tag.into(),
            version: tag.trim_start_matches('v').into(),
            published_at: None,
            asset_name: String::new(),
            asset_url: String::new(),
            asset_size: 20 * 1024 * 1024,
            asset_sha256: None,
            checksums_url: None,
        }
    }

    fn state() -> State {
        State::new(
            CoreEngine::Mihomo,
            CoreStatus {
                bundled_version: Some("v1.19.35".into()),
                selection: Selection::Auto,
                active_download: Some("v1.19.36".into()),
                versions: ["v1.19.36", "v1.19.33", "v1.19.20"].map(installed).into(),
            },
        )
    }

    #[test]
    fn versions_are_ordered_with_the_bundled_one_and_mark_what_is_usable() {
        let mut state = state();
        let items = state.version_items(true, None, Language::SimplifiedChinese);
        let row = |item: &CoreItem| {
            (
                item.id.to_string(),
                item.active,
                item.removable,
                item.usable,
            )
        };
        assert_eq!(
            items.iter().map(row).collect::<Vec<_>>(),
            [
                ("v1.19.36".to_owned(), true, true, true),
                ("bundled".to_owned(), false, false, true),
                ("v1.19.33".to_owned(), false, true, true),
                ("v1.19.20".to_owned(), false, true, false),
            ]
        );
        assert_eq!(items[0].detail, "已下载 · 60.0 MiB · 2026-12-24 发布");
        assert_eq!(items[1].title, "v1.19.35");
        assert!(items[3].detail.contains("不兼容"));
        assert!(items.iter().all(|item| !item.selected));

        // The row being switched to explains the wait without moving the list.
        for (selection, expected) in [
            (Selection::Bundled, 1),
            (Selection::Version("v1.19.33".into()), 2),
            (Selection::Auto, 0),
        ] {
            state.operation = Some(Operation::Select(selection));
            let items = state.version_items(true, None, Language::SimplifiedChinese);
            for (index, item) in items.iter().enumerate() {
                assert_eq!(item.detail.contains("正在切换"), index == expected);
            }
            assert!(state.banner(Language::SimplifiedChinese).is_empty());
        }
        state.operation = None;
        state.releases = ["v1.19.37", "v1.19.36", "v1.19.35", "v1.19.34"]
            .map(release)
            .into();
        state.operation = Some(Operation::Install("v1.19.37".into()));
        let releases = state.release_items(Language::SimplifiedChinese);
        assert_eq!(
            releases
                .iter()
                .map(|item| (item.id.to_string(), item.downloading))
                .collect::<Vec<_>>(),
            [
                ("v1.19.37".to_owned(), true),
                ("v1.19.34".to_owned(), false)
            ]
        );
        assert!(
            state
                .banner(Language::SimplifiedChinese)
                .contains("v1.19.37")
        );
    }

    #[test]
    fn an_older_core_kept_by_tun_is_explained_only_while_it_runs() {
        let mut state = state();
        let mut snapshot = Snapshot {
            running: true,
            version: "v1.19.35".into(),
            ..Default::default()
        };
        let note = |state: &State, snapshot: &Snapshot, tun| {
            let lagging = state.lagging(snapshot, tun);
            state.note(lagging.as_deref(), Language::SimplifiedChinese)
        };
        let text = note(&state, &snapshot, true);
        assert!(text.contains("v1.19.35") && text.contains("v1.19.36"));
        assert!(note(&state, &snapshot, false).is_empty());
        // The badge follows what runs; the selected version stays locked.
        let items = state.version_items(
            true,
            state.lagging(&snapshot, true).as_deref(),
            Language::SimplifiedChinese,
        );
        assert!(!items[0].active && items[0].locked);
        assert!(items[1].active && items[1].title == "v1.19.35");
        state.operation = Some(Operation::Select(Selection::Bundled));
        assert!(note(&state, &snapshot, true).is_empty());
        state.operation = None;
        snapshot.version = "v1.19.36".into();
        assert!(note(&state, &snapshot, true).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn opening_the_manager_requests_versions_and_keeps_the_previous_list() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(Page::Settings);
        app.engine = Some(crate::application::ui_tests::idle_engine(directory.path()));
        let _ = app.ui_intent(clash_client_ui::Intent::CoreManager, "true", "");
        assert!(app.cores.mihomo.loading);
        app.finish_core_releases(CoreEngine::Mihomo, Ok(vec![release("v1.19.34")]));
        let _ = app.ui_intent(clash_client_ui::Intent::CoreManager, "false", "");
        assert!(!app.cores.mihomo.loading);
        let _ = app.ui_intent(clash_client_ui::Intent::CoreManager, "true", "");
        assert!(app.cores.mihomo.loading && app.cores.mihomo.releases.len() == 1);

        app.finish_core_releases(CoreEngine::Mihomo, Err("连接超时".into()));
        assert_eq!(app.cores.mihomo.error, "连接超时");
        assert_eq!(app.cores.mihomo.releases.len(), 1);
        let _ = app.ui_intent(clash_client_ui::Intent::RefreshCores, "", "");
        assert!(app.cores.mihomo.loading && app.cores.mihomo.error.is_empty());

        // A manual update check refreshes the visible list as well.
        app.finish_core_releases(CoreEngine::Mihomo, Ok(Vec::new()));
        let _ = app.update(Message::CheckCoreUpdate(CoreEngine::Mihomo));
        assert!(app.cores.mihomo.loading && app.cores.mihomo.checking);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn pinned_versions_are_checked_until_reminders_are_turned_off() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(Page::Settings);
        app.engine = Some(crate::application::ui_tests::idle_engine(directory.path()));
        app.cores.mihomo.status = state().status;
        for selection in [
            Selection::Auto,
            Selection::Bundled,
            Selection::Version("v1.19.33".into()),
        ] {
            app.cores.mihomo.status.selection = selection;
            app.cores.mihomo.checking = false;
            app.cores.mihomo.schedule = Default::default();
            let _ = app.auto_check_core(CoreEngine::Mihomo, std::time::Instant::now());
            assert!(app.cores.mihomo.checking);
        }
        app.cores.mihomo.checking = false;
        app.cores.mihomo.schedule = Default::default();
        app.settings.mihomo_update_interval_minutes = 0;
        let _ = app.auto_check_core(CoreEngine::Mihomo, std::time::Instant::now());
        assert!(!app.cores.mihomo.checking);
    }

    #[test]
    fn the_update_strip_names_the_pinned_version_in_use() {
        let mut state = state();
        state.status.selection = Selection::Bundled;
        state.status.active_download = None;
        state.available = Some(("v1.19.36".into(), release("v1.19.37")));
        let banner = state.banner(Language::SimplifiedChinese);
        assert!(
            banner.contains("v1.19.37") && banner.contains("v1.19.35"),
            "{banner}"
        );
    }

    #[test]
    fn the_manager_closes_in_one_step_and_reports_results() {
        let mut app = fixture(Page::Settings);
        let _ = app.ui_intent(clash_client_ui::Intent::CoreManager, "true", "");
        assert!(app.cores.open.is_some());
        let _ = app.update(Message::Key(runtime::keyboard::Event::KeyPressed {
            key: runtime::keyboard::Key::Named(runtime::keyboard::key::Named::Escape),
            modifiers: runtime::keyboard::Modifiers { command: false },
        }));
        assert!(app.cores.open.is_none());
        let _ = app.ui_intent(clash_client_ui::Intent::CoreManager, "true", "");
        let _ = app.ui_intent(clash_client_ui::Intent::Navigate, "0", "");
        assert!(app.cores.open.is_none());

        app.cores.mihomo.available = Some(("v1.19.35".into(), release("v1.19.36")));
        app.cores.mihomo.operation = Some(Operation::Install("v1.19.36".into()));
        let status = state().status;
        let _ = app.update(Message::CoreFinished(
            CoreEngine::Mihomo,
            Ok((
                Some(UpdateOutcome::Installed {
                    installed: installed("v1.19.36"),
                    previous_version: None,
                }),
                status,
            )),
        ));
        assert!(app.cores.mihomo.operation.is_none() && app.cores.mihomo.available.is_none());
        assert_eq!(app.cores.mihomo.status.current_version(), Some("v1.19.36"));
        assert!(app.notice.contains("v1.19.36"), "{}", app.notice);

        app.cores.mihomo.operation = Some(Operation::Select(Selection::Bundled));
        let _ = app.update(Message::CoreFinished(
            CoreEngine::Mihomo,
            Err("启动失败".into()),
        ));
        assert!(app.cores.mihomo.operation.is_none() && app.error);
        assert_eq!(app.cores.mihomo.status.current_version(), Some("v1.19.36"));

        // Asking for the version already chosen must not restart anything.
        let _ = app.ui_intent(clash_client_ui::Intent::SelectCore, "auto", "");
        assert!(app.cores.mihomo.operation.is_none());
    }

    #[test]
    fn a_core_that_is_not_running_has_no_version_in_use() {
        let mut core = State::new(
            CoreEngine::Oxidepath,
            CoreStatus {
                active_download: Some("v0.1.0-alpha.15".into()),
                versions: ["v0.1.0-alpha.15", "v0.1.0-alpha.13"].map(installed).into(),
                ..Default::default()
            },
        );
        let items = core.version_items(false, None, Language::SimplifiedChinese);
        assert!(items.iter().all(|item| !item.active && !item.locked));
        assert!(items[0].usable && !items[1].usable && items.iter().all(|item| item.removable));
        let items = core.version_items(true, None, Language::SimplifiedChinese);
        assert!(items[0].active && items[0].locked && !items[1].locked);

        core.available = Some(("-".into(), release("v0.1.0-alpha.16")));
        let banner = core.banner(Language::English);
        assert!(
            banner.contains("Oxidepath") && banner.contains("v0.1.0-alpha.15"),
            "{banner}"
        );
        core.status = CoreStatus::default();
        assert_eq!(
            core.banner(Language::SimplifiedChinese),
            "可下载 Oxidepath 内核 v0.1.0-alpha.16"
        );
        assert_eq!(core.status_text(Language::SimplifiedChinese), "未下载");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_oxidepath_manager_follows_the_preview_instruction() {
        use clash_client_ui::Intent;
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(Page::Settings);
        app.engine = Some(crate::application::ui_tests::idle_engine(directory.path()));
        app.installation_root = Some(directory.path().to_owned());
        app.cores.oxidepath.status.active_download = Some("v0.1.0-alpha.15".into());
        let _ = app.ui_intent(Intent::CoreManager, "true", "oxidepath");
        assert!(app.cores.open.is_none());
        let _ = app.auto_check_core(CoreEngine::Oxidepath, std::time::Instant::now());
        assert!(!app.cores.oxidepath.checking);

        std::fs::write(
            directory.path().join("merge.yaml"),
            "# COR: PREVIEW oxidepath\n",
        )
        .unwrap();
        app.settings.global_override_enabled = true;
        let _ = app.ui_intent(Intent::CoreManager, "true", "oxidepath");
        assert_eq!(app.cores.open, Some(CoreEngine::Oxidepath));
        assert!(app.cores.oxidepath.loading && !app.cores.mihomo.loading);

        let _ = app.auto_check_core(CoreEngine::Oxidepath, std::time::Instant::now());
        assert!(std::mem::take(&mut app.cores.oxidepath.checking));

        // Page actions reach the open core, one change at a time across both.
        let _ = app.ui_intent(Intent::InstallCore, "v0.1.0-alpha.16", "");
        assert!(app.cores.oxidepath.operation.is_some());
        let _ = app.ui_intent(Intent::UpdateMihomo, "", "");
        assert!(app.cores.mihomo.operation.is_none());
        let _ = app.finish_core_operation(CoreEngine::Oxidepath, Err("下载失败".into()));
        assert!(app.cores.oxidepath.operation.is_none() && app.error);

        std::fs::write(directory.path().join("merge.yaml"), "").unwrap();
        let reply = crate::application::ui_tests::synchronized_reply(&app);
        let _ = app.update(Message::Finished(Box::new(reply)));
        assert!(app.cores.open.is_none());
    }
}
