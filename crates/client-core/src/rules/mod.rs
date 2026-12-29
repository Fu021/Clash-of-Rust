//! Per-subscription edits. Original YAML is never rewritten; identities survive
//! subscription updates without copying the subscription's rule text into settings.
use crate::config::{Language, SUBSCRIPTION_RULES, Settings, parse_profile};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use yaml_serde::{Mapping, Value};

pub const FORM_TYPES: [&str; 18] = [
    "DOMAIN",
    "DOMAIN-SUFFIX",
    "DOMAIN-KEYWORD",
    "DOMAIN-REGEX",
    "GEOSITE",
    "GEOIP",
    "IP-CIDR",
    "IP-CIDR6",
    "IP-ASN",
    "SRC-IP-CIDR",
    "SRC-PORT",
    "DST-PORT",
    "NETWORK",
    "IN-PORT",
    "IN-TYPE",
    "RULE-SET",
    "DSCP",
    "MATCH",
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileRules {
    pub enabled: [bool; 5],
    pub custom: Vec<CustomRule>,
    /// Only persisted after an explicit reorder. Contains identities, not rule text.
    pub order: Vec<String>,
}
impl ProfileRules {
    pub fn for_profile(settings: &Settings, id: &str, builtin: bool) -> Arc<Self> {
        settings.rule_profiles.get(id).cloned().unwrap_or_else(|| {
            Arc::new(Self {
                enabled: if builtin {
                    [false; 5]
                } else {
                    settings.rule_overrides.enabled
                },
                ..Self::default()
            })
        })
    }
    pub fn validate(&self) -> Result<()> {
        if self.custom.len() > 1000 {
            bail!("自定义规则不能超过 1000 条");
        }
        let mut ids = BTreeSet::new();
        for rule in &self.custom {
            uuid::Uuid::parse_str(&rule.id).context("自定义规则 ID 无效")?;
            if !ids.insert(&rule.id) {
                bail!("自定义规则 ID 重复");
            }
            // Disabled rules still need valid syntax; the core validates enabled
            // rules and referenced policies/providers before committing a draft.
            parts(&rule.rule)?;
        }
        if self.order.iter().any(|id| id.len() > 80) {
            bail!("规则排序标识无效");
        }
        let unique: BTreeSet<_> = self.order.iter().collect();
        if unique.len() != self.order.len() {
            bail!("规则排序不能包含重复项");
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomRule {
    pub id: String,
    pub rule: String,
    pub enabled: bool,
}
/// Stream a draft revision without allocating another copy of all rule text.
pub fn revision(rules: &ProfileRules) -> Result<String> {
    struct HashWriter(Sha256);
    impl std::io::Write for HashWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = HashWriter(Sha256::new());
    serde_json::to_writer(&mut writer, rules)?;
    Ok(crate::file_hash::hex(writer.0.finalize()))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Custom,
    Shortcut,
    Subscription,
}
impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Custom => "自定义",
            Self::Shortcut => "快捷规则",
            Self::Subscription => "订阅",
        })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub raw: Arc<str>,
    pub source: Source,
    pub enabled: bool,
    pub duplicate: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    pub profile_id: String,
    pub builtin: bool,
    pub original: Vec<Row>,
    pub policies: Vec<String>,
    pub included: [bool; 5],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutStatus {
    pub profile_id: String,
    pub builtin: bool,
    pub included: [bool; 5],
}

impl ShortcutStatus {
    pub fn from_raw(id: &str, builtin: bool, raw: &str) -> Result<Self> {
        let map = parse_profile(raw)?;
        let mut included = [false; 5];
        for rule in source_rules(&map)? {
            mark_shortcuts(&mut included, rule?);
        }
        Ok(Self {
            profile_id: id.to_owned(),
            builtin,
            included,
        })
    }
}

impl Document {
    pub fn from_raw(id: &str, builtin: bool, raw: &str) -> Result<Self> {
        let map = parse_profile(raw)?;
        let original = original_rows(&map)?;
        let mut included = [false; 5];
        for row in &original {
            mark_shortcuts(&mut included, &row.raw);
        }
        let mut policies: BTreeSet<String> = ["DIRECT", "REJECT", "REJECT-DROP", "PASS"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        for key in ["proxy-groups", "proxies"] {
            if let Some(Value::Sequence(items)) = map.get(Value::from(key)) {
                for item in items {
                    if let Some(name) = item.get("name").and_then(Value::as_str) {
                        policies.insert(name.to_owned());
                    }
                }
            }
        }
        Ok(Self {
            profile_id: id.to_owned(),
            builtin,
            original,
            policies: policies.into_iter().collect(),
            included,
        })
    }
    pub fn shortcut_status(&self) -> ShortcutStatus {
        ShortcutStatus {
            profile_id: self.profile_id.clone(),
            builtin: self.builtin,
            included: self.included,
        }
    }

    pub fn rows(&self, draft: &ProfileRules) -> (Vec<Row>, Vec<String>) {
        let (rows, mut warnings) = compose(&self.original, draft, self.builtin);
        let mut missing = BTreeSet::new();
        for custom in draft.custom.iter().filter(|r| r.enabled) {
            if let Ok(parts) = parts(&custom.rule)
                && parts.kind != "SUB-RULE"
                && !self.policies.iter().any(|p| p == parts.policy)
            {
                missing.insert(parts.policy);
            }
        }
        for policy in missing {
            warnings.push(format!(
                "订阅中未找到策略“{policy}”，请确认名称或改选策略；应用时会再次校验。"
            ));
        }
        (rows, warnings)
    }
}

pub fn warning_in(warning: &str, language: Language) -> Cow<'_, str> {
    if language != Language::English {
        return warning.into();
    }
    for (prefix, suffix, english_prefix, english_suffix) in [
        (
            "有 ",
            " 条自定义规则已包含在订阅或其他规则中，保留原规则，不重复加入。",
            "Skipped duplicate custom rules already present in the subscription or other rules (",
            ").",
        ),
        (
            "订阅更新后有 ",
            " 条原规则已删除或更改；旧排序引用已跳过，可恢复订阅顺序重新整理。",
            "Skipped stale ordering references (",
            ") to subscription rules that were removed or changed. Restore the subscription order to reorder the rules.",
        ),
        (
            "MATCH 之后有 ",
            " 条规则不会被匹配，请检查顺序。",
            "Rules after MATCH will never be evaluated (",
            " affected). Check the rule order.",
        ),
    ] {
        if let Some(count) = warning
            .strip_prefix(prefix)
            .and_then(|value| value.strip_suffix(suffix))
            && !count.is_empty()
            && count.bytes().all(|byte| byte.is_ascii_digit())
        {
            return format!("{english_prefix}{count}{english_suffix}").into();
        }
    }
    if let Some(policy) = warning
        .strip_prefix("订阅中未找到策略“")
        .and_then(|value| value.strip_suffix("”，请确认名称或改选策略；应用时会再次校验。"))
    {
        return format!(
            "Policy “{policy}” was not found in the subscription. Check its name or choose another policy. It will be validated again when you apply the rules."
        )
        .into();
    }
    warning.into()
}

pub struct Parts<'a> {
    pub kind: &'a str,
    pub payload: &'a str,
    pub policy: &'a str,
    pub no_resolve: bool,
}
/// Split only top-level commas, so logical rules remain editable in text mode.
pub fn parts(raw: &str) -> Result<Parts<'_>> {
    parse_parts(raw, false)
}
/// Convert an unfinished editor draft without requiring its fields yet.
pub fn draft_parts(raw: &str) -> Result<Parts<'_>> {
    parse_parts(raw, true)
}
fn parse_parts(raw: &str, draft: bool) -> Result<Parts<'_>> {
    if raw.len() > 8192 || raw.contains(['\n', '\r', '\0']) {
        bail!("规则应为单行文本，且不超过 8192 字节");
    }
    let raw = raw.trim();
    let mut fields = Vec::new();
    let logical = ["AND,", "OR,", "NOT,", "SUB-RULE,"]
        .iter()
        .any(|prefix| raw.starts_with(prefix));
    let mut depth = 0usize;
    let mut begin = 0;
    for (index, ch) in raw.char_indices() {
        match ch {
            '(' if logical => depth += 1,
            ')' if logical => {
                depth = depth.checked_sub(1).context("规则括号不匹配")?;
            }
            ',' if depth == 0 => {
                fields.push((begin, index));
                begin = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        bail!("规则括号不匹配");
    }
    fields.push((begin, raw.len()));
    let field = |i: usize| raw[fields[i].0..fields[i].1].trim();
    let kind = field(0);
    if kind.is_empty()
        || !kind
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c == b'-' || c.is_ascii_digit())
    {
        bail!("规则类型无效，应使用 DOMAIN、GEOIP、MATCH 等大写类型");
    }
    let no_resolve = fields.len() > 2 && field(fields.len() - 1).eq_ignore_ascii_case("no-resolve");
    let count = fields.len() - usize::from(no_resolve);
    if (kind == "MATCH" && count != 2) || (kind != "MATCH" && count != 3) {
        bail!("规则格式应为 类型,内容,策略（MATCH 为 MATCH,策略）");
    }
    let policy = field(count - 1);
    if !draft && policy.is_empty() {
        bail!("请选择规则策略");
    }
    let payload = if count == 3 { field(1) } else { "" };
    if !draft && count == 3 && payload.is_empty() {
        bail!("规则内容不能为空");
    }
    Ok(Parts {
        kind,
        payload,
        policy,
        no_resolve,
    })
}
fn source_rules(map: &Mapping) -> Result<impl Iterator<Item = Result<&str>>> {
    let rules: &[Value] = match map.get(Value::from("rules")) {
        None | Some(Value::Null) => &[],
        Some(Value::Sequence(rules)) => rules,
        _ => bail!("订阅 rules 必须是规则列表"),
    };
    Ok(rules
        .iter()
        .map(|rule| rule.as_str().context("订阅规则必须是字符串")))
}

