use super::{
    input::{Key, Pointer},
    model::{Action, State},
};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

#[derive(Clone)]
pub(super) enum Click {
    Item(usize),
    Key(Key),
}

#[derive(Default)]
pub(super) struct Hits {
    cells: Vec<(usize, Range<usize>, Click)>,
    body: Range<usize>,
    width: usize,
}

impl Hits {
    pub fn new(width: usize) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }

    pub fn body(&mut self, rows: Range<usize>) {
        self.body = rows;
    }

    pub fn add(&mut self, row: usize, column: usize, width: usize, click: Click) {
        let end = (column + width).min(self.width);
        if column < end {
            self.cells.push((row, column..end, click));
        }
    }

    pub fn help(&mut self, row: usize, text: &str) {
        self.help_at(row, 0, text);
    }

    pub fn help_at(&mut self, row: usize, mut column: usize, text: &str) {
        for label in text.split(" · ") {
            let key = match label.split_once(' ').map(|(shortcut, _)| shortcut) {
                Some("Enter") => Some(Key::Enter),
                Some("Esc") => Some(Key::Escape),
                Some("←→") => {
                    self.add(row, column, "←".width(), Click::Key(Key::Left));
                    let offset = "←".width();
                    self.add(
                        row,
                        column + offset,
                        label.width() - offset,
                        Click::Key(Key::Right),
                    );
                    None
                }
                Some("↑↓") => {
                    self.add(row, column, "↑".width(), Click::Key(Key::Up));
                    let offset = "↑".width();
                    self.add(
                        row,
                        column + offset,
                        label.width() - offset,
                        Click::Key(Key::Down),
                    );
                    None
                }
                Some(shortcut)
                    if matches!(shortcut.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z' | b'/']) =>
                {
                    shortcut.chars().next().map(Key::Char)
                }
                _ => None,
            };
            if let Some(key) = key {
                self.add(row, column, label.width(), Click::Key(key));
            }
            column += label.width() + 3;
        }
    }

    pub fn target(&self, kind: Pointer, column: usize, row: usize) -> Option<Click> {
        match kind {
            Pointer::Click => self
                .cells
                .iter()
                .find(|(hit_row, columns, _)| *hit_row == row && columns.contains(&column))
                .map(|(_, _, click)| click.clone()),
            Pointer::ScrollUp | Pointer::ScrollDown
                if self.body.contains(&row) && column < self.width =>
            {
                Some(Click::Key(if kind == Pointer::ScrollUp {
                    Key::Up
                } else {
                    Key::Down
                }))
            }
            _ => None,
        }
    }
}

pub(super) fn select(state: &mut State, index: usize) -> Action {
    if state.waiting_confirmation() || (state.entering_text() && !state.searching) {
        return Action::None;
    }
    state.searching = false;
    if let Some(form) = &mut state.form {
        form.selected = index;
        if form
            .fields
            .get(index)
            .is_some_and(|field| !field.choices.is_empty())
        {
            form.cycle(false);
            return Action::None;
        }
    } else if let Some(editor) = &mut state.fake_ip {
        editor.selected = index;
    } else if let Some((_, selected)) = state.rules.as_mut().and_then(|rules| rules.menu.as_mut())
        && !state.shortcuts_open
    {
        *selected = index;
    } else {
        state.selected = index;
    }
    state.key(Key::Enter)
}
