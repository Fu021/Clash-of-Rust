use super::{Settings, ThemeMode};
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, symlink_metadata},
    io::{self, Read},
    path::Path,
};

const START: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
const END: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
const PREVIEW: &[u8; 17] = b"# COR: NORTH-POLE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    #[default]
    Automatic,
    Original,
    Christmas,
}

impl Style {
    pub fn is_automatic(&self) -> bool {
        *self == Self::Automatic
    }

    pub fn index(self) -> i32 {
        match self {
            Self::Automatic => 0,
            Self::Original => 1,
            Self::Christmas => 2,
        }
    }

    pub fn from_index(index: &str) -> Option<Self> {
        match index {
            "0" => Some(Self::Automatic),
            "1" => Some(Self::Original),
            "2" => Some(Self::Christmas),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    Default,
    Light,
    Dark,
    Christmas,
    Imported,
}

impl ThemeChoice {
    pub fn from_index(value: &str) -> Option<Self> {
        match value {
            "0" => Some(Self::Default),
            "1" => Some(Self::Light),
            "2" => Some(Self::Dark),
            "3" => Some(Self::Christmas),
            "4" => Some(Self::Imported),
            _ => None,
        }
    }

    pub fn available(self, appearance: &Appearance, pack_installed: bool) -> bool {
        match self {
            Self::Christmas => appearance.unlocked,
            Self::Imported => appearance.unlocked && pack_installed,
            _ => true,
        }
    }

    pub fn apply(self, settings: &mut Settings) {
        settings.theme_pack_disabled = self != Self::Imported;
        match self {
            Self::Default => {
                settings.appearance_style = Style::Automatic;
                settings.theme_mode = Some(ThemeMode::System);
            }
            Self::Light | Self::Dark => {
                settings.appearance_style = Style::Original;
                settings.theme_mode = Some(if self == Self::Light {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                });
            }
            Self::Christmas => settings.appearance_style = Style::Christmas,
            Self::Imported => {}
        }
    }
}

pub struct Appearance {
    pub christmas: bool,
    pub unlocked: bool,
}

impl Appearance {
    pub fn current(settings: &Settings, root: Option<&Path>) -> Self {
        Self::on_date(settings, root, Local::now().date_naive())
    }

    pub fn visible_pack_revision(&self, revision: i32) -> i32 {
        if self.unlocked { revision } else { 0 }
    }

    fn on_date(settings: &Settings, root: Option<&Path>, date: NaiveDate) -> Self {
        let unlocked =
            date >= START || (settings.global_override_enabled && root.is_some_and(has_preview));
        let christmas = unlocked
            && match settings.appearance_style {
                Style::Original => false,
                Style::Christmas => true,
                Style::Automatic => date < END,
            };
        Self {
            christmas,
            unlocked,
        }
    }
}

fn has_preview(root: &Path) -> bool {
    let path = root.join("merge.yaml");
    if !symlink_metadata(&path).is_ok_and(|info| info.is_file()) {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut prefix = [0; PREVIEW.len()];
    if file.read_exact(&mut prefix).is_err() || &prefix != PREVIEW {
        return false;
    }
    let mut ending = [0];
    match file.read_exact(&mut ending) {
        Ok(()) => match ending[0] {
            b'\n' => true,
            b'\r' => file.read_exact(&mut ending).is_ok() && ending[0] == b'\n',
            _ => false,
        },
        Err(error) => error.kind() == io::ErrorKind::UnexpectedEof,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_window_and_manual_styles_have_separate_boundaries() {
        // Use calendar dates independent of START and END so a shifted launch fails here.
        let date = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        for (day, unlocked, automatic) in [
            (19, false, false),
            (20, true, true),
            (26, true, true),
            (27, true, false),
        ] {
            let mut settings = Settings::default();
            let current = |settings: &Settings| Appearance::on_date(settings, None, date(day));
            assert_eq!(current(&settings).unlocked, unlocked);
            assert_eq!(current(&settings).christmas, automatic);
            for choice in [ThemeChoice::Light, ThemeChoice::Dark] {
                choice.apply(&mut settings);
                assert!(!current(&settings).christmas);
            }
            ThemeChoice::Christmas.apply(&mut settings);
            assert_eq!(current(&settings).christmas, unlocked);
            ThemeChoice::Default.apply(&mut settings);
            assert_eq!(current(&settings).christmas, automatic);
        }
    }

    #[test]
    fn imported_theme_waits_for_the_appearance_unlock() {
        let settings = Settings::default();
        for (date, available) in [
            (START.pred_opt().unwrap(), false),
            (START, true),
            (END, true),
        ] {
            let appearance = Appearance::on_date(&settings, None, date);
            assert_eq!(
                ThemeChoice::Imported.available(&appearance, true),
                available
            );
            assert!(!ThemeChoice::Imported.available(&appearance, false));
            assert_eq!(
                appearance.visible_pack_revision(7),
                if available { 7 } else { 0 }
            );
            assert!(ThemeChoice::Light.available(&appearance, false));
        }
    }

    #[test]
    fn only_the_enabled_saved_first_line_previews_the_style() {
        let root = tempfile::tempdir().unwrap();
        let mut settings = Settings::default();
        let date = START.pred_opt().unwrap();
        let path = root.path().join("merge.yaml");
        let preview = |settings: &Settings| Appearance::on_date(settings, Some(root.path()), date);
        std::fs::write(&path, PREVIEW).unwrap();
        assert!(!preview(&settings).unlocked);
        settings.global_override_enabled = true;
        assert!(preview(&settings).christmas);
        for (text, expected) in [
            ("# COR: NORTH-POLE\r\n{}\r\n", true),
            ("# COR: NORTH-POLE\n{}\n", true),
            ("\n# COR: NORTH-POLE\n", false),
            ("# COR: NORTH-POLE extra", false),
            (" # COR: NORTH-POLE", false),
        ] {
            std::fs::write(&path, text).unwrap();
            let appearance = preview(&settings);
            assert_eq!(appearance.christmas, expected);
            assert_eq!(appearance.unlocked, expected);
        }
        std::fs::write(&path, PREVIEW).unwrap();
        assert!(!Appearance::on_date(&settings, Some(root.path()), END).christmas);
        settings.appearance_style = Style::Original;
        assert!(preview(&settings).unlocked);
        assert!(!preview(&settings).christmas);
        assert!(!Appearance::on_date(&settings, Some(root.path()), START).christmas);
        settings.appearance_style = Style::Christmas;
        assert!(preview(&settings).christmas);
        settings.global_override_enabled = false;
        assert!(!preview(&settings).unlocked);
        assert!(!preview(&settings).christmas);
    }

    #[test]
    fn saved_appearance_round_trips_without_changing_old_settings() {
        let settings = Settings::default();
        let mut value = serde_json::to_value(&settings).unwrap();
        assert!(value.get("appearance_style").is_none());
        assert_eq!(
            serde_json::from_value::<Settings>(value.clone())
                .unwrap()
                .appearance_style,
            Style::Automatic
        );
        value["appearance_style"] = serde_json::json!("christmas");
        assert!(value.get("hide_seasonal_greeting").is_none());
        value["hide_seasonal_greeting"] = serde_json::json!(true);
        let saved: Settings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(saved.appearance_style, Style::Christmas);
        assert!(saved.hide_seasonal_greeting);
        assert!(settings.presentation_change_only(&saved));
        assert_eq!(serde_json::to_value(saved).unwrap(), value);
    }

    #[test]
    fn selecting_an_imported_theme_keeps_the_underlying_builtin_preference() {
        let mut settings = Settings::default();
        assert!(!settings.theme_pack_disabled);
        ThemeChoice::Light.apply(&mut settings);
        assert!(settings.theme_pack_disabled);
        assert_eq!(settings.theme_mode, Some(ThemeMode::Light));
        assert!(!Appearance::on_date(&settings, None, START).christmas);
        let builtin = settings.clone();
        ThemeChoice::Imported.apply(&mut settings);
        assert!(!settings.theme_pack_disabled);
        assert!(builtin.presentation_change_only(&settings));
        assert_eq!(settings.theme_mode, Some(ThemeMode::Light));
        assert_eq!(settings.appearance_style, Style::Original);
        ThemeChoice::Default.apply(&mut settings);
        assert_eq!(settings.theme_mode, Some(ThemeMode::System));
        assert!(Appearance::on_date(&settings, None, START).christmas);
        assert!(!Appearance::on_date(&settings, None, END).christmas);
    }
}