fn mark_shortcuts(included: &mut [bool; 5], rule: &str) {
    for (included, shortcut) in included.iter_mut().zip(SUBSCRIPTION_RULES) {
        *included = *included || same_shortcut(rule, shortcut);
    }
}

fn original_rows(map: &Mapping) -> Result<Vec<Row>> {
    let mut occurrences = BTreeMap::<String, usize>::new();
    source_rules(map)?
        .map(|rule| {
            let raw = rule?;
            let digest = Sha256::digest(raw.trim().as_bytes());
            let hash = crate::file_hash::hex(&digest[..16]);
            let occurrence = occurrences.entry(hash.clone()).or_default();
            let id = format!("s:{hash}:{occurrence}");
            *occurrence += 1;
            Ok(Row {
                id,
                raw: Arc::from(raw),
                source: Source::Subscription,
                enabled: true,
                duplicate: false,
            })
        })
        .collect()
}
pub fn same_shortcut(a: &str, b: &str) -> bool {
    let mut a = a.split(',').map(str::trim);
    let mut b = b.split(',').map(str::trim);
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => {}
            _ => return false,
        }
    }
}

pub fn ensure_unique_enabled(rows: &[Row], raw: &str, selected: Option<&str>) -> Result<()> {
    let shortcut = SUBSCRIPTION_RULES
        .iter()
        .find(|shortcut| same_shortcut(raw, shortcut));
    if rows.iter().any(|row| {
        row.enabled
            && Some(row.id.as_str()) != selected
            && (row.raw.trim() == raw.trim()
                || shortcut.is_some_and(|shortcut| same_shortcut(&row.raw, shortcut)))
    }) {
        bail!("已有相同的启用规则，请修改原规则或调整顺序");
    }
    Ok(())
}

