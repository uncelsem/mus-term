//! Чтение буфера обмена для `Ctrl+V` и `Shift+Insert`: старая консоль Windows и часть
//! терминалов не присылают вставку как bracketed paste, а передают само сочетание клавиш.

/// Текст из буфера обмена; `None`, если он пуст или недоступен.
pub fn read_text() -> Option<String> {
    let text = platform()?;
    let text = text.replace("\r\n", "\n");
    (!text.is_empty()).then_some(text)
}

#[cfg(windows)]
fn platform() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: буфер открывается и закрывается в этой функции; память из GetClipboardData
    // принадлежит системе и читается только между GlobalLock и GlobalUnlock до нуля-терминатора.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut result = None;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle).cast::<u16>();
            if !ptr.is_null() {
                let mut len = 0;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                result = Some(String::from_utf16_lossy(std::slice::from_raw_parts(
                    ptr, len,
                )));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
fn platform() -> Option<String> {
    use std::process::{Command, Stdio};
    let tools: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbpaste", &[])]
    } else if cfg!(target_os = "android") {
        // Termux: нужен пакет termux-api (`pkg install termux-api`).
        &[("termux-clipboard-get", &[])]
    } else {
        &[
            ("wl-paste", &["--no-newline"]),
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("xsel", &["--clipboard", "--output"]),
        ]
    };
    tools.iter().find_map(|(bin, args)| {
        let out = Command::new(bin)
            .args(*args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    })
}
