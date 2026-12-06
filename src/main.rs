// Приложение в своём окне не открывает консоль в Windows.
#![cfg_attr(all(windows, feature = "app"), windows_subsystem = "windows")]

mod app;
mod config;
mod core;
mod ui;
#[cfg(feature = "app")]
mod window;

use app::App;
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event,
};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use crossterm::{cursor::Show, execute};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use ui::terminal_graphics::{GraphicsProtocol, probe};

#[derive(Default)]
struct TerminalSession {
    protocol: GraphicsProtocol,
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let mut stdout = io::stdout();
        if std::thread::panicking() {
            let _ = ui::terminal_graphics::erase_all(self.protocol, &mut stdout);
        }
        let _ = execute!(
            stdout,
            DisableBracketedPaste,
            DisableMouseCapture,
            LeaveAlternateScreen,
            Show
        );
        let _ = disable_raw_mode();
    }
}

/// glibc заводит отдельную кучу на каждый поток (у плеера их больше десятка) и не
/// спешит возвращать память системе: одна общая куча и частый возврат экономят мегабайты.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn tune_allocator() {
    unsafe extern "C" {
        fn mallopt(param: i32, value: i32) -> i32;
    }
    const M_TRIM_THRESHOLD: i32 = -1;
    const M_ARENA_MAX: i32 = -8;
    // SAFETY: mallopt только меняет настройки glibc и вызывается до запуска потоков.
    unsafe {
        mallopt(M_ARENA_MAX, 1);
        mallopt(M_TRIM_THRESHOLD, 64 * 1024);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn tune_allocator() {}

/// Статическая сборка (для старых и крошечных дистрибутивов) несёт ALSA в себе, но
/// читает её настройки из системы. Где их нет (Tiny Core без alsa-config), даём
/// простейшие: звук сразу на первую звуковую карту.
#[cfg(all(target_os = "linux", target_env = "musl"))]
fn alsa_fallback_config() {
    if std::env::var_os("ALSA_CONFIG_PATH").is_some()
        || std::path::Path::new("/usr/share/alsa/alsa.conf").exists()
    {
        return;
    }
    let path = std::env::temp_dir().join("mus-term-alsa.conf");
    let config = "pcm.!default { type plug slave.pcm { type hw card 0 device 0 } }\n\
                  ctl.!default { type hw card 0 }\n";
    if std::fs::write(&path, config).is_ok() {
        // SAFETY: вызывается в самом начале main, до запуска других потоков.
        unsafe { std::env::set_var("ALSA_CONFIG_PATH", &path) };
    }
}

#[cfg(not(all(target_os = "linux", target_env = "musl")))]
fn alsa_fallback_config() {}

/// Очищает экран и заставляет перерисовать всё. В отличие от `Terminal::clear`, не
/// спрашивает у терминала позицию курсора: простые терминалы (консоли крошечных
/// дистрибутивов, последовательный порт) на этот вопрос не отвечают.
fn clear_screen<B: ratatui::backend::Backend>(terminal: &mut Terminal<B>) -> Result<(), B::Error> {
    terminal
        .backend_mut()
        .clear_region(ratatui::backend::ClearType::All)?;
    terminal.current_buffer_mut().reset();
    terminal.swap_buffers();
    Ok(())
}

/// Консоль Windows XP/2000 не понимает escape-последовательности и знает только 16
/// цветов. `MUS_TERM_COLORS=16` включает этот режим где угодно.
fn basic_console() -> bool {
    if std::env::var("MUS_TERM_COLORS").is_ok_and(|v| v == "16") {
        return true;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{
            ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE,
            SetConsoleMode,
        };
        // SAFETY: только читает и пробует установить режим своей консоли.
        unsafe {
            let handle = GetStdHandle(STD_OUTPUT_HANDLE);
            let mut mode = 0;
            if GetConsoleMode(handle, &mut mode) == 0 {
                return false;
            }
            if mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0 {
                return false;
            }
            return SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) == 0;
        }
    }
    #[allow(unreachable_code)]
    false
}

/// Текст, если все события — обычные напечатанные символы (отпускания клавиш не в счёт).
fn typed_chars(events: &[Event]) -> Option<String> {
    use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
    let mut text = String::new();
    for event in events {
        let Event::Key(key) = event else {
            return None;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        let KeyCode::Char(c) = key.code else {
            return None;
        };
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return None;
        }
        text.push(c);
    }
    Some(text)
}

/// Старая консоль Windows вставляет путь перетащенного файла не вставкой, а как
/// быстро напечатанные символы — плеер принял бы их за горячие клавиши. Пачка
/// символов, похожая на путь к файлу, превращается в обычную вставку.
fn typed_paste(events: Vec<Event>) -> Vec<Event> {
    if let Some(text) = typed_chars(&events) {
        let path = text.trim().trim_matches('"');
        let looks_like_path = path.chars().count() >= 5
            && (path.contains('\\') || path.starts_with('/'))
            && path
                .rsplit(['/', '\\'])
                .next()
                .is_some_and(|name| name.contains('.'));
        if looks_like_path {
            return vec![Event::Paste(text)];
        }
    }
    events
}