fn compose(original: &[Row], draft: &ProfileRules, builtin: bool) -> (Vec<Row>, Vec<String>) {
    let mut rows: Vec<Row> = Vec::with_capacity(original.len() + draft.custom.len() + 5);
    let mut warnings = Vec::new();
    let mut duplicates = 0;
    for rule in &draft.custom {
        let shortcut = SUBSCRIPTION_RULES
            .iter()
            .find(|shortcut| same_shortcut(&rule.rule, shortcut));
        let duplicate = rule.enabled
            && original.iter().chain(rows.iter()).any(|row: &Row| {
                row.enabled
                    && (row.raw.trim() == rule.rule.trim()
                        || shortcut.is_some_and(|shortcut| same_shortcut(&row.raw, shortcut)))
            });
        duplicates += usize::from(duplicate);
        rows.push(Row {
            id: format!("c:{}", rule.id),
            raw: Arc::from(rule.rule.as_str()),
            source: Source::Custom,
            enabled: rule.enabled && !duplicate,
            duplicate,
        });
    }
    if duplicates > 0 {
        warnings.push(format!(
            "有 {duplicates} 条自定义规则已包含在订阅或其他规则中，保留原规则，不重复加入。"
        ));
    }
    for (i, raw) in SUBSCRIPTION_RULES.iter().enumerate() {
        if !builtin
            && draft.enabled[i]
            && !original
                .iter()
                .chain(rows.iter().filter(|row| row.enabled))
                .any(|row| same_shortcut(&row.raw, raw))
        {
            rows.push(Row {
                id: format!("q:{i}"),
                raw: Arc::from(*raw),
                source: Source::Shortcut,
                enabled: true,
                duplicate: false,
            });
        }
    }
    rows.extend_from_slice(original);
    if !draft.order.is_empty() {
        let mut remaining: BTreeMap<String, Row> =
            rows.into_iter().map(|row| (row.id.clone(), row)).collect();
        rows = Vec::with_capacity(remaining.len());
        let mut missing = 0;
        for id in &draft.order {
            if let Some(row) = remaining.remove(id) {
                rows.push(row);
            } else if id.starts_with("s:") {
                missing += 1;
            }
        }
        if missing > 0 {
            warnings.push(format!("订阅更新后有 {missing} 条原规则已删除或更改；旧排序引用已跳过，可恢复订阅顺序重新整理。"));
        }
        // Bucket new rows before a surviving original neighbour. This is
        // O(n log n), including a completely replaced, very large subscription.
        let positions: BTreeMap<_, _> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.as_str(), i))
            .collect();
        let fallback = rows
            .iter()
            .position(|r| r.raw.trim_start().starts_with("MATCH,"))
            .unwrap_or(rows.len());
        let mut buckets: BTreeMap<usize, (Vec<Row>, Vec<Row>)> = BTreeMap::new();
        let mut next = fallback;
        for original in original.iter().rev() {
            if let Some(&at) = positions.get(original.id.as_str()) {
                next = at;
            } else if let Some(row) = remaining.remove(&original.id) {
                buckets.entry(next).or_default().1.push(row);
            }
        }
        for (_, upstream) in buckets.values_mut() {
            upstream.reverse();
        }
        let custom_at = rows
            .iter()
            .position(|r| r.source != Source::Custom)
            .unwrap_or(rows.len());
        for rule in &draft.custom {
            if let Some(row) = remaining.remove(&format!("c:{}", rule.id)) {
                buckets.entry(custom_at).or_default().0.push(row);
            }
        }
        let shortcut_at = rows
            .iter()
            .position(|r| r.source == Source::Subscription)
            .unwrap_or(rows.len());
        for i in 0..5 {
            if let Some(row) = remaining.remove(&format!("q:{i}")) {
                buckets.entry(shortcut_at).or_default().0.push(row);
            }
        }
        let mut merged = Vec::with_capacity(
            rows.len()
                + buckets
                    .values()
                    .map(|(a, b)| a.len() + b.len())
                    .sum::<usize>(),
        );
        for (at, row) in rows.into_iter().enumerate() {
            if let Some((extra, upstream)) = buckets.remove(&at) {
                merged.extend(extra);
                merged.extend(upstream);
            }
            merged.push(row);
        }
        for (extra, upstream) in buckets.into_values() {
            merged.extend(extra);
            merged.extend(upstream);
        }
        rows = merged;
    }
    if let Some(at) = rows
        .iter()
        .position(|r| r.enabled && r.raw.trim_start().starts_with("MATCH,"))
    {
        let hidden = rows[at + 1..].iter().filter(|r| r.enabled).count();
        if hidden > 0 {
            warnings.push(format!(
                "MATCH 之后有 {hidden} 条规则不会被匹配，请检查顺序。"
            ));
        }
    }
    (rows, warnings)
}
pub fn apply(map: &mut Mapping, draft: &ProfileRules, builtin: bool) -> Result<()> {
    draft.validate()?;
    let original = original_rows(map)?;
    let (rows, _) = compose(&original, draft, builtin);
    map.insert(
        Value::from("rules"),
        Value::Sequence(
            rows.into_iter()
                .filter(|r| r.enabled)
                .map(|r| Value::from(r.raw.as_ref()))
                .collect(),
        ),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_status_matches_full_document_and_checks_every_rule() {
        let raw =
            "proxies: []\nrules:\n  - ' geosite , CATEGORY-ADS-ALL , reject '\n  - MATCH,DIRECT\n";
        let full = Document::from_raw("fixture", false, raw).unwrap();
        let summary = ShortcutStatus::from_raw("fixture", false, raw).unwrap();
        assert_eq!(summary.profile_id, full.profile_id);
        assert_eq!(summary.builtin, full.builtin);
        assert_eq!(summary.included, full.included);
        assert!(summary.included[0]);
        let malformed = format!("{raw}  - 42\n");
        assert_eq!(
            ShortcutStatus::from_raw("fixture", false, &malformed)
                .unwrap_err()
                .to_string(),
            Document::from_raw("fixture", false, &malformed)
                .unwrap_err()
                .to_string()
        );
    }

    #[test]
    fn warnings_translate_at_presentation_and_preserve_unknown_text() {
        let cases = [
            (
                "有 12 条自定义规则已包含在订阅或其他规则中，保留原规则，不重复加入。",
                "Skipped duplicate custom rules already present in the subscription or other rules (12).",
            ),
            (
                "订阅更新后有 2 条原规则已删除或更改；旧排序引用已跳过，可恢复订阅顺序重新整理。",
                "Skipped stale ordering references (2) to subscription rules that were removed or changed. Restore the subscription order to reorder the rules.",
            ),
            (
                "MATCH 之后有 3 条规则不会被匹配，请检查顺序。",
                "Rules after MATCH will never be evaluated (3 affected). Check the rule order.",
            ),
            (
                "订阅中未找到策略“店铺“香港”；東京”，请确认名称或改选策略；应用时会再次校验。",
                "Policy “店铺“香港”；東京” was not found in the subscription. Check its name or choose another policy. It will be validated again when you apply the rules.",
            ),
        ];
        for (raw, english) in cases {
            assert_eq!(warning_in(raw, Language::SimplifiedChinese), raw);
            assert_eq!(warning_in(raw, Language::English), english);
        }
        for raw in [
            "订阅更新后有供应商提示；请保留原文",
            "MATCH 之后有 不明 条规则不会被匹配，请检查顺序。",
        ] {
            assert_eq!(warning_in(raw, Language::English), raw);
        }
    }

    fn document(rules: &[&str]) -> Document {
        let raw =
            yaml_serde::to_string(&serde_json::json!({"proxies": [], "rules": rules})).unwrap();
        Document::from_raw("test", false, &raw).unwrap()
    }
    fn custom(raw: &str, enabled: bool) -> CustomRule {
        CustomRule {
            id: uuid::Uuid::new_v4().to_string(),
            rule: raw.into(),
            enabled,
        }
    }
    #[test]
    fn defaults_and_existing_shortcuts_preserve_subscription() {
        let doc = document(&["GEOSITE, CN ,direct", "MATCH,DIRECT"]);
        assert!(doc.included[3]);
        let draft = ProfileRules {
            enabled: [true; 5],
            ..Default::default()
        };
        let (rows, _) = doc.rows(&draft);
        assert_eq!(rows.len(), 6);
        assert_eq!(&*rows[4].raw, "GEOSITE, CN ,direct");
        assert_eq!(doc.rows(&ProfileRules::default()).0.len(), 2);
    }
    #[test]
    fn enabled_shortcuts_reach_runtime_before_the_fallback_even_with_a_saved_order() {
        let raw = "proxies: []\nrules: [\"DOMAIN,a.test,REJECT\", \"MATCH,REJECT\"]";
        let doc = document(&["DOMAIN,a.test,REJECT", "MATCH,REJECT"]);
        for order in [
            Vec::new(),
            [1, 0].map(|index| doc.original[index].id.clone()).to_vec(),
        ] {
            let mut map = parse_profile(raw).unwrap();
            let draft = ProfileRules {
                enabled: [false, false, false, true, true],
                order,
                ..Default::default()
            };
            apply(&mut map, &draft, false).unwrap();
            let rules = map[Value::from("rules")].as_sequence().unwrap();
            assert_eq!(rules.len(), 4);
            assert_eq!(rules[0].as_str(), Some("GEOSITE,CN,DIRECT"));
            assert_eq!(rules[1].as_str(), Some("GEOIP,CN,DIRECT,no-resolve"));
        }
    }
    #[test]
    fn disabled_custom_rules_do_not_reach_runtime() {
        let mut map = parse_profile("proxies: []\nrules: [\"MATCH,DIRECT\"]").unwrap();
        let draft = ProfileRules {
            custom: vec![custom("DOMAIN,example.com,REJECT", false)],
            ..Default::default()
        };
        apply(&mut map, &draft, false).unwrap();
        assert_eq!(map[Value::from("rules")].as_sequence().unwrap().len(), 1);
    }
    #[test]
    fn updates_rebase_and_new_rules_stay_before_fallback() {
        let doc = document(&[
            "DOMAIN,a.test,DIRECT",
            "DOMAIN,b.test,REJECT",
            "MATCH,DIRECT",
        ]);
        let draft = ProfileRules {
            order: [1, 0, 2].map(|i| doc.original[i].id.clone()).to_vec(),
            ..Default::default()
        };
        let updated = document(&[
            "DOMAIN,a.test,DIRECT",
            "DOMAIN,new.test,DIRECT",
            "MATCH,DIRECT",
        ]);
        let (rows, warnings) = updated.rows(&draft);
        assert_eq!(&*rows[1].raw, "DOMAIN,new.test,DIRECT");
        assert_eq!(&*rows[2].raw, "MATCH,DIRECT");
        assert_eq!(warnings.len(), 1);
    }
    #[test]
    fn duplicate_subscription_rules_have_distinct_stable_ids() {
        let a = document(&[
            "DOMAIN,a.test,DIRECT",
            "DOMAIN,a.test,DIRECT",
            "MATCH,DIRECT",
        ]);
        let b = document(&[
            "DOMAIN,new.test,DIRECT",
            "DOMAIN,a.test,DIRECT",
            "DOMAIN,a.test,DIRECT",
            "MATCH,DIRECT",
        ]);
        assert_ne!(a.original[0].id, a.original[1].id);
        assert_eq!(a.original[0].id, b.original[1].id);
        assert_eq!(a.original[1].id, b.original[2].id);
    }
    #[test]
    fn parser_preserves_logical_rules_and_rejects_multiline() {
        let p = parts("AND,((DOMAIN,a.test),(NETWORK,TCP)),DIRECT").unwrap();
        assert_eq!(p.policy, "DIRECT");
        assert_eq!(
            parts(r"DOMAIN-REGEX,[(]example[)],DIRECT").unwrap().payload,
            "[(]example[)]"
        );
        assert_eq!(p.payload, "((DOMAIN,a.test),(NETWORK,TCP))");
        assert!(parts("DOMAIN,a.test,DIRECT\nMATCH,REJECT").is_err());
        assert!(parts("MATCH,").is_err());
        assert!(parts("DOMAIN,a.test,DIRECT,wrong").is_err());
    }
    #[test]
    fn profile_preferences_are_isolated_and_upgrade_keeps_old_switches() {
        let mut settings = Settings::default();
        settings.rule_overrides.enabled[0] = true;
        assert!(ProfileRules::for_profile(&settings, "old", false).enabled[0]);
        settings
            .rule_profiles
            .insert("edited".into(), Arc::new(ProfileRules::default()));
        assert!(!ProfileRules::for_profile(&settings, "edited", false).enabled[0]);
        assert!(ProfileRules::for_profile(&settings, "other", false).enabled[0]);
        assert_eq!(
            ProfileRules::for_profile(&settings, "default", true).enabled,
            [false; 5]
        );
    }
    #[test]
    fn upstream_duplicates_are_not_reinserted_and_shortcuts_keep_case_compatibility() {
        let doc = document(&[
            "GEOSITE, CN ,DIRECT",
            "DOMAIN,a.test,DIRECT",
            "MATCH,DIRECT",
        ]);
        let draft = ProfileRules {
            enabled: [false, false, false, true, false],
            custom: vec![
                custom("GEOSITE,CN,DIRECT", true),
                custom("DOMAIN,a.test,DIRECT", true),
            ],
            ..Default::default()
        };
        let (rows, warnings) = doc.rows(&draft);
        assert_eq!(rows.iter().filter(|r| r.enabled).count(), 3);
        assert!(rows[..2].iter().all(|r| r.duplicate));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn enabled_rule_validation_matches_existing_and_shortcut_rules() {
        let doc = document(&["GEOSITE,CN,DIRECT", "DOMAIN,a.test,DIRECT"]);
        let (rows, _) = doc.rows(&ProfileRules::default());
        assert!(ensure_unique_enabled(&rows, "GEOSITE, cn ,DIRECT", None).is_err());
        assert!(ensure_unique_enabled(&rows, " DOMAIN,a.test,DIRECT ", None).is_err());
        assert!(ensure_unique_enabled(&rows, "DOMAIN,b.test,DIRECT", None).is_ok());
        assert!(ensure_unique_enabled(&rows, "DOMAIN,a.test,DIRECT", Some(&rows[1].id)).is_ok());
    }
}
