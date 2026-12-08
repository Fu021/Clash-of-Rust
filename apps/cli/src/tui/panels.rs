use super::{
    form,
    input::Key,
    model::State,
    pointer::Click,
    render::{BodyLine, Tone},
};

pub(super) fn settings(state: &State, width: usize, height: usize) -> Vec<BodyLine> {
    let language = state.language;
    let mut lines = super::page_actions::toolbar(state, width);
    lines.extend([
        BodyLine::from((
            language
                .text(
                    "设置 · Enter 打开；直接选择开关、模式或编辑数值",
                    "Press Enter to edit a setting",
                )
                .into(),
            Tone::Accent,
        )),
        BodyLine::from((
            format!("{}{}", language.text("搜索：", "Search: "), state.query),
            Tone::Muted,
        ))
        .clickable(Click::Key(Key::Char('/'))),
    ]);
    let items = state.items();
    lines = lines
        .into_iter()
        .flat_map(|line| line.wrap(width))
        .take(height.saturating_sub(1))
        .collect();
    let available = height.saturating_sub(lines.len()).max(1);
    let mut rows = Vec::new();
    let mut selected_range = (0, 0);
    let mut category = "";
    for (index, key) in items.iter().enumerate() {
        let next_category = super::settings::category(key, language);
        if next_category != category && available >= 3 {
            rows.push((format!("── {next_category} ──"), Tone::Accent).into());
            category = next_category;
        }
        let selected = index == state.selected;
        let start = rows.len();
        let value = state.poll.as_ref().map_or_else(
            || language.text("后台未连接", "Backend disconnected").into(),
            |poll| super::settings::display(poll, key, language),
        );
        let text = format!(
            "{} {} {value}",
            if selected { "›" } else { " " },
            super::settings::title(key, language)
        );
        let tone = if selected {
            Tone::Selected
        } else {
            Tone::Plain
        };
        rows.extend(
            BodyLine::from((text, tone))
                .clickable(Click::Item(index))
                .wrap(width),
        );
        if selected {
            selected_range = (start, rows.len());
        }
    }
    let offset = if selected_range.1 - selected_range.0 >= available {
        selected_range.0
    } else {
        selected_range.1.saturating_sub(available)
    };
    lines.extend(rows.into_iter().skip(offset).take(available));
    lines
}

pub(super) fn tools(state: &State, width: usize, height: usize) -> Vec<BodyLine> {
    let header = vec![
        (
            state
                .language
                .text(
                    "管理操作 · 与 CLI 共用命令、授权和保护校验",
                    "Commands · Same permissions and protection as the CLI",
                )
                .into(),
            Tone::Accent,
        )
            .into(),
        BodyLine::from((
            format!(
                "{}{}",
                state.language.text("搜索命令或说明：", "Search commands: "),
                state.query
            ),
            Tone::Muted,
        ))
        .clickable(Click::Key(Key::Char('/'))),
    ];
    let items = state.items();
    let rows = items.iter().enumerate().map(|(index, path)| {
        let spec = form::commands().find(|spec| spec.path == *path).unwrap();
        BodyLine::from((
            format!(
                "{} {}  · {}",
                if index == state.selected { "›" } else { " " },
                spec.path,
                spec.localized_description(state.language)
            ),
            if index == state.selected {
                Tone::Selected
            } else {
                Tone::Plain
            },
        ))
        .clickable(Click::Item(index))
    });
    super::render::list(header, rows, state.selected, width, height)
}

