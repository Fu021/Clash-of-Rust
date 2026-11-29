use super::{
    input::{Decoder, Key},
    render::{Line, Tone, fit},
    terminal::Terminal,
};
use crate::{args::Args, backend};
use anyhow::Result;
use clash_client_core::config::{
    Language,
    overrides::{Change, Document, EDIT_LIMIT, revision},
};
use clash_client_runtime::control::{Command, Meta};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

const UNDO_LIMIT: usize = 128;

struct Edit {
    start: usize,
    inserted: usize,
    removed: Option<char>,
    cursor: usize,
}

struct Draft {
    original: Document,
    cursor: usize,
    enabled: bool,
    discarding: bool,
    status: Option<(String, Tone)>,
    undo: VecDeque<Edit>,
}

impl Draft {
    fn new(original: Document) -> Self {
        Self {
            enabled: original.enabled,
            original,
            cursor: 0,
            discarding: false,
            status: None,
            undo: VecDeque::new(),
        }
    }

    fn change(&self) -> Change {
        Change {
            text: self.original.text.clone(),
            enabled: self.enabled,
            revision: self.original.revision.clone(),
            expected_enabled: self.original.enabled,
        }
    }

    fn dirty(&self) -> bool {
        self.enabled != self.original.enabled
            || revision(&self.original.text) != self.original.revision
    }

    fn line_bounds(&self) -> (usize, usize) {
        let text = &self.original.text;
        let start = text[..self.cursor].rfind('\n').map_or(0, |index| index + 1);
        let end = text[self.cursor..]
            .find('\n')
            .map_or(text.len(), |index| self.cursor + index);
        (start, end)
    }

    fn insert(&mut self, text: &str) -> bool {
        if self.original.text.len() + text.len() > EDIT_LIMIT {
            return false;
        }
        if !text.is_empty() {
            self.remember(Edit {
                start: self.cursor,
                inserted: text.len(),
                removed: None,
                cursor: self.cursor,
            });
            self.original.text.insert_str(self.cursor, text);
            self.cursor += text.len();
        }
        true
    }

    fn delete(&mut self, start: usize) {
        if let Some(character) = self.original.text[start..].chars().next() {
            self.remember(Edit {
                start,
                inserted: 0,
                removed: Some(character),
                cursor: self.cursor,
            });
            self.original
                .text
                .drain(start..start + character.len_utf8());
            self.cursor = start;
        }
    }

    fn remember(&mut self, edit: Edit) {
        if self.undo.len() == UNDO_LIMIT {
            self.undo.pop_front();
        }
        self.undo.push_back(edit);
    }

    fn undo(&mut self) {
        if let Some(edit) = self.undo.pop_back() {
            if let Some(character) = edit.removed {
                self.original.text.insert(edit.start, character);
            } else {
                self.original
                    .text
                    .drain(edit.start..edit.start + edit.inserted);
            }
            self.cursor = edit.cursor;
        }
    }

