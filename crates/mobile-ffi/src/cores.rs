//! Choosing and managing the optional downloaded core. The bundled one is
//! updated together with the app.
use super::{Session, atomic_write, core, effective_ipv6};
use anyhow::{Context, Result, ensure};
use core::{
    config::CoreEngine,
    cores::{CoreStatus, Family, InstalledCore, Selection, StagedCore},
};
use serde_json::json;

const KIND: CoreEngine = CoreEngine::Oxidepath;

impl Session {
    /// Whether the global override offers the optional core.
    pub fn core_preview(&self) -> bool {
        core::config::oxidepath_preview_enabled(&self.settings, Some(&self.store.root))
    }

    /// The core that runs now, or would run once started.
    pub fn active_engine(&self) -> CoreEngine {
        match self.downloaded_core(&self.settings) {
            Some(_) => self.settings.core_engine,
            None => CoreEngine::Mihomo,
        }
    }

    pub fn ensure_bundled_core(&self) -> Result<()> {
        ensure!(
            self.active_engine() != KIND,
            "Claude 保护需要 Mihomo 内核，请先停用 {}",
            self.core_family().label
        );
        Ok(())
    }

    pub fn core_status(&self) -> CoreStatus {
        self.core_family().status(&self.store.root, None)
    }

    pub fn core_family(&self) -> &'static Family {
        KIND.family()
    }

    pub fn select_engine(&mut self, engine: CoreEngine) -> Result<()> {
        self.settings.require_mutable()?;
        if engine == KIND {
            ensure!(
                self.core_preview(),
                "请先在全局覆写首行添加 # COR: PREVIEW oxidepath 并启用全局覆写"
            );
            ensure!(
                self.core_status().active_download.is_some(),
                "尚未下载 {} 内核",
                self.core_family().label
            );
        }
        let mut next = self.settings.clone();
        next.core_engine = engine;
        self.commit_settings(next)
    }

    /// Add a downloaded version. It is removed again if the running core
    /// follows the newest version and this one does not start.
    pub fn install_core(&mut self, staged: StagedCore) -> Result<InstalledCore> {
        self.settings.require_mutable()?;
        let family = staged.family;
        let previous = self.downloaded_core(&self.settings);
        let item = staged.commit(&self.store.root)?;
        if let Err(error) = self.apply_core(previous) {
            let removed = family.remove_version(&self.store.root, &item.tag);
            self.restore_core().context("内核恢复也失败")?;
            removed?;
            return Err(error);
        }
        Ok(item)
    }

    pub fn select_core(&mut self, selection: Selection) -> Result<()> {
        self.settings.require_mutable()?;
        let family = self.core_family();
        let root = self.store.root.clone();
        if let Selection::Version(tag) = &selection {
            ensure!(
                family
                    .installed_versions(&root)
                    .iter()
                    .any(|item| item.tag == *tag),
                "未下载 {} {tag}",
                family.label
            );
            family.require_supported(tag)?;
        }
        let previous = self.downloaded_core(&self.settings);
        let saved = family.selection(&root);
        family.save_selection(&root, &selection)?;
        if let Err(error) = self.apply_core(previous) {
            family.save_selection(&root, &saved)?;
            self.restore_core().context("内核恢复也失败")?;
            return Err(error);
        }
        Ok(())
    }

    pub fn remove_core(&mut self, version: &str) -> Result<()> {
        self.settings.require_mutable()?;
        let family = self.core_family();
        let label = family.label;
        let root = &self.store.root;
        let tag = family.canonical_tag(version).context("内核版本号无效")?;
        // Any version may go while the bundled core runs the proxy.
        ensure!(
            self.active_engine() != KIND || self.core_status().active_download != Some(tag.clone()),
            "{label} {tag} 正在使用，请先切换到其他版本"
        );
        family.remove_version(root, &tag)?;
        if family.selection(root) == Selection::Version(tag) {
            family.save_selection(root, &Selection::Auto)?;
        }
        Ok(())
    }

    /// Reload if another core file is chosen than `previous`.
    fn apply_core(&mut self, previous: Option<std::path::PathBuf>) -> Result<()> {
        if self.downloaded_core(&self.settings) == previous || !self.running {
            return Ok(());
        }
        self.restore_core()
    }

    fn restore_core(&mut self) -> Result<()> {
        if !self.running {
            return Ok(());
        }
        let raw = self.runtime(&self.settings)?;
        self.native
            .request(json!({"op":"reload","config":raw,"ipv6":effective_ipv6(&self.settings)}))?;
        atomic_write(&self.store.runtime().join("config.yaml"), raw.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DOWNLOADED_CORE, NativeHost};
    use serde_json::Value;
    use std::{
        io::Write,
        sync::{Arc, Mutex},
    };

    /// Records the core named by each configuration and refuses one of them.
    #[derive(Default)]
    struct Host {
        cores: Mutex<Vec<String>>,
        refuse: Mutex<String>,
    }

    impl NativeHost for Host {
        fn request(&self, request: Value) -> Result<Value> {
            if ["initialize", "reload"].contains(&request["op"].as_str().unwrap()) {
                let config = request["config"].as_str().unwrap();
                let core = config
                    .strip_prefix(DOWNLOADED_CORE)
                    .map_or("bundled", |rest| rest.lines().next().unwrap())
                    .to_owned();
                let refuse = self.refuse.lock().unwrap();
                if !refuse.is_empty() && core.contains(refuse.as_str()) {
                    anyhow::bail!("refused core");
                }
                let core = core.rsplit('/').nth(1).unwrap_or(&core).to_owned();
                self.cores.lock().unwrap().push(core);
            }
            Ok(json!({"running":!self.cores.lock().unwrap().is_empty()}))
        }
    }

    fn staged(tag: &str) -> StagedCore {
        let mut extracted = tempfile::NamedTempFile::new().unwrap();
        extracted.write_all(b"core").unwrap();
        StagedCore {
            family: KIND.family(),
            extracted,
            record: InstalledCore {
                tag: tag.into(),
                version: tag.trim_start_matches('v').into(),
                asset: "fixture".into(),
                sha256: "0".repeat(64),
                published_at: None,
                installed_at: 1,
                size: 4,
            },
        }
    }

    fn preview(session: &mut Session, text: &str) -> Result<()> {
        let document = session.global_override_document()?;
        session.save_global_override(core::config::overrides::Change {
            text: text.into(),
            enabled: true,
            revision: document.revision,
            expected_enabled: session.settings.global_override_enabled,
        })
    }

    #[test]
    fn the_optional_core_follows_the_preview_and_rolls_back() {
        let root = tempfile::tempdir().unwrap();
        let host = Arc::new(Host::default());
        let mut session = Session::open(root.path().into(), host.clone()).unwrap();
        session.attach_or_initialize().unwrap();
        let ran = || host.cores.lock().unwrap().last().cloned();
        let (old, new) = ("v0.1.0-alpha.14", "v0.1.0-alpha.15");

        assert!(!session.core_preview());
        assert!(session.select_engine(KIND).is_err());
        preview(&mut session, "# COR: PREVIEW oxidepath\n").unwrap();
        assert!(session.core_preview());
        let error = session.select_engine(KIND).unwrap_err();
        assert!(error.to_string().contains("尚未下载"), "{error}");

        session.install_core(staged(old)).unwrap();
        assert_eq!(ran().as_deref(), Some("bundled"));
        session.select_engine(KIND).unwrap();
        assert_eq!(ran().as_deref(), Some(old));
        assert_eq!(session.active_engine(), KIND);
        // A cold start of the VPN service runs the same core.
        let cold = || Session::cold_android_runtime(root.path(), true).unwrap().0;
        assert_eq!(cold(), session.runtime(&session.settings).unwrap());

        // The newest version is used at once, unless it does not start.
        *host.refuse.lock().unwrap() = new.into();
        assert!(session.install_core(staged(new)).is_err());
        assert_eq!(ran().as_deref(), Some(old));
        assert_eq!(session.core_status().versions.len(), 1);
        host.refuse.lock().unwrap().clear();
        session.install_core(staged(new)).unwrap();
        assert_eq!(ran().as_deref(), Some(new));

        *host.refuse.lock().unwrap() = old.into();
        let pinned = Selection::Version(old.into());
        assert!(session.select_core(pinned.clone()).is_err());
        assert_eq!(session.core_status().selection, Selection::Auto);
        assert_eq!(ran().as_deref(), Some(new));
        host.refuse.lock().unwrap().clear();
        session.select_core(pinned).unwrap();
        assert_eq!(ran().as_deref(), Some(old));

        assert!(session.remove_core(old).is_err());
        session.remove_core(new).unwrap();
        assert!(cold().starts_with(DOWNLOADED_CORE));

        // Protection needs the bundled core.
        let error = session.ensure_bundled_core().unwrap_err();
        assert!(error.to_string().contains("Mihomo"), "{error}");

        // Removing the instruction returns to the bundled core at once, also
        // while the built-in profile ignores the override itself.
        assert!(session.profile_builtin(&session.profile().id));
        preview(&mut session, "# notes\n").unwrap();
        assert_eq!(ran().as_deref(), Some("bundled"));
        assert_eq!(session.active_engine(), CoreEngine::Mihomo);
        session.ensure_bundled_core().unwrap();
        assert!(!cold().starts_with(DOWNLOADED_CORE));
        session.remove_core(old).unwrap();
    }

    #[test]
    fn the_downloaded_core_receives_no_options_of_the_bundled_one() {
        let raw = "# cor-core: /core\ntun: {enable: false}\ncor-tailscale: {udp: true}\ncor-application-rules: {schema: 1}\nexternal-controller: 127.0.0.1:9\nsecret: s\n";
        let config = crate::downloaded_core_config(raw, Some(7)).unwrap();
        assert!(!config.contains("cor-"), "{config}");
        let value: yaml_serde::Value = yaml_serde::from_str(&config).unwrap();
        assert_eq!(value["tun"]["file-descriptor"].as_i64(), Some(7));
        assert_eq!(value["tun"]["auto-route"].as_bool(), Some(false));
        let config = crate::downloaded_core_config(raw, None).unwrap();
        let value: yaml_serde::Value = yaml_serde::from_str(&config).unwrap();
        assert_eq!(value["tun"]["enable"].as_bool(), Some(false));
        assert_eq!(
            crate::runtime_controller(raw).unwrap(),
            ("127.0.0.1:9".into(), "s".into())
        );
    }
}
