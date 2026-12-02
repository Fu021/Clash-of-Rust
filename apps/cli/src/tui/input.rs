use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pointer {
    Click,
    ScrollUp,
    ScrollDown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Key {
    Char(char),
    Pointer(Pointer, usize, usize),
    Paste(String),
    PasteTooLarge,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Delete,
    Enter,
    Escape,
    Back,
    Clear,
    Tab,
    Interrupt,
    Check,
    Save,
    Toggle,
    Copy,
    Undo,
}

fn pointer(button: usize, column: usize, row: usize) -> Option<Key> {
    let kind = match button {
        0 => Pointer::Click,
        64 => Pointer::ScrollUp,
        65 => Pointer::ScrollDown,
        _ => return None,
    };
    Some(Key::Pointer(
        kind,
        column.checked_sub(1)?,
        row.checked_sub(1)?,
    ))
}

fn sgr_pointer(parameters: &[u8]) -> Option<Key> {
    let mut fields = std::str::from_utf8(parameters).ok()?.split(';');
    let mut number = || {
        fields
            .next()
            .filter(|field| field.bytes().all(|byte| byte.is_ascii_digit()))?
            .parse::<usize>()
            .ok()
    };
    let key = pointer(number()?, number()?, number()?);
    key.filter(|_| fields.next().is_none())
}

#[cfg(any(windows, test))]
#[derive(Default)]
pub(super) struct Utf16Decoder {
    high: Option<u16>,
}

#[cfg(any(windows, test))]
impl Utf16Decoder {
    pub fn feed(&mut self, unit: u16) -> Option<char> {
        if (0xd800..=0xdbff).contains(&unit) {
            self.high = Some(unit);
            return None;
        }
        if (0xdc00..=0xdfff).contains(&unit) {
            return self
                .high
                .take()
                .and_then(|high| char::decode_utf16([high, unit]).next())
                .and_then(Result::ok);
        }
        self.high = None;
        char::from_u32(u32::from(unit))
    }
}

#[derive(Default)]
pub(super) struct Decoder {
    bytes: Vec<u8>,
    escape_since: Option<Instant>,
    paste: Option<Vec<u8>>,
    edit_paste_limit: Option<usize>,
}

impl Decoder {
    pub fn for_editor(limit: usize) -> Self {
        Self {
            edit_paste_limit: Some(limit),
            ..Self::default()
        }
    }

    pub fn feed(&mut self, bytes: &[u8], now: Instant) -> Vec<Key> {
        self.bytes.extend(bytes.iter().copied().take(4096));
        let mut keys = Vec::new();
        while !self.bytes.is_empty() {
            if let Some(paste) = &mut self.paste {
                let end = self
                    .bytes
                    .windows(6)
                    .position(|bytes| bytes == b"\x1b[201~");
                let count = end.unwrap_or(self.bytes.len().saturating_sub(5));
                let limit = self.edit_paste_limit.map_or(1024, |limit| limit + 1);
                paste.extend(
                    self.bytes[..count]
                        .iter()
                        .copied()
                        .take(limit - paste.len()),
                );
                self.bytes.drain(..count);
                if end.is_some() {
                    self.bytes.drain(..6);
                    let paste = self.paste.take().unwrap();
                    keys.push(
                        if self
                            .edit_paste_limit
                            .is_some_and(|limit| paste.len() > limit)
                        {
                            Key::PasteTooLarge
                        } else {
                            Key::Paste(String::from_utf8_lossy(&paste).into_owned())
                        },
                    );
                    self.escape_since = None;
                    continue;
                }
                break;
            }
            if self.bytes.starts_with(b"\x1b[200~") {
                self.bytes.drain(..6);
                self.paste = Some(Vec::new());
                continue;
            }
            let first = self.bytes[0];
            let (count, key) = match first {
                3 | 4 => (1, Some(Key::Interrupt)),
                9 => (1, Some(Key::Tab)),
                10 | 13 => (1, Some(Key::Enter)),
                8 | 127 => (1, Some(Key::Back)),
                5 if self.edit_paste_limit.is_some() => (1, Some(Key::Toggle)),
                11 if self.edit_paste_limit.is_some() => (1, Some(Key::Check)),
                19 if self.edit_paste_limit.is_some() => (1, Some(Key::Save)),
                21 => (1, Some(Key::Clear)),
                25 if self.edit_paste_limit.is_some() => (1, Some(Key::Copy)),
                26 if self.edit_paste_limit.is_some() => (1, Some(Key::Undo)),
                27 => {
                    let since = *self.escape_since.get_or_insert(now);
                    if self.bytes.len() == 1 {
                        if now.duration_since(since) < Duration::from_millis(80) {
                            break;
                        }
                        (1, Some(Key::Escape))
                    } else if self.bytes.starts_with(b"\x1b[M") {
                        if self.bytes.len() >= 6 {
                            let button = self.bytes[3].checked_sub(32);
                            let column = self.bytes[4].checked_sub(32);
                            let row = self.bytes[5].checked_sub(32);
                            (
                                6,
                                button
                                    .zip(column.zip(row))
                                    .and_then(|(button, (column, row))| {
                                        pointer(button.into(), column.into(), row.into())
                                    }),
                            )
                        } else if now.duration_since(since) < Duration::from_millis(80) {
                            break;
                        } else {
                            (self.bytes.len(), None)
                        }
                    } else if matches!(self.bytes[1], b'[' | b'O') {
                        let end = self
                            .bytes
                            .iter()
                            .enumerate()
                            .skip(2)
                            .find(|(_, byte)| (0x40..=0x7e).contains(*byte))
                            .map(|(index, _)| index);
                        match end {
                            Some(end) => (
                                end + 1,
                                match self.bytes[end] {
                                    b'M' if self.bytes.starts_with(b"\x1b[<") => {
                                        sgr_pointer(&self.bytes[3..end])
                                    }
                                    _ if self.bytes.starts_with(b"\x1b[<") => None,
                                    b'A' => Some(Key::Up),
                                    b'B' => Some(Key::Down),
                                    b'C' => Some(Key::Right),
                                    b'D' => Some(Key::Left),
                                    b'H' if self.edit_paste_limit.is_some() => Some(Key::Home),
                                    b'F' if self.edit_paste_limit.is_some() => Some(Key::End),
                                    b'~' if self.edit_paste_limit.is_some() => {
                                        match &self.bytes[2..end] {
                                            b"1" | b"7" => Some(Key::Home),
                                            b"4" | b"8" => Some(Key::End),
                                            b"3" => Some(Key::Delete),
                                            _ => None,
                                        }
                                    }
                                    _ => None,
                                },
                            ),
                            None if self.bytes.len() < 64
                                && now.duration_since(since) < Duration::from_millis(80) =>
                            {
                                break;
                            }
                            None => (self.bytes.len(), None),
                        }
                    } else {
                        (1, Some(Key::Escape))
                    }
                }
                _ if first < 32 => (1, None),
                _ => {
                    let size = match first {
                        0..=127 => 1,
                        0xc2..=0xdf => 2,
                        0xe0..=0xef => 3,
                        0xf0..=0xf4 => 4,
                        _ => 1,
                    };
                    if self.bytes.len() < size {
                        break;
                    }
                    let character = std::str::from_utf8(&self.bytes[..size])
                        .ok()
                        .and_then(|text| text.chars().next());
                    (size, character.map(Key::Char))
                }
            };
            self.bytes.drain(..count);
            self.escape_since = None;
            if let Some(key) = key {
                keys.push(key);
            }
        }
        keys
    }
}
