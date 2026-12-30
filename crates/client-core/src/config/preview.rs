use super::Settings;
use std::{
    fs::{File, symlink_metadata},
    io::Read,
    path::Path,
};

const PREFIX: &str = "# COR: PREVIEW";
const MAX_LINE_BYTES: usize = 256;

/// Locally enabled preview feature flags declared on the first line of the
/// saved global override (`merge.yaml`) as `# COR: PREVIEW <feature...>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewFlags {
    all: bool,
    features: Vec<String>,
}

impl PreviewFlags {
    pub fn has(&self, feature: &str) -> bool {
        let target = feature.trim();
        if target.is_empty() {
            return false;
        }
        self.all
            || self
                .features
                .iter()
                .any(|item| item.eq_ignore_ascii_case(target))
    }

    pub fn is_empty(&self) -> bool {
        !self.all && self.features.is_empty()
    }
}

pub fn flags(settings: &Settings, root: Option<&Path>) -> PreviewFlags {
    if !settings.global_override_enabled {
        return PreviewFlags::default();
    }
    let Some(root) = root else {
        return PreviewFlags::default();
    };
    read_override_flags(root).unwrap_or_default()
}

pub fn enabled(settings: &Settings, root: Option<&Path>, feature: &str) -> bool {
    flags(settings, root).has(feature)
}

/// Whether an unsaved global override would turn on `feature`.
pub fn declared(text: &str, feature: &str) -> bool {
    text.lines()
        .next()
        .filter(|line| line.len() <= MAX_LINE_BYTES)
        .and_then(parse_directive_line)
        .is_some_and(|flags| flags.has(feature))
}

fn read_override_flags(root: &Path) -> Option<PreviewFlags> {
    let path = root.join("merge.yaml");
    if !symlink_metadata(&path).is_ok_and(|info| info.is_file()) {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buffer = Vec::new();
    file.take((MAX_LINE_BYTES + 1) as u64)
        .read_to_end(&mut buffer)
        .ok()?;
    let line_end = buffer
        .iter()
        .position(|&byte| byte == b'\n')
        .unwrap_or(buffer.len());
    if line_end > MAX_LINE_BYTES {
        return None;
    }
    let first_line = &buffer[..line_end];
    let first_line = first_line.strip_suffix(b"\r").unwrap_or(first_line);
    let first_line = std::str::from_utf8(first_line).ok()?;
    parse_directive_line(first_line)
}

fn parse_directive_line(line: &str) -> Option<PreviewFlags> {
    let rest = line.strip_prefix(PREFIX)?;
    if rest.is_empty() || !rest.starts_with([' ', '\t']) {
        return None;
    }
    let mut result = PreviewFlags::default();
    for token in rest
        .split(|ch: char| ch.is_ascii_whitespace() || ch == ',')
        .filter(|token| !token.is_empty())
    {
        if !token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return None;
        }
        if token.eq_ignore_ascii_case("all") {
            result.all = true;
        } else {
            result.features.push(token.to_ascii_lowercase());
        }
    }
    (!result.is_empty()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::overrides::GlobalOverride;

    #[test]
    fn parses_generic_preview_directive_lines() {
        let single = parse_directive_line("# COR: PREVIEW christmas").unwrap();
        assert!(single.has("christmas"));
        assert!(single.has("CHRISTMAS"));
        assert!(!single.has("other"));

        let multi = parse_directive_line("# COR: PREVIEW christmas, beta_ui, new-flag").unwrap();
        assert!(multi.has("christmas"));
        assert!(multi.has("beta_ui"));
        assert!(multi.has("new-flag"));
        assert!(!multi.has("unknown"));

        let all = parse_directive_line("# COR: PREVIEW all").unwrap();
        assert!(all.has("christmas"));
        assert!(all.has("future-feature"));

        for invalid in [
            "# COR: NORTH-POLE",
            "# COR: PREVIEW",
            "# COR: PREVIEW   ",
            "# COR: PREVIEWchristmas",
            " # COR: PREVIEW christmas",
            "# COR: PREVIEW christmas;rm",
            "# COR: PREVIEW ../secret",
            "COR: PREVIEW christmas",
        ] {
            assert!(
                parse_directive_line(invalid).is_none(),
                "expected invalid directive to be rejected: {invalid}"
            );
        }
    }

    #[test]
    fn directive_requires_enabled_saved_override_and_stays_valid_yaml() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("merge.yaml");
        let mut settings = Settings::default();

        let text = "# COR: PREVIEW christmas, custom_exp\r\n";
        assert!(declared(text, "custom_exp") && !declared(text, "oxidepath"));
        assert!(!declared("\n# COR: PREVIEW christmas", "christmas"));
        assert!(GlobalOverride::parse(text).is_ok());
        std::fs::write(&path, text).unwrap();

        assert!(!enabled(&settings, Some(root.path()), "christmas"));
        settings.global_override_enabled = true;
        assert!(enabled(&settings, Some(root.path()), "christmas"));
        assert!(enabled(&settings, Some(root.path()), "custom_exp"));
        assert!(!enabled(&settings, Some(root.path()), "other"));

        // Must be on the first line only.
        std::fs::write(&path, "\n# COR: PREVIEW christmas\n").unwrap();
        assert!(!enabled(&settings, Some(root.path()), "christmas"));

        // Overlong first line is rejected safely.
        let long = format!("# COR: PREVIEW {}\n", "a".repeat(MAX_LINE_BYTES));
        std::fs::write(&path, long).unwrap();
        assert!(!enabled(&settings, Some(root.path()), "a"));
    }
}
