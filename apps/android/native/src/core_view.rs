//! What the core page shows. The page exists only while the preview is on.
use clash_mobile_runtime::{
    Session,
    core::{
        config::{CoreEngine, Language},
        cores::{CoreRelease, Selection},
    },
};

/// Published versions and the request in progress.
#[derive(Default)]
pub(crate) struct Cores {
    pub(crate) releases: Vec<CoreRelease>,
    pub(crate) loading: bool,
    pub(crate) error: String,
    pub(crate) downloading: Option<String>,
}

#[derive(Default)]
pub(crate) struct CoreView {
    pub(crate) preview: bool,
    pub(crate) downloaded_engine: bool,
    /// The version in use, or that would be used.
    pub(crate) version: String,
    pub(crate) automatic: bool,
    pub(crate) busy: bool,
    pub(crate) loading: bool,
    pub(crate) error: String,
    pub(crate) versions: Vec<Row>,
    pub(crate) releases: Vec<Row>,
}

pub(crate) struct Row {
    pub(crate) tag: String,
    pub(crate) detail: String,
    pub(crate) selected: bool,
    pub(crate) active: bool,
    /// A supported version, or a download in progress.
    pub(crate) flag: bool,
}

impl Cores {
    pub(crate) fn view(
        &self,
        session: &Session,
        language: Language,
        bytes: fn(u64) -> String,
    ) -> CoreView {
        if !session.core_preview() {
            return CoreView::default();
        }
        let status = session.core_status();
        let family = session.core_family();
        let running = session.active_engine() != CoreEngine::Mihomo;
        let published = |value: Option<&str>| {
            let date = value?.get(..10)?;
            Some(crate::messages::core_published(language, date))
        };
        CoreView {
            preview: true,
            downloaded_engine: running,
            version: status.active_download.clone().unwrap_or_default(),
            automatic: status.selection == Selection::Auto,
            busy: self.downloading.is_some(),
            loading: self.loading,
            error: self.error.clone(),
            versions: status
                .versions
                .iter()
                .map(|item| {
                    let supported = family.supported(&item.tag);
                    let mut detail = vec![bytes(item.size)];
                    detail.extend(published(item.published_at.as_deref()));
                    if !supported {
                        detail.push(crate::messages::core_incompatible(language).into());
                    }
                    Row {
                        tag: item.tag.clone(),
                        detail: detail.join(" · "),
                        selected: status.selection == Selection::Version(item.tag.clone()),
                        active: running && status.active_download.as_ref() == Some(&item.tag),
                        flag: supported,
                    }
                })
                .collect(),
            releases: self
                .releases
                .iter()
                .filter(|release| !status.versions.iter().any(|item| item.tag == release.tag))
                .map(|release| {
                    let mut detail: Vec<_> = published(release.published_at.as_deref())
                        .into_iter()
                        .collect();
                    detail.push(crate::messages::core_download_size(
                        language,
                        bytes(release.asset_size),
                    ));
                    Row {
                        tag: release.tag.clone(),
                        detail: detail.join(" · "),
                        selected: false,
                        active: false,
                        flag: self.downloading.as_ref() == Some(&release.tag),
                    }
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clash_mobile_runtime::{
        NativeHost,
        core::{config::overrides::Change, cores::InstalledCore, cores::StagedCore},
    };
    use serde_json::{Value, json};

    struct Host;
    impl NativeHost for Host {
        fn request(&self, _: Value) -> anyhow::Result<Value> {
            Ok(json!({"running":false}))
        }
    }

    #[test]
    fn the_page_appears_with_the_preview_and_lists_what_can_be_done() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::open(root.path().into(), std::sync::Arc::new(Host)).unwrap();
        let release = |tag: &str| CoreRelease {
            tag: tag.into(),
            version: tag[1..].into(),
            published_at: Some("2026-12-30T14:30:45Z".into()),
            asset_name: String::new(),
            asset_url: String::new(),
            asset_size: 1,
            asset_sha256: None,
            checksums_url: None,
        };
        let cores = Cores {
            releases: vec![release("v0.1.0-alpha.15"), release("v0.1.0-alpha.14")],
            downloading: Some("v0.1.0-alpha.15".into()),
            ..Default::default()
        };
        let view =
            |session: &Session| cores.view(session, Language::English, |size| format!("{size} B"));
        assert!(!view(&session).preview && view(&session).releases.is_empty());

        let document = session.global_override_document().unwrap();
        session
            .save_global_override(Change {
                text: "# COR: PREVIEW oxidepath\n".into(),
                enabled: true,
                revision: document.revision,
                expected_enabled: false,
            })
            .unwrap();
        let shown = view(&session);
        assert!(shown.preview && shown.busy && shown.automatic && !shown.downloaded_engine);
        assert!(shown.versions.is_empty());
        assert_eq!(
            shown.releases[0].detail,
            "Released 2026-12-30 · 1 B download"
        );
        assert!(shown.releases[0].flag && !shown.releases[1].flag);

        session
            .install_core(StagedCore {
                family: session.core_family(),
                extracted: tempfile::NamedTempFile::new().unwrap(),
                record: InstalledCore {
                    tag: "v0.1.0-alpha.14".into(),
                    version: "0.1.0-alpha.14".into(),
                    asset: String::new(),
                    sha256: "0".repeat(64),
                    published_at: None,
                    installed_at: 1,
                    size: 1,
                },
            })
            .unwrap();
        // An empty file is not a usable core.
        assert!(view(&session).versions.is_empty());
        std::fs::write(
            session
                .core_family()
                .binary_path(&session.store.root, "v0.1.0-alpha.14"),
            b"core",
        )
        .unwrap();
        session.select_engine(CoreEngine::Oxidepath).unwrap();
        let shown = view(&session);
        assert!(shown.downloaded_engine && shown.version == "v0.1.0-alpha.14");
        assert!(shown.versions[0].active && shown.versions[0].flag && !shown.versions[0].selected);
        assert_eq!(shown.releases.len(), 1);
    }
}
