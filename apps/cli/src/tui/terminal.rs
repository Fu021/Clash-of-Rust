use super::render::{Line, Tone};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use clash_client_core::config::Language;
use std::io::Write;

#[cfg(unix)]
#[path = "terminal/unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "terminal/windows.rs"]
mod platform;

pub(super) struct Terminal {
    mode: platform::Mode,
    previous: Vec<Line>,
    color: bool,
    mouse_capture: bool,
}

impl Terminal {
    pub fn enter(color: bool, language: Language, mouse: bool) -> Result<Self> {
        ensure!(
            std::env::var("TERM").as_deref() != Ok("dumb"),
            "{}",
            language.text(
                "当前终端不支持 TUI；请使用 cor status",
                "This terminal does not support the TUI; use cor status",
            )
        );
        let mut terminal = Self {
            mode: platform::Mode::enter(language)?,
            previous: Vec::new(),
            color: color && std::env::var_os("NO_COLOR").is_none(),
            mouse_capture: false,
        };
        let mut output = std::io::stdout().lock();
        output.write_all(b"\x1b[?1049h\x1b[?25l\x1b[?2004h\x1b[2J")?;
        output.flush()?;
        drop(output);
        terminal.set_mouse_capture(mouse)?;
        Ok(terminal)
    }

    pub fn set_mouse_capture(&mut self, enabled: bool) -> Result<()> {
        if self.mouse_capture != enabled {
            self.mode.set_mouse_capture(enabled)?;
            self.mouse_capture = enabled;
            let mut output = std::io::stdout().lock();
            output.write_all(if enabled {
                b"\x1b[?1006h\x1b[?1000h"
            } else {
                b"\x1b[?1000l\x1b[?1006l"
            })?;
            output.flush()?;
        }
        Ok(())
    }

    pub fn size(&self, language: Language) -> Result<(usize, usize)> {
        self.mode.size(language)
    }

    pub fn read(&mut self, language: Language) -> Result<Vec<u8>> {
        self.mode.read(language)
    }

    pub fn copy(&self, text: &str) -> Result<()> {
        let mut output = std::io::stdout().lock();
        write!(output, "\x1b]52;c;{}\x07", STANDARD.encode(text))?;
        output.flush()?;
        Ok(())
    }

    pub fn draw(&mut self, frame: &[Line]) -> Result<()> {
        let mut output = std::io::stdout().lock();
        if self.previous.len() != frame.len()
            || self.previous.first().map(|line| line.text.len())
                != frame.first().map(|line| line.text.len())
        {
            output.write_all(b"\x1b[2J")?;
            self.previous.clear();
        }
        for (index, line) in frame.iter().enumerate() {
            if self.previous.get(index) == Some(line) {
                continue;
            }
            let style = if self.color {
                match line.tone {
                    Tone::Plain => "\x1b[0m",
                    Tone::Muted => "\x1b[0;90m",
                    Tone::Accent => "\x1b[0;38;5;79m",
                    Tone::Selected => "\x1b[0;30;48;5;79m",
                    Tone::Warning => "\x1b[0;38;5;215m",
                }
            } else {
                "\x1b[0m"
            };
            write!(
                output,
                "\x1b[{};1H{style}{}\x1b[0m\x1b[K",
                index + 1,
                line.text
            )?;
        }
        output.flush()?;
        self.previous = frame
            .iter()
            .map(|line| Line {
                text: line.text.clone(),
                tone: line.tone,
            })
            .collect();
        Ok(())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.set_mouse_capture(false);
        let mut output = std::io::stdout().lock();
        let _ = output.write_all(b"\x1b[0m\x1b[?2004l\x1b[?25h\x1b[?1049l");
        let _ = output.flush();
    }
}
