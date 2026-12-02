use crate::tui::input::Utf16Decoder;
use anyhow::{Result, ensure};
use clash_client_core::config::Language;
use std::io::Write;
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, DOUBLE_CLICK, ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS,
        ENABLE_LINE_INPUT, ENABLE_MOUSE_INPUT, ENABLE_PROCESSED_INPUT, ENABLE_QUICK_EDIT_MODE,
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, FROM_LEFT_1ST_BUTTON_PRESSED, GetConsoleMode,
        GetConsoleScreenBufferInfo, GetNumberOfConsoleInputEvents, GetStdHandle, INPUT_RECORD,
        KEY_EVENT, LEFT_ALT_PRESSED, LEFT_CTRL_PRESSED, MOUSE_EVENT, MOUSE_WHEELED,
        RIGHT_ALT_PRESSED, RIGHT_CTRL_PRESSED, ReadConsoleInputW, SHIFT_PRESSED, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE, SetConsoleMode,
    },
};

pub struct Mode {
    input: HANDLE,
    output: HANDLE,
    input_mode: u32,
    output_mode: u32,
    characters: Utf16Decoder,
    mouse: bool,
    left_pressed: bool,
}

impl Mode {
    pub fn enter(language: Language) -> Result<Self> {
        let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        let output = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        let mut input_mode = 0;
        let mut output_mode = 0;
        ensure!(
            unsafe { GetConsoleMode(input, &mut input_mode) } != 0
                && unsafe { GetConsoleMode(output, &mut output_mode) } != 0,
            "{}{}",
            language.text("无法读取控制台模式：", "Could not read console mode: "),
            std::io::Error::last_os_error()
        );
        let mode = Self {
            input,
            output,
            input_mode,
            output_mode,
            characters: Utf16Decoder::default(),
            mouse: false,
            left_pressed: false,
        };
        ensure!(
            unsafe {
                SetConsoleMode(
                    input,
                    (input_mode | ENABLE_EXTENDED_FLAGS)
                        & !(ENABLE_ECHO_INPUT
                            | ENABLE_LINE_INPUT
                            | ENABLE_PROCESSED_INPUT
                            | ENABLE_QUICK_EDIT_MODE
                            | ENABLE_MOUSE_INPUT),
                )
            } != 0,
            "{}{}",
            language.text(
                "无法设置控制台输入：",
                "Could not configure console input: "
            ),
            std::io::Error::last_os_error()
        );
        ensure!(
            unsafe { SetConsoleMode(output, output_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) }
                != 0,
            "{}{}",
            language.text(
                "当前控制台不支持 ANSI 输出：",
                "This console does not support ANSI output: ",
            ),
            std::io::Error::last_os_error()
        );
        Ok(mode)
    }

    fn screen(&self, language: Language) -> Result<CONSOLE_SCREEN_BUFFER_INFO> {
        let mut info = std::mem::MaybeUninit::<CONSOLE_SCREEN_BUFFER_INFO>::uninit();
        ensure!(
            unsafe { GetConsoleScreenBufferInfo(self.output, info.as_mut_ptr()) } != 0,
            "{}{}",
            language.text("无法读取控制台尺寸：", "Could not read the console size: "),
            std::io::Error::last_os_error()
        );
        Ok(unsafe { info.assume_init() })
    }

    pub fn size(&self, language: Language) -> Result<(usize, usize)> {
        let info = self.screen(language)?;
        Ok((
            (info.srWindow.Right - info.srWindow.Left + 1) as usize,
            (info.srWindow.Bottom - info.srWindow.Top + 1) as usize,
        ))
    }

