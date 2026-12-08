use super::{
    super::{
        model::{Page, State},
        pointer::Hits,
    },
    Line, Tone, fit, wrap,
};
use crate::messages;
use unicode_width::UnicodeWidthStr;

pub(super) fn has_notice(state: &State) -> bool {
    state.execution.is_some()
        || state.confirmation.is_some()
        || state.error.is_some()
        || state.message.is_some()
        || state
            .fake_ip
            .as_ref()
            .is_some_and(|editor| editor.has_review_error())
        || state.saving
        || state.updates.pending.is_some()
        || state
            .rules
            .as_ref()
            .is_some_and(|rules| rules.pending.is_some())
}

pub(super) fn compact_help(state: &State) -> &'static str {
    let language = state.language;
    if state.waiting_confirmation() {
        language.text("Enter 确认 · Esc 取消", "Enter confirm · Esc cancel")
    } else if state.entering_text() {
        language.text("Ctrl+C 退出 · Esc 返回", "Ctrl+C quit · Esc back")
    } else if state.page == Page::Home && state.form.is_none() && state.updates.pending.is_none() {
        language.text("Enter 操作 · q 退出", "Enter action · q quit")
    } else {
        language.text("q 退出 · Esc 返回", "q quit · Esc back")
    }
}

fn help(state: &State) -> &'static str {
    let language = state.language;
    if state.execution.is_some() || state.confirmation.is_some() || state.updates.pending.is_some()
    {
        language.text(
            "Enter 确认 · Esc 取消 · q 退出",
            "Enter confirm · Esc cancel · q quit",
        )
    } else if state.form.as_ref().is_some_and(|form| form.editing) {
        language.text(
            "输入中 · Enter 保留草稿 · Ctrl+U 清空 · Esc 撤销本项 · Ctrl+C 退出",
            "Enter keep draft · Ctrl+U clear · Esc undo field · Ctrl+C quit",
        )
    } else if state.searching {
        language.text(
            "Enter 完成输入 · Ctrl+U 清空 · Esc 取消 · Ctrl+C 退出",
            "Enter finish · Ctrl+U clear · Esc cancel · Ctrl+C quit",
        )
    } else if state.page == Page::Rules
        && !state.shortcuts_open
        && let Some(rules) = &state.rules
    {
        if rules.pending.is_some() {
            language.text(
                "Enter 确认保存 · Esc 取消 · q 退出",
                "Enter confirm save · Esc cancel · q quit",
            )
        } else if rules.input.as_ref().is_some_and(|input| input.editing) {
            language.text(
                "输入中 · Enter 检查并保存 · Ctrl+U 清空 · Esc 保留输入 · Ctrl+C 退出",
                "Enter review and save · Ctrl+U clear · Esc keep input · Ctrl+C quit",
            )
        } else if rules.input.is_some() {
            language.text(
                "Enter 编辑 · Esc 返回 · q 退出",
                "Enter edit · Esc back · q quit",
            )
        } else if rules.menu.is_some() {
            language.text(
                "↑↓ 选择操作 · Enter 打开/确认 · Esc 返回 · q 退出",
                "↑↓ select action · Enter open or confirm · Esc back · q quit",
            )
        } else {
            messages::tui_rules_override_help(language)
        }
    } else if let Some(editor) = &state.fake_ip {
        if editor.pending.is_some() {
            language.text(
                "Enter 确认保存 · Esc 取消 · q 退出",
                "Enter confirm save · Esc cancel · q quit",
            )
        } else if editor.editing {
            language.text(
                "输入中 · Enter 保存新增项 · Ctrl+U 清空 · Esc 保留输入 · Ctrl+C 退出",
                "Enter save addition · Ctrl+U clear · Esc keep input · Ctrl+C quit",
            )
        } else {
            language.text(
                "↑↓ 选择 · Enter 新增/停用/恢复 · Esc 返回 · q 退出",
                "↑↓ select · Enter add, disable or restore · Esc back · q quit",
            )
        }
    } else if let Some(form) = &state.form {
        if form
            .fields
            .get(form.selected)
            .is_some_and(|field| !field.choices.is_empty())
        {
            if form.setting.is_some() {
                language.text(
                    "↑↓ 选择 · ←→ 调整 · Enter 确认当前值 · Esc 返回 · q 退出",
                    "↑↓ select · ←→ change · Enter review · Esc back · q quit",
                )
            } else {
                language.text(
                    "↑↓ 选择 · ←→ 调整 · Enter 下一项 · Esc 返回 · q 退出",
                    "↑↓ select · ←→ change · Enter next · Esc back · q quit",
                )
            }
        } else {
            language.text(
                "↑↓ 选择 · Enter 编辑/确认 · Esc 返回 · q 退出",
                "↑↓ select · Enter edit or review · Esc back · q quit",
            )
        }
    } else if state.connection.is_some() {
        language.text(
            "↑↓ 详情 · d 解析 · x 关闭 · Esc 返回 · q 退出",
            "↑↓ details · d resolve · x close · Esc back · q quit",
        )
    } else if state.page == Page::Network {
        language.text(
            "←→ 切换工具 · o 参数 · e 导出 · / 输入 · Enter 检查 · ↑↓ 结果 · Esc 取消 · q 退出",
            "←→ tools · o options · e export · / input · Enter check · ↑↓ results · Esc cancel · q quit",
        )
    } else if state.page == Page::Nodes {
        language.text(
            "↑↓ 选择 · Enter 打开 · s 排序 · / 搜索 · Esc 返回 · q 退出",
            "↑↓ select · Enter open · s sort · / search · Esc back · q quit",
        )
    } else if state.page == Page::Home {
        language.text(
            "↑↓ 选择 · Enter 操作 · r 刷新 · q 退出",
            "↑↓ select · Enter action · r refresh · q quit",
        )
    } else if state.page == Page::Profiles {
        language.text(
            "↑↓ 选择 · Enter 切换 · / 搜索 · q 退出",
            "↑↓ select · Enter activate · / search · q quit",
        )
    } else if state.page == Page::Settings {
        messages::tui_settings_guide_help(language)
    } else if state.page == Page::Rules {
        messages::tui_rules_override_help(language)
    } else {
        language.text(
            "↑↓ 选择 · Enter 打开 · / 搜索 · Esc 返回 · q 退出",
            "↑↓ select · Enter open · / search · Esc back · q quit",
        )
    }
}

