//! Размер окна терминала под экран Winamp: при включении скина Winamp окно само
//! становится по размеру его столбца (главное окно и плейлист), при выключении и
//! на выходе — прежнего размера. Размер меняется командой терминала
//! `ESC [8;строки;столбцы t` — её выполняют консоль Windows (conhost), xterm и
//! похожие; Windows Terminal и многие другие её пропускают, и ничего не меняется.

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

/// Самое большое окно, которое поместится на экране, если это известно (пока
/// не известно нигде: системные функции окна консоли не нравятся защите
/// Windows 11 «Smart App Control», и сборка с ними не запускалась).
pub fn largest() -> Option<(u16, u16)> {
    None
}

fn resize((columns, rows): (u16, u16)) {
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b[8;{rows};{columns}t");
    let _ = out.flush();
}