pub(super) fn editor(state: &State, width: usize, height: usize) -> Vec<BodyLine> {
    let form = state.form.as_ref().unwrap();
    let language = state.language;
    let lines = if form.network == Some(super::network::Editor::Export) {
        vec![
            (
                language
                    .text("工具 · 导出本次结果", "Tools · Export result")
                    .into(),
                Tone::Accent,
            ),
            (
                language
                    .text(
                        "保存现有证据，不重新运行检查；Esc 返回。",
                        "Save the current result; Esc returns.",
                    )
                    .into(),
                Tone::Muted,
            ),
        ]
    } else if let Some(super::network::Editor::Parameters(tool)) = form.network {
        vec![
            (
                format!(
                    "{} · {}",
                    super::network::title(tool, language),
                    language.text("参数", "Parameters")
                ),
                Tone::Accent,
            ),
            (
                language
                    .text(
                        "本页生效；切换工具恢复默认；Esc 丢弃草稿。",
                        "Applies here; switching tools resets defaults; Esc discards.",
                    )
                    .into(),
                Tone::Muted,
            ),
        ]
    } else if let Some((action, target, group)) = &form.page_action {
        let title = action.title(language, *group);
        let heading = match target {
            Some(target) => format!("{title} · {target}"),
            None => title.into(),
        };
        if form.fields.iter().all(|field| field.locked) {
            Vec::new()
        } else {
            vec![(heading, Tone::Accent)]
        }
    } else if let Some(key) = &form.setting {
        vec![
            (
                format!(
                    "{} · {}",
                    language.text("设置", "Settings"),
                    super::settings::title(key, language),
                ),
                Tone::Accent,
            ),
            (super::settings::hint(key, language).into(), Tone::Muted),
            (
                language
                    .text(
                        "草稿不会自动保存；选择保存后确认。",
                        "Select Save and confirm to apply.",
                    )
                    .into(),
                Tone::Muted,
            ),
        ]
        .into_iter()
        .filter(|(text, _)| !text.is_empty())
        .collect()
    } else {
        vec![
            (
                format!(
                    "cor {} · {}",
                    form.spec.path,
                    form.spec.localized_description(state.language)
                ),
                Tone::Accent,
            ),
            (form.spec.usage.into(), Tone::Muted),
            (
                state
                    .language
                    .text(
                        "每项单独填写，无需给空格或 emoji 加引号；数组使用 JSON。",
                        "Enter values as shown. Use JSON for arrays.",
                    )
                    .into(),
                Tone::Muted,
            ),
        ]
    };
    let mut lines: Vec<_> = lines
        .into_iter()
        .flat_map(|line| BodyLine::from(line).wrap(width))
        .collect();
    lines.truncate(height / 3);
    let available = height.saturating_sub(lines.len()).max(1);
    let indices = form
        .fields
        .iter()
        .enumerate()
        .filter(|(_, field)| !field.locked)
        .map(|(index, _)| index)
        .chain(std::iter::once(form.fields.len()))
        .collect::<Vec<_>>();
    let mut fields = Vec::new();
    let mut selected_end = 0;
    for index in indices {
        let selected = index == form.selected;
        let text = if index == form.fields.len() {
            if form.network == Some(super::network::Editor::Export) {
                language.text("导出 JSON →", "Export JSON →").into()
            } else if form.network.is_some() {
                language.text("应用参数 →", "Apply parameters →").into()
            } else if form.setting.is_some() {
                language.text("保存设置 →", "Save setting →").into()
            } else if let Some((action, target, group)) = &form.page_action {
                let title = action.title(language, *group);
                match target {
                    Some(target) => format!("{title} · {target} →"),
                    None => format!("{title} →"),
                }
            } else {
                language.text("检查并执行 →", "Review and run →").into()
            }
        } else {
            let mut value = form.visible_value(index);
            if selected && form.editing && value.chars().count() > 1024 {
                value = format!(
                    "…{}",
                    value
                        .chars()
                        .skip(value.chars().count() - 1024)
                        .collect::<String>()
                );
            }
            format!(
                "{}{}{}{}",
                form.fields[index].label,
                language.text("：", ": "),
                value,
                if form.editing && selected {
                    " ▏"
                } else if !form.fields[index].choices.is_empty() {
                    "  [← / →]"
                } else {
                    ""
                }
            )
        };
        fields.extend(
            BodyLine::from((
                format!("{} {text}", if selected { "›" } else { " " }),
                if selected {
                    Tone::Selected
                } else {
                    Tone::Plain
                },
            ))
            .clickable(Click::Item(index))
            .wrap(width),
        );
        if selected {
            selected_end = fields.len();
        }
    }
    lines.extend(
        fields
            .into_iter()
            .skip(selected_end.saturating_sub(available))
            .take(available),
    );
    lines
}

pub(super) fn connection_rows(state: &State, width: usize) -> Vec<(String, Tone)> {
    let id = state.connection.as_deref().unwrap();
    let language = state.language;
    let Some(connection) = state.poll.as_ref().and_then(|poll| {
        poll.snapshot
            .connections
            .connections
            .iter()
            .find(|connection| connection.id.as_ref() == id)
    }) else {
        let message = match language {
            clash_client_core::config::Language::SimplifiedChinese => {
                format!("连接 {id} 已关闭或当前快照中不存在；Esc 返回列表")
            }
            _ => {
                format!(
                    "Connection {id} has closed or is absent from the current snapshot; Esc returns to the list"
                )
            }
        };
        return super::render::wrap(&message, width)
            .into_iter()
            .map(|line| (line, Tone::Warning))
            .collect();
    };
    clash_client_core::connection::detail_values_in(connection, "", language)
        .into_iter()
        .filter(|(_, value)| !value.trim().is_empty() && value != "—")
        .flat_map(|(label, value)| {
            super::render::wrap(
                &format!("{label}{}{value}", language.text("：", ": ")),
                width,
            )
            .into_iter()
            .map(move |line| {
                (
                    line,
                    if label == language.text("代理链", "Proxy chain") {
                        Tone::Accent
                    } else {
                        Tone::Plain
                    },
                )
            })
        })
        .collect()
}

pub(super) fn connection(state: &State, width: usize, height: usize) -> Vec<(String, Tone)> {
    let content = connection_rows(state, width);
    let offset = state.detail_offset.min(content.len().saturating_sub(1));
    let mut lines = Vec::new();
    if height >= 3 {
        lines.push((
            state
                .language
                .text(
                    "连接详情 · 空字段已隐藏 · ↑↓ 滚动 · Esc 返回 · d 解析 · x 关闭",
                    "Connection details · ↑↓ scroll · Esc back · d resolve · x close",
                )
                .into(),
            Tone::Accent,
        ));
    }
    lines.extend(content.into_iter().skip(offset));
    lines
}