    pub fn set_mouse_capture(&mut self, enabled: bool) -> Result<()> {
        let mut mode = (self.input_mode | ENABLE_EXTENDED_FLAGS)
            & !(ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT);
        if enabled {
            mode = (mode | ENABLE_MOUSE_INPUT) & !ENABLE_QUICK_EDIT_MODE;
        } else {
            mode &= !ENABLE_MOUSE_INPUT;
        }
        ensure!(
            unsafe { SetConsoleMode(self.input, mode) } != 0,
            "{}",
            std::io::Error::last_os_error()
        );
        self.mouse = enabled;
        self.left_pressed = false;
        Ok(())
    }

    pub fn read(&mut self, language: Language) -> Result<Vec<u8>> {
        let mut available = 0;
        ensure!(
            unsafe { GetNumberOfConsoleInputEvents(self.input, &mut available) } != 0,
            "{}{}",
            language.text("控制台输入已断开：", "Console input disconnected: "),
            std::io::Error::last_os_error()
        );
        let mut bytes = Vec::new();
        for _ in 0..available.min(64) {
            let mut record = std::mem::MaybeUninit::<INPUT_RECORD>::uninit();
            let mut read = 0;
            ensure!(
                unsafe { ReadConsoleInputW(self.input, record.as_mut_ptr(), 1, &mut read) } != 0,
                "{}{}",
                language.text("读取控制台输入失败：", "Could not read console input: "),
                std::io::Error::last_os_error()
            );
            if read == 0 {
                break;
            }
            let record = unsafe { record.assume_init() };
            if self.mouse && u32::from(record.EventType) == MOUSE_EVENT {
                let event = unsafe { record.Event.MouseEvent };
                let pressed = event.dwButtonState & FROM_LEFT_1ST_BUTTON_PRESSED != 0;
                let was_pressed = std::mem::replace(&mut self.left_pressed, pressed);
                if event.dwControlKeyState
                    & (SHIFT_PRESSED
                        | LEFT_ALT_PRESSED
                        | RIGHT_ALT_PRESSED
                        | LEFT_CTRL_PRESSED
                        | RIGHT_CTRL_PRESSED)
                    != 0
                {
                    continue;
                }
                let button = match event.dwEventFlags {
                    0 | DOUBLE_CLICK if pressed && !was_pressed => 0,
                    MOUSE_WHEELED => {
                        if (event.dwButtonState >> 16) as i16 > 0 {
                            64
                        } else {
                            65
                        }
                    }
                    _ => continue,
                };
                let window = self.screen(language)?.srWindow;
                let pos = event.dwMousePosition;
                if (window.Left..=window.Right).contains(&pos.X)
                    && (window.Top..=window.Bottom).contains(&pos.Y)
                {
                    let column = i32::from(pos.X) - i32::from(window.Left) + 1;
                    let row = i32::from(pos.Y) - i32::from(window.Top) + 1;
                    write!(&mut bytes, "\x1b[<{button};{column};{row}M")?;
                }
                continue;
            }
            if u32::from(record.EventType) != KEY_EVENT {
                continue;
            }
            let key = unsafe { record.Event.KeyEvent };
            if key.bKeyDown == 0 {
                continue;
            }
            match key.wVirtualKeyCode {
                0x26 => bytes.extend_from_slice(b"\x1b[A"),
                0x28 => bytes.extend_from_slice(b"\x1b[B"),
                0x25 => bytes.extend_from_slice(b"\x1b[D"),
                0x27 => bytes.extend_from_slice(b"\x1b[C"),
                0x24 => bytes.extend_from_slice(b"\x1b[H"),
                0x23 => bytes.extend_from_slice(b"\x1b[F"),
                0x2e => bytes.extend_from_slice(b"\x1b[3~"),
                _ => {
                    if let Some(character) = self.characters.feed(unsafe { key.uChar.UnicodeChar })
                        && character != '\0'
                    {
                        bytes.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                    }
                }
            }
        }
        Ok(bytes)
    }
}

impl Drop for Mode {
    fn drop(&mut self) {
        unsafe {
            SetConsoleMode(self.input, self.input_mode);
            SetConsoleMode(self.output, self.output_mode);
        }
    }
}