pub(super) fn wrap_help(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for action in text.split(" · ").filter(|action| !action.is_empty()) {
        if !current.is_empty() && current.width() + 3 + action.width() > width {
            lines.push(std::mem::take(&mut current));
        }
        if action.width() > width {
            lines.extend(wrap(action, width));
        } else {
            if !current.is_empty() {
                current.push_str(" · ");
            }
            current.push_str(action);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

pub(super) fn lines(
    state: &State,
    width: usize,
    height: usize,
    header_height: usize,
    spacious: bool,
    hits: &mut Hits,
) -> Vec<Line> {
    let line = |text: &str, tone| Line {
        text: fit(text, width),
        tone,
    };
    let (mut notice, tone) = super::notice(state);
    let confirm = compact_help(state);
    let show_confirmation = state.waiting_confirmation() && confirm.width() <= width && height >= 5;
    if show_confirmation && let Some(index) = notice.rfind(confirm) {
        let before = notice[..index].trim_end();
        let after = notice[index + confirm.len()..].trim_start_matches([' ', '；']);
        notice = if after.is_empty() {
            before.into()
        } else {
            format!("{before} {after}")
        };
    }
    if height < 10 {
        if show_confirmation {
            hits.help(height - 1, confirm);
            return vec![line(&notice, tone), line(confirm, Tone::Muted)];
        }
        if has_notice(state) {
            return vec![line(&notice, tone)];
        }
        let help = compact_help(state);
        if help.width() <= width {
            hits.help(height - 1, help);
        }
        return vec![line(help, Tone::Muted)];
    }
    let budget = height.saturating_sub(header_height + 3 + if spacious { 2 } else { 0 });
    let mut help = wrap_help(help(state), width);
    help.truncate(budget.saturating_sub(1));
    let mut notice = wrap(
        if has_notice(state) {
            &notice
        } else {
            state.language.text(
                "退出界面保留后台和代理",
                "Quitting keeps the background and proxy running",
            )
        },
        width,
    );
    let available = budget.saturating_sub(help.len());
    if notice.len() > available {
        notice.truncate(available);
        if let Some(last) = notice.last_mut() {
            last.push('…');
        }
    }
    let mut lines = Vec::new();
    if spacious {
        lines.push(line(&"─".repeat(width), Tone::Muted));
    }
    lines.extend(notice.iter().map(|text| line(text, tone)));
    let help_start = height - help.len() - usize::from(spacious);
    for (index, text) in help.iter().enumerate() {
        hits.help(help_start + index, text);
        lines.push(line(text, Tone::Muted));
    }
    if spacious {
        lines.push(line(
            &if state.error.is_some() {
                state
                    .language
                    .text(
                        "诊断：cor diagnose --output cor-diagnose.json",
                        "Diagnostics: cor diagnose --output cor-diagnose.json",
                    )
                    .into()
            } else {
                format!(
                    "v{} · {}",
                    clash_client_core::VERSION,
                    state.language.text(
                        "本机后台 · 每秒采样，变化时绘制",
                        "Local backend · samples every second; redraws on change",
                    )
                )
            },
            Tone::Muted,
        ));
    }
    lines
}