/// Ждёт ввода до `timeout`. В старой консоли Windows картинки рисуются прямо в её
/// окно, а консоль перерисовывает текст в своём потоке чуть позже и стирает их.
/// Поэтому сразу после кадра картинки подновляются каждые несколько миллисекунд:
/// стёртое место возвращается раньше, чем глаз заметит мигание.
fn wait_for_input(app: &mut App, timeout: Duration) -> io::Result<bool> {
    if !app.graphics.gdi_active() {
        return event::poll(timeout);
    }
    const STEP: Duration = Duration::from_millis(4);
    const WINDOW: Duration = Duration::from_millis(80);
    let start = Instant::now();
    loop {
        let waited = start.elapsed();
        if waited >= timeout {
            return Ok(false);
        }
        let left = timeout - waited;
        let slice = if waited < WINDOW {
            STEP.min(left)
        } else {
            left
        };
        if event::poll(slice)? {
            return Ok(true);
        }
        app.graphics.gdi_reblit();
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tune_allocator();
    alsa_fallback_config();
    let mut lite = false;
    let mut tui = !cfg!(feature = "app");
    let cli_paths: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .filter(|arg| {
            // `--lite` — лёгкий режим для слабых компьютеров.
            let flag = arg == "--lite";
            lite |= flag;
            // `--tui` — приложение работает в терминале, как обычная сборка.
            let terminal = arg == "--tui";
            tui |= terminal;
            !flag && !terminal
        })
        .map(PathBuf::from)
        .collect();

    #[cfg(feature = "app")]
    if !tui {
        ui::terminal_graphics::set_windowed();
        window::extend_path();
    }
    let mut app = App::new(cli_paths).map_err(|e| io::Error::other(e))?;
    if lite {
        app.enable_lite_mode("Флаг --lite");
    }
    #[cfg(feature = "app")]
    if !tui {
        return window::run(app);
    }
    run_terminal(app)
}

fn run_terminal(mut app: App) -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    let mut session = TerminalSession::default();
    let mut stdout = io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )?;
    ui::set_basic_colors(basic_console());
    let (caps, replay) = probe(&mut stdout);
    session.protocol = caps.protocol();
    app.graphics.set_caps(caps);
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    clear_screen(&mut terminal)?;

    let mut replay = replay.into_iter();

    let mut last_tick = Instant::now();

    let res = (|| -> io::Result<()> {
        while !app.should_quit {
            let now = Instant::now();
            let dt = now.duration_since(last_tick).as_secs_f32().min(0.1);
            last_tick = now;

            app.tick(dt);
            let frame_start = Instant::now();
            terminal.draw(|f| ui::draw(f, &mut app))?;
            app.note_frame_time(frame_start.elapsed());
            if app.graphics.prepare_output(terminal.backend_mut())? {
                clear_screen(&mut terminal)?;
                terminal.draw(|f| ui::draw(f, &mut app))?;
            }
            app.graphics.present(terminal.backend_mut())?;
            for event in replay.by_ref() {
                ui::input::handle_event(&mut app, event);
                if app.should_quit {
                    return Ok(());
                }
            }

            let elapsed = now.elapsed();
            // Частота кадров зависит от того, движется ли что-то на экране.
            let timeout = app.frame_interval().saturating_sub(elapsed);
            if wait_for_input(&mut app, timeout)? {
                // Все события, что уже пришли, обрабатываются в этом же кадре.
                let mut events = vec![event::read()?];
                while event::poll(Duration::ZERO)? {
                    events.push(event::read()?);
                }
                if typed_chars(&events).is_some_and(|text| text.chars().count() >= 3) {
                    // Строка печатается консолью быстро, но не мгновенно: дождёмся конца.
                    while event::poll(Duration::from_millis(20))? {
                        events.push(event::read()?);
                    }
                }
                for evt in typed_paste(events) {
                    ui::input::handle_event(&mut app, evt);
                    if app.should_quit {
                        break;
                    }
                }
            }
        }
        Ok(())
    })();

    let cleanup = app.graphics.cleanup(terminal.backend_mut());
    if res.is_err() || cleanup.is_err() {
        let _ = ui::terminal_graphics::erase_all(session.protocol, terminal.backend_mut());
    }
    drop(session);
    let config_error = app.shutdown();
    if let Some(error) = config_error {
        eprintln!("{error}");
    }
    res?;
    cleanup?;
    Ok(())
}

#[cfg(test)]
mod typed_paste_tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    fn typed(text: &str) -> Vec<Event> {
        text.chars()
            .flat_map(|c| {
                let press = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
                let mut release = press;
                release.kind = KeyEventKind::Release;
                [Event::Key(press), Event::Key(release)]
            })
            .collect()
    }

    #[test]
    fn a_dropped_file_path_becomes_a_paste_but_hotkeys_stay_keys() {
        let dropped = typed(r#""C:\Users\me\Skins\Big Bento.wsz""#);
        assert!(matches!(
            typed_paste(dropped).as_slice(),
            [Event::Paste(text)] if text.ends_with(".wsz\"")
        ));
        assert_eq!(typed_paste(typed("/home/me/a.wsz")).len(), 1);
        assert_eq!(typed_paste(typed("jjk")).len(), 6);
        assert_eq!(typed_paste(typed("hello world")).len(), 22);
    }
}
