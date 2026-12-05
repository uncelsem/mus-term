//! Размер окна терминала под экран Winamp: при включении скина Winamp окно само
//! становится по размеру его столбца (главное окно и плейлист), при выключении и
//! на выходе — прежнего размера. Обычная консоль Windows меняется через WinAPI,
//! остальные терминалы — командой `ESC [8;строки;столбцы t` (xterm и похожие;
//! Windows Terminal и многие другие её не выполняют, и тогда ничего не меняется).

use std::io::Write;

#[derive(Default)]
pub struct WindowFit {
    /// Размер до подгонки — вернётся, когда Winamp выключат.
    original: Option<(u16, u16)>,
    /// Размер, под который окно уже подогнано.
    applied: Option<(u16, u16)>,
}

impl WindowFit {
    /// `want` — нужный размер (столбцы, строки) или `None`, если Winamp выключен;
    /// `current` — размер окна сейчас.
    pub fn update(&mut self, want: Option<(u16, u16)>, current: (u16, u16)) {
        if want == self.applied {
            return;
        }
        match want {
            Some(size) => {
                self.original.get_or_insert(current);
                resize(size);
            }
            None => {
                if let Some(size) = self.original.take() {
                    resize(size);
                }
            }
        }
        self.applied = want;
    }

    /// На выходе окно возвращается к прежнему размеру.
    pub fn restore(&mut self) {
        if let Some(size) = self.original.take() {
            resize(size);
        }
        self.applied = None;
    }
}

/// Самое большое окно, которое поместится на экране, если это известно.
pub fn largest() -> Option<(u16, u16)> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{
            GetLargestConsoleWindowSize, GetStdHandle, STD_OUTPUT_HANDLE,
        };
        // SAFETY: только читает свойства своей консоли.
        let size = unsafe { GetLargestConsoleWindowSize(GetStdHandle(STD_OUTPUT_HANDLE)) };
        if size.X > 0 && size.Y > 0 {
            return Some((size.X as u16, size.Y as u16));
        }
    }
    None
}

fn resize((columns, rows): (u16, u16)) {
    #[cfg(windows)]
    resize_console(columns, rows);
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b[8;{rows};{columns}t");
    let _ = out.flush();
}

/// Консоль Windows: сначала окно не больше буфера, затем буфер, затем окно.
#[cfg(windows)]
fn resize_console(columns: u16, rows: u16) {
    use windows_sys::Win32::System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, COORD, GetConsoleScreenBufferInfo, GetStdHandle, SMALL_RECT,
        STD_OUTPUT_HANDLE, SetConsoleScreenBufferSize, SetConsoleWindowInfo,
    };
    // SAFETY: меняет размер окна и буфера своей консоли; структуры живут всё время вызовов.
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
        if GetConsoleScreenBufferInfo(handle, &mut info) == 0 {
            return;
        }
        let (w, h) = (columns as i16, rows as i16);
        let current_w = info.srWindow.Right - info.srWindow.Left + 1;
        let current_h = info.srWindow.Bottom - info.srWindow.Top + 1;
        let shrink = SMALL_RECT {
            Left: 0,
            Top: 0,
            Right: current_w.min(w) - 1,
            Bottom: current_h.min(h) - 1,
        };
        SetConsoleWindowInfo(handle, 1, &shrink);
        SetConsoleScreenBufferSize(handle, COORD { X: w, Y: h });
        let window = SMALL_RECT {
            Left: 0,
            Top: 0,
            Right: w - 1,
            Bottom: h - 1,
        };
        SetConsoleWindowInfo(handle, 1, &window);
    }
}
