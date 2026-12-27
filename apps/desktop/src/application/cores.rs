//! Check, download, choose and remove mihomo versions.
use super::*;
use clash_client_core::mihomo_core::{
    CheckOutcome, MihomoRelease, MihomoStatus, Selection, UpdateOutcome, canonical_tag, supported,
};
use clash_desktop_protocol::{CoreItem, CoreReleaseItem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Operation {
    Update,
    Install(String),
    Select(Selection),
    Remove(String),
}

#[derive(Default)]
pub(super) struct State {
    pub(super) open: bool,
    pub(super) status: MihomoStatus,
    pub(super) checking: bool,
    pub(super) operation: Option<Operation>,
    pub(super) available: Option<(String, MihomoRelease)>,
    pub(super) releases: Vec<MihomoRelease>,
    pub(super) loading: bool,
    pub(super) error: String,
}

impl State {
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
                    .find(|tag| supported(tag));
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
            return messages::mihomo_checking(language).into();
        }
        match &self.operation {
            None => self.status.display_status(language),
            Some(Operation::Select(_)) => messages::mihomo_switching(language).into(),
            Some(Operation::Remove(tag)) => messages::mihomo_removing(language, tag),
            Some(Operation::Update | Operation::Install(_)) => self.banner(language),
        }
    }

    /// Downloads take a while and continue on every page, so they and pending
    /// updates use the strip below the title.
    pub(super) fn banner(&self, language: Language) -> String {
        match (&self.operation, &self.available) {
            (Some(Operation::Install(tag)), _) => messages::mihomo_downloading(language, tag),
            (Some(Operation::Update), Some((_, latest))) => {
                messages::mihomo_updating_version(language, &latest.tag)
            }
            (Some(Operation::Update), None) => messages::mihomo_updating(language).into(),
            (Some(_), _) | (None, None) => String::new(),
            // The check compares with the newest local version; a pinned one may
            // be older, and the strip names the version in use.
            (None, Some((current, latest))) => messages::mihomo_update_available(
                language,
                self.status.current_version().unwrap_or(current),
                &latest.tag,
            ),
        }
    }

    /// `lagging` is the version TUN still runs while the selected one waits for
    /// authorization.
    pub(super) fn version_items(&self, lagging: Option<&str>, language: Language) -> Vec<CoreItem> {
        let current = self.status.current_version();
        let switching = self.switching_to();
        let item = |tag: &str, detail: String, selected, removable| CoreItem {
            id: if removable { tag } else { "bundled" }.into(),
            title: tag.into(),
            detail: if switching == Some(tag) {
                messages::mihomo_switching(language).into()
            } else {
                detail.into()
            },
            selected,
            active: lagging.or(current) == Some(tag),
            locked: current == Some(tag),
            removable,
            usable: !removable || supported(tag),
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
            if !supported(&version.tag) {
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
            .and_then(canonical_tag);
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
            .then(|| canonical_tag(&snapshot.version))?
            .filter(|running| running != selected)
    }

    pub(super) fn note(&self, lagging: Option<&str>, language: Language) -> String {
        match (lagging, self.status.current_version()) {
            (Some(running), Some(selected)) => {
                messages::mihomo_tun_pending(language, running, selected)
            }
            _ => String::new(),
        }
    }
}

fn newer(tag: &str, other: &str) -> bool {
    clash_client_core::mihomo_core::parse_version(tag)
        > clash_client_core::mihomo_core::parse_version(other)
}

fn published(value: Option<&str>, language: Language) -> Option<String> {
    value?
        .get(..10)
        .map(|date| messages::core_published(language, date))
}

impl App {
    pub(super) fn auto_check_mihomo(&mut self, now: std::time::Instant) -> Task<Message> {
        if !self
            .mihomo_schedule
            .due(self.settings.mihomo_update_interval_minutes, now)
            || self.working
            || !self.queued_actions.is_empty()
        {
            return Task::none();
        }
        self.start_mihomo_check(true)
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

    pub(super) fn start_mihomo_check(&mut self, scheduled: bool) -> Task<Message> {
        let Some(engine) = self.core_engine_handle() else {
            return Task::none();
        };
        self.mihomo_schedule.checked(std::time::Instant::now());
        self.cores.checking = true;
        Task::perform(
            async move {
                let result = Engine::check_mihomo_update_shared(&engine).await;
                recorded(&engine, result).await
            },
            move |result| Message::MihomoCheckFinished(scheduled, result),
        )
    }

    pub(super) fn finish_mihomo_check(
        &mut self,
        scheduled: bool,
        result: Result<CheckOutcome, String>,
    ) {
        self.cores.checking = false;
        if self.exiting {
            return;
        }
        let language = self.presentation_language;
        match result {
            Ok(CheckOutcome::UpToDate { current }) => {
                self.cores.available = None;
                if !scheduled {
                    let text = match self.cores.status.current_version() {
                        Some(active) if active != current => {
                            messages::mihomo_newest_available(language, &current, active)
                        }
                        _ => messages::mihomo_up_to_date(language, &current),
                    };
                    self.show_notice(text, false);
                }
            }
            Ok(CheckOutcome::Available { current, latest }) => {
                self.cores.available = Some((current, latest));
            }
            Err(error) if !scheduled => self.show_notice(error, true),
            Err(_) => {}
        }
    }

    pub(super) fn open_cores(&mut self, open: bool) -> Task<Message> {
        self.cores.open = open;
        if open {
            self.refresh_core_releases()
        } else {
            Task::none()
        }
    }

    /// The previous list stays visible until the new one arrives.
    pub(super) fn refresh_core_releases(&mut self) -> Task<Message> {
        if self.cores.loading {
            return Task::none();
        }
        let Some(engine) = self.engine.clone() else {
            return Task::none();
        };
        self.cores.loading = true;
        self.cores.error.clear();
        Task::perform(
            async move {
                let result = Engine::mihomo_releases_shared(&engine).await;
                recorded(&engine, result).await
            },
            Message::MihomoReleases,
        )
    }

    pub(super) fn finish_core_releases(&mut self, result: Result<Vec<MihomoRelease>, String>) {
        self.cores.loading = false;
        match result {
            Ok(releases) => self.cores.releases = releases,
            Err(error) => self.cores.error = error,
        }
    }

    pub(super) fn start_core_operation(&mut self, operation: Operation) -> Task<Message> {
        if matches!(&operation, Operation::Select(selection) if *selection == self.cores.status.selection)
        {
            return Task::none();
        }
        let Some(engine) = self.core_engine_handle() else {
            return Task::none();
        };
        if operation == Operation::Update {
            self.mihomo_schedule.checked(std::time::Instant::now());
        }
        self.cores.operation = Some(operation.clone());
        Task::perform(
            async move {
                let result = match operation {
                    Operation::Update => Engine::update_mihomo_shared(&engine).await.map(Some),
                    Operation::Install(version) => Engine::install_mihomo_shared(&engine, version)
                        .await
                        .map(Some),
                    Operation::Select(selection) => {
                        Engine::select_mihomo_shared(&engine, selection)
                            .await
                            .map(|()| None)
                    }
                    Operation::Remove(version) => Engine::remove_mihomo_shared(&engine, version)
                        .await
                        .map(|()| None),
                };
                let result = recorded(&engine, result).await;
                let status = engine.lock().await.mihomo_status();
                result.map(|outcome| (outcome, status))
            },
            Message::MihomoFinished,
        )
    }

    pub(super) fn finish_core_operation(
        &mut self,
        result: Result<(Option<UpdateOutcome>, MihomoStatus), String>,
    ) -> Task<Message> {
        let operation = self.cores.operation.take();
        if self.exiting {
            return Task::none();
        }
        let language = self.presentation_language;
        match (operation, result) {
            (_, Err(error)) => self.show_notice(error, true),
            (Some(operation), Ok((outcome, status))) => {
                let active = status.current_version().unwrap_or("-");
                let text = match (operation, outcome) {
                    (_, Some(UpdateOutcome::UpToDate { version })) if version != active => {
                        messages::mihomo_newest_available(language, &version, active)
                    }
                    (_, Some(UpdateOutcome::UpToDate { version })) => {
                        messages::mihomo_up_to_date(language, &version)
                    }
                    (_, Some(UpdateOutcome::Installed { installed, .. }))
                        if installed.tag == active =>
                    {
                        messages::mihomo_updated(language, active)
                    }
                    (_, Some(UpdateOutcome::Installed { installed, .. })) => {
                        messages::mihomo_downloaded(language, &installed.tag)
                    }
                    (Operation::Select(Selection::Auto), None) => {
                        messages::mihomo_automatic(language, active)
                    }
                    (Operation::Remove(version), None) => {
                        messages::mihomo_removed(language, &version)
                    }
                    (_, None) => messages::mihomo_selected(language, active),
                };
                if self.cores.available.as_ref().is_some_and(|(_, latest)| {
                    status.versions.iter().any(|item| item.tag == latest.tag)
                }) {
                    self.cores.available = None;
                }
                self.cores.status = status;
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
    use clash_client_core::mihomo_core::InstalledMihomo;

    fn installed(tag: &str) -> InstalledMihomo {
        InstalledMihomo {
            tag: tag.into(),
            version: tag.trim_start_matches('v').into(),
            asset: String::new(),
            sha256: String::new(),
            published_at: Some("2026-12-24T08:00:00Z".into()),
            installed_at: 0,
            size: 60 * 1024 * 1024,
        }
    }

    fn release(tag: &str) -> MihomoRelease {
        MihomoRelease {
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
        State {
            status: MihomoStatus {
                bundled_version: Some("v1.19.35".into()),
                selection: Selection::Auto,
                active_download: Some("v1.19.36".into()),
                versions: ["v1.19.36", "v1.19.33", "v1.19.20"].map(installed).into(),
            },
            ..Default::default()
        }
    }

    #[test]
    fn versions_are_ordered_with_the_bundled_one_and_mark_what_is_usable() {
        let mut state = state();
        let items = state.version_items(None, Language::SimplifiedChinese);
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
            let items = state.version_items(None, Language::SimplifiedChinese);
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
        assert!(app.cores.loading);
        app.finish_core_releases(Ok(vec![release("v1.19.34")]));
        let _ = app.ui_intent(clash_client_ui::Intent::CoreManager, "false", "");
        assert!(!app.cores.loading);
        let _ = app.ui_intent(clash_client_ui::Intent::CoreManager, "true", "");
        assert!(app.cores.loading && app.cores.releases.len() == 1);

        app.finish_core_releases(Err("连接超时".into()));
        assert_eq!(app.cores.error, "连接超时");
        assert_eq!(app.cores.releases.len(), 1);
        let _ = app.ui_intent(clash_client_ui::Intent::RefreshCores, "", "");
        assert!(app.cores.loading && app.cores.error.is_empty());

        // A manual update check refreshes the visible list as well.
        app.finish_core_releases(Ok(Vec::new()));
        let _ = app.update(Message::CheckMihomoUpdate);
        assert!(app.cores.loading && app.cores.checking);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn pinned_versions_are_checked_until_reminders_are_turned_off() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(Page::Settings);
        app.engine = Some(crate::application::ui_tests::idle_engine(directory.path()));
        app.cores.status = state().status;
        for selection in [
            Selection::Auto,
            Selection::Bundled,
            Selection::Version("v1.19.33".into()),
        ] {
            app.cores.status.selection = selection;
            app.cores.checking = false;
            app.mihomo_schedule = Default::default();
            let _ = app.auto_check_mihomo(std::time::Instant::now());
            assert!(app.cores.checking);
        }
        app.cores.checking = false;
        app.mihomo_schedule = Default::default();
        app.settings.mihomo_update_interval_minutes = 0;
        let _ = app.auto_check_mihomo(std::time::Instant::now());
        assert!(!app.cores.checking);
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
        assert!(app.cores.open);
        let _ = app.update(Message::Key(runtime::keyboard::Event::KeyPressed {
            key: runtime::keyboard::Key::Named(runtime::keyboard::key::Named::Escape),
            modifiers: runtime::keyboard::Modifiers { command: false },
        }));
        assert!(!app.cores.open);
        let _ = app.ui_intent(clash_client_ui::Intent::CoreManager, "true", "");
        let _ = app.ui_intent(clash_client_ui::Intent::Navigate, "0", "");
        assert!(!app.cores.open);

        app.cores.available = Some(("v1.19.35".into(), release("v1.19.36")));
        app.cores.operation = Some(Operation::Install("v1.19.36".into()));
        let status = state().status;
        let _ = app.update(Message::MihomoFinished(Ok((
            Some(UpdateOutcome::Installed {
                installed: installed("v1.19.36"),
                previous_version: None,
            }),
            status,
        ))));
        assert!(app.cores.operation.is_none() && app.cores.available.is_none());
        assert_eq!(app.cores.status.current_version(), Some("v1.19.36"));
        assert!(app.notice.contains("v1.19.36"), "{}", app.notice);

        app.cores.operation = Some(Operation::Select(Selection::Bundled));
        let _ = app.update(Message::MihomoFinished(Err("启动失败".into())));
        assert!(app.cores.operation.is_none() && app.error);
        assert_eq!(app.cores.status.current_version(), Some("v1.19.36"));

        // Asking for the version already chosen must not restart anything.
        let _ = app.ui_intent(clash_client_ui::Intent::SelectCore, "auto", "");
        assert!(app.cores.operation.is_none());
    }
}