    fn previous(&self) -> usize {
        self.original.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn vertical(&mut self, down: bool) {
        let (start, end) = self.line_bounds();
        let text = &self.original.text;
        let column = text[start..self.cursor].chars().count();
        let next = if down {
            if end == text.len() {
                return;
            }
            end + 1
        } else {
            if start == 0 {
                return;
            }
            text[..start - 1].rfind('\n').map_or(0, |index| index + 1)
        };
        self.cursor = next
            + text[next..]
                .chars()
                .take_while(|character| *character != '\n')
                .take(column)
                .map(char::len_utf8)
                .sum::<usize>();
    }

    fn input(&mut self, key: Key, language: Language) {
        self.status = None;
        let accepted = match key {
            Key::Char(character) if !character.is_control() => {
                self.insert(character.encode_utf8(&mut [0; 4]))
            }
            Key::Paste(text) => {
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                let text: String = text
                    .chars()
                    .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
                    .collect();
                self.insert(&text)
            }
            Key::PasteTooLarge => false,
            Key::Enter => self.insert("\n"),
            Key::Tab => self.insert("    "),
            Key::Left => {
                self.cursor = self.previous();
                true
            }
            Key::Right => {
                if let Some(character) = self.original.text[self.cursor..].chars().next() {
                    self.cursor += character.len_utf8();
                }
                true
            }
            Key::Up | Key::Down => {
                self.vertical(key == Key::Down);
                true
            }
            Key::Home => {
                self.cursor = self.line_bounds().0;
                true
            }
            Key::End => {
                self.cursor = self.line_bounds().1;
                true
            }
            Key::Delete => {
                self.delete(self.cursor);
                true
            }
            Key::Back => {
                if self.cursor != 0 {
                    self.delete(self.previous());
                }
                true
            }
            Key::Undo => {
                self.undo();
                true
            }
            Key::Toggle => {
                self.enabled = !self.enabled;
                true
            }
            _ => true,
        };
        if !accepted {
            self.status = Some((
                crate::messages::override_size_limit(language).into(),
                Tone::Warning,
            ));
        }
    }

    fn frame(&self, size: (usize, usize), language: Language) -> Vec<Line> {
        let (columns, rows) = size;
        let width = columns.saturating_sub(1).min(160);
        let rows = rows.max(1);
        let line = self.original.text[..self.cursor]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count();
        let column = self.cursor - self.line_bounds().0;
        let content_rows = rows.saturating_sub(4).max(1);
        let first = line.saturating_sub(content_rows / 2);
        let gutter = (first + content_rows).to_string().len() + 3;
        let usable = width.saturating_sub(gutter);
        let content = self
            .original
            .text
            .split('\n')
            .enumerate()
            .skip(first)
            .take(content_rows);
        let title = format!(
            " {}   merge.yaml   {}",
            language.text("全局覆写", "Global override"),
            if self.enabled {
                language.text("已启用", "Enabled")
            } else {
                language.text("已停用", "Disabled")
            }
        );
        let shortcut = language.text(
            " Ctrl+K 校验  Ctrl+S 应用  Ctrl+E 启停  Esc 返回",
            " Ctrl+K Check  Ctrl+S Apply  Ctrl+E Toggle  Esc Back",
        );
        let edit_shortcuts = language.text(
            " Ctrl+Z 撤销  Ctrl+Y 复制草稿",
            " Ctrl+Z Undo  Ctrl+Y Copy draft",
        );
        let (status, tone) = if self.discarding {
            (
                language.text(
                    " 放弃草稿？Enter 确认，Esc 继续编辑",
                    " Discard the draft? Enter confirm, Esc keep editing",
                ),
                Tone::Warning,
            )
        } else {
            self.status
                .as_ref()
                .map_or(("", Tone::Muted), |(text, tone)| (text.as_str(), *tone))
        };
        let render_line = |text: &str, tone| Line {
            text: fit(text, width),
            tone,
        };
        let mut frame = Vec::with_capacity(rows);
        if rows >= 5 {
            frame.extend([
                render_line(&title, Tone::Accent),
                render_line("", Tone::Plain),
            ]);
        }
        for (index, text) in content {
            let visible = if index == line {
                let (before, after) = text.split_at(column);
                let mut start = before.len();
                let mut remaining = usable.saturating_sub(1);
                for (offset, character) in before.char_indices().rev() {
                    let cells = character.width().unwrap_or(1);
                    let Some(left) = remaining.checked_sub(cells) else {
                        break;
                    };
                    remaining = left;
                    start = offset;
                }
                format!(
                    "{}▏{}",
                    &before[start..],
                    after.chars().take(remaining).collect::<String>()
                )
            } else {
                text.chars().take(usable).collect()
            };
            let number = index + 1;
            frame.push(render_line(
                &format!("{number:>indent$} │ {visible}", indent = gutter - 3),
                if index == line {
                    Tone::Accent
                } else {
                    Tone::Plain
                },
            ));
        }
        if rows >= 3 {
            frame.resize_with(rows - 2, || render_line("", Tone::Plain));
            frame.push(if status.is_empty() {
                render_line(edit_shortcuts, Tone::Muted)
            } else {
                render_line(status, tone)
            });
            frame.push(render_line(shortcut, Tone::Muted));
        } else if rows == 2 {
            frame.push(if status.is_empty() {
                render_line(shortcut, Tone::Muted)
            } else {
                render_line(status, tone)
            });
        } else if !status.is_empty() {
            frame[0] = render_line(status, tone);
        }
        frame
    }
}

pub(super) async fn open(args: &Args, terminal: &mut Terminal, demo: bool) -> Result<bool> {
    let language = args.language();
    let (remote, original) = if demo {
        let text = "# Example override\nprepend-rules:\n    - DOMAIN,example.test,DIRECT\n";
        (
            None,
            Document {
                text: text.into(),
                enabled: true,
                revision: revision(text),
            },
        )
    } else {
        let remote = backend::remote(args).await?;
        let meta: Meta = remote.request(Command::Meta).await?;
        meta.settings.require_mutable()?;
        let document = remote.request(Command::GlobalOverrideDocument).await?;
        (Some(remote), document)
    };
    let mut draft = Draft::new(original);
    let mut decoder = Decoder::for_editor(EDIT_LIMIT);
    let mut size = (0, 0);
    let mut redraw = true;
    loop {
        let next_size = terminal.size(language)?;
        if next_size != size || redraw {
            size = next_size;
            terminal.draw(&draft.frame(size, language))?;
            redraw = false;
        }
        for key in decoder.feed(&terminal.read(language)?, Instant::now()) {
            redraw = true;
            if draft.discarding {
                match key {
                    Key::Enter => return Ok(false),
                    Key::Escape => draft.discarding = false,
                    _ => {}
                }
                continue;
            }
            match key {
                Key::Escape | Key::Interrupt => {
                    if !draft.dirty() {
                        return Ok(false);
                    }
                    draft.discarding = true;
                }
                Key::Copy => {
                    let (message, tone) = match terminal.copy(&draft.original.text) {
                        Ok(()) => (
                            language.text("已向终端发送复制请求", "Clipboard copy requested"),
                            Tone::Muted,
                        ),
                        Err(_) => (
                            language.text("无法发送复制请求", "Could not send clipboard copy"),
                            Tone::Warning,
                        ),
                    };
                    draft.status = Some((message.into(), tone));
                }
                Key::Check | Key::Save => {
                    let Some(remote) = &remote else {
                        draft.status = Some((
                            language
                                .text("演示模式 · 未修改配置", "Demo · Settings unchanged")
                                .into(),
                            Tone::Muted,
                        ));
                        continue;
                    };
                    let change = draft.change();
                    let apply = key == Key::Save;
                    let command = if apply {
                        Command::SaveGlobalOverride { change }
                    } else {
                        Command::CheckGlobalOverride { change }
                    };
                    let result: Result<serde_json::Value> = remote.request(command).await;
                    match result {
                        Ok(_) if apply => return Ok(true),
                        Ok(_) => {
                            draft.status = Some((
                                language.text("校验通过", "Validation passed").into(),
                                Tone::Accent,
                            ));
                        }
                        Err(error) => {
                            draft.status = Some((
                                crate::output::localized_error(&error, language),
                                Tone::Warning,
                            ));
                        }
                    }
                }
                key => draft.input(key, language),
            }
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_multiline_unicode_without_replacing_the_original_revision() {
        let text = "prepend-rules:\n";
        let mut draft = Draft::new(Document {
            text: text.into(),
            enabled: false,
            revision: revision(text),
        });
        let language = Language::English;
        for key in [
            Key::Down,
            Key::Tab,
            Key::Paste("- DOMAIN,example.test,DIRECT\r\n# 测试🌏".into()),
            Key::Back,
            Key::Toggle,
        ] {
            draft.input(key, language);
        }
        let change = draft.change();
        assert_eq!(
            change.text,
            "prepend-rules:\n    - DOMAIN,example.test,DIRECT\n# 测试"
        );
        assert_eq!(change.revision, revision(text));
        assert!(change.enabled && !change.expected_enabled && draft.dirty());

        draft.input(Key::Paste("x".repeat(EDIT_LIMIT)), language);
        assert_eq!(draft.change().text, change.text);
        assert!(draft.status.is_some());
    }

    #[test]
    fn oversized_bracketed_paste_does_not_insert_a_truncated_document() {
        let mut decoder = Decoder::for_editor(8);
        let now = Instant::now();
        assert!(decoder.feed(b"\x1b[200~12345", now).is_empty());
        assert_eq!(
            decoder.feed(b"6789\x1b[201~\x13", now),
            [Key::PasteTooLarge, Key::Save]
        );
    }

    #[test]
    fn undo_restores_text_and_cursor_after_paste_and_unicode_deletion() {
        let text = "# 测🌏\n";
        let mut draft = Draft::new(Document {
            text: text.into(),
            enabled: true,
            revision: revision(text),
        });
        let language = Language::English;
        let mut decoder = Decoder::for_editor(EDIT_LIMIT);
        let keys = decoder.feed(
            b"\x1b[F\x1b[200~\r\n# pasted\x1b[201~\x1a\x7f\x1a",
            Instant::now(),
        );
        for key in keys {
            draft.input(key, language);
        }
        assert_eq!(draft.original.text, text);
        assert_eq!(draft.cursor, text.len() - 1);
        assert!(!draft.dirty());

        for _ in 0..UNDO_LIMIT + 1 {
            draft.input(Key::Char('x'), language);
        }
        for _ in 0..UNDO_LIMIT + 1 {
            draft.input(Key::Undo, language);
        }
        assert_eq!(draft.original.text, "# 测🌏x\n");
    }

    #[test]
    fn copy_and_undo_keys_are_only_captured_in_editor_mode() {
        let now = Instant::now();
        assert_eq!(
            Decoder::for_editor(EDIT_LIMIT).feed(b"\x19\x1a", now),
            [Key::Copy, Key::Undo]
        );
        assert!(Decoder::default().feed(b"\x19\x1a", now).is_empty());
    }
}
