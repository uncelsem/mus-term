//! Плеер в своём окне: тот же интерфейс, что и в терминале, но рисуется сам —
//! шрифт, псевдографика и картинки (обложки, скины Winamp) выводятся в пиксели окна.

mod backend;
mod keys;
mod paint;

use crate::app::App;
use crate::ui;
use crate::ui::terminal_graphics::TerminalCaps;
use backend::GridBackend;
use crossterm::event::{Event, MouseButton, MouseEvent, MouseEventKind};
use paint::{Canvas, DEFAULT_BG, Painter};
use ratatui::Terminal;
use ratatui::layout::{Rect, Size};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Icon, Window, WindowId};

/// Высота строки текста в логических пикселях при обычном масштабе.
const BASE_LINE: f32 = 18.0;

/// Приложение, запущенное из Finder, меню или ярлыка, не получает PATH из настроек
/// оболочки: добавляем обычные места yt-dlp и JavaScript (Homebrew, ~/.local/bin, Deno, Bun).
/// Вызывается в начале main, до запуска других потоков.
pub fn extend_path() {
    if cfg!(windows) {
        return;
    }
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let mut extra = vec![
        std::path::PathBuf::from("/opt/homebrew/bin"),
        std::path::PathBuf::from("/usr/local/bin"),
    ];
    if let Some(home) = home {
        extra.extend([
            home.join(".local/bin"),
            home.join(".deno/bin"),
            home.join(".bun/bin"),
        ]);
    }
    let before = dirs.len();
    for dir in extra {
        if dir.is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    if dirs.len() != before
        && let Ok(path) = std::env::join_paths(dirs)
    {
        // SAFETY: вызывается в самом начале main, до запуска других потоков.
        unsafe { std::env::set_var("PATH", path) };
    }
}

pub fn run(mut app: App) -> Result<(), Box<dyn std::error::Error>> {
    // В окне картинки есть всегда: обложки показываются по-настоящему, а не символами.
    if app.config.glyph_palette == crate::core::types::GlyphPalette::Ascii {
        app.config.glyph_palette = crate::core::types::GlyphPalette::Pixel;
    }
    let event_loop = EventLoop::new()?;
    let mut shell = Shell::new(app);
    event_loop.run_app(&mut shell)?;
    shell.finish();
    Ok(())
}

struct View {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    terminal: Terminal<GridBackend>,
    canvas: Vec<u32>,
    size: (usize, usize),
    images: Vec<Rect>,
}

struct Shell {
    app: App,
    view: Option<View>,
    painter: Painter,
    scale: f64,
    zoom: f32,
    modifiers: ModifiersState,
    pointer: Option<PhysicalPosition<f64>>,
    hover: Option<(u16, u16)>,
    pressed: Option<MouseButton>,
    wheel: f64,
    last_tick: Instant,
    next_frame: Instant,
    redraw: bool,
    finished: bool,
    title: String,
    /// Размер окна до включения скина Winamp: возвращается, когда скин выключают.
    before_winamp: Option<Option<PhysicalSize<u32>>>,
}

impl Shell {
    fn new(app: App) -> Self {
        Self {
            app,
            view: None,
            painter: Painter::new(BASE_LINE),
            scale: 1.0,
            zoom: 1.0,
            modifiers: ModifiersState::empty(),
            pointer: None,
            hover: None,
            pressed: None,
            wheel: 0.0,
            last_tick: Instant::now(),
            next_frame: Instant::now(),
            redraw: true,
            finished: false,
            title: String::new(),
            before_winamp: None,
        }
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.app.should_quit = true;
        if let Some(error) = self.app.shutdown() {
            eprintln!("{error}");
        }
    }

    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn std::error::Error>> {
        let attributes = Window::default_attributes()
            .with_title("mus-term")
            .with_inner_size(LogicalSize::new(1180.0, 760.0))
            .with_min_inner_size(LogicalSize::new(360.0, 240.0))
            .with_window_icon(icon());
        #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            let attributes =
                WindowAttributesExtWayland::with_name(attributes, "mus-term", "mus-term");
            WindowAttributesExtX11::with_name(attributes, "mus-term", "mus-term")
        };
        let window = Rc::new(event_loop.create_window(attributes)?);
        let context = softbuffer::Context::new(Rc::clone(&window))?;
        let surface = softbuffer::Surface::new(&context, Rc::clone(&window))?;
        self.scale = window.scale_factor();
        self.painter.set_size(self.line_height());
        let terminal = Terminal::new(GridBackend::new(1, 1))?;
        self.view = Some(View {
            window,
            surface,
            terminal,
            canvas: Vec::new(),
            size: (0, 0),
            images: Vec::new(),
        });
        self.resized();
        Ok(())
    }

    fn line_height(&self) -> f32 {
        (BASE_LINE * self.zoom * self.scale as f32).round()
    }

    /// Пересчитывает сетку ячеек под размер окна и сообщает интерфейсу.
    fn resized(&mut self) {
        let Some(view) = &mut self.view else {
            return;
        };
        let size = view.window.inner_size();
        let (width, height) = (size.width.max(1) as usize, size.height.max(1) as usize);
        if let (Some(w), Some(h)) = (
            NonZeroU32::new(width as u32),
            NonZeroU32::new(height as u32),
        ) {
            let _ = view.surface.resize(w, h);
        }
        view.size = (width, height);
        view.canvas = vec![DEFAULT_BG; width * height];
        let (cw, ch) = self.painter.cell;
        let cols = (width as u32 / cw).clamp(1, u32::from(u16::MAX)) as u16;
        let rows = (height as u32 / ch).clamp(1, u32::from(u16::MAX)) as u16;
        let backend = view.terminal.backend_mut();
        backend.resize(cols, rows);
        backend.pixels = Size::new(width as u16, height as u16);
        let _ = view.terminal.resize(Rect::new(0, 0, cols, rows));
        view.terminal.backend_mut().touch_all();
        view.images.clear();
        let background = [
            (DEFAULT_BG >> 16) as u8,
            (DEFAULT_BG >> 8) as u8,
            DEFAULT_BG as u8,
        ];
        self.app
            .graphics
            .set_caps(TerminalCaps::window((cw as u16, ch as u16), background));
        ui::input::handle_event(&mut self.app, Event::Resize(cols, rows));
        self.redraw = true;
    }

    fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(0.6, 3.0);
        self.painter.set_size(self.line_height());
        self.resized();
    }

    fn send(&mut self, event: Event) {
        ui::input::handle_event(&mut self.app, event);
        self.redraw = true;
    }

    fn cell_at(&self, position: PhysicalPosition<f64>) -> Option<(u16, u16)> {
        let view = self.view.as_ref()?;
        let backend = view.terminal.backend();
        let (cw, ch) = self.painter.cell;
        if position.x < 0.0 || position.y < 0.0 {
            return None;
        }
        let col = (position.x / f64::from(cw)) as u16;
        let row = (position.y / f64::from(ch)) as u16;
        Some((col.min(backend.cols - 1), row.min(backend.rows - 1)))
    }

    fn mouse(&mut self, kind: MouseEventKind, cell: (u16, u16)) {
        let modifiers = keys::modifiers(self.modifiers);
        self.send(Event::Mouse(MouseEvent {
            kind,
            column: cell.0,
            row: cell.1,
            modifiers,
        }));
    }

    fn frame(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;
        self.app.tick(dt);
        let Some(view) = &mut self.view else {
            return;
        };
        let started = Instant::now();
        if view.terminal.draw(|f| ui::draw(f, &mut self.app)).is_err() {
            return;
        }
        self.app.note_frame_time(started.elapsed());
        let _ = self.app.graphics.prepare_output(std::io::sink());
        let _ = self.app.graphics.present(std::io::sink());

        // Где картинки исчезли или сдвинулись, текст под ними рисуется заново.
        let images = self.app.graphics.window_images();
        let rects: Vec<Rect> = images.iter().map(|(rect, _, _)| *rect).collect();
        if rects != view.images {
            let backend = view.terminal.backend_mut();
            for rect in view.images.iter().chain(&rects) {
                backend.touch_rows(rect.y, rect.bottom());
            }
            view.images = rects;
        }

        let (width, height) = view.size;
        let backend = view.terminal.backend_mut();
        let mut canvas = Canvas {
            pixels: &mut view.canvas,
            width,
            height,
        };
        let (cw, ch) = self.painter.cell;
        for y in 0..backend.rows {
            if !backend.dirty[usize::from(y)] {
                continue;
            }
            backend.dirty[usize::from(y)] = false;
            let start = usize::from(y) * usize::from(backend.cols);
            let cells = &backend.cells[start..start + usize::from(backend.cols)];
            self.painter.paint_row(&mut canvas, y, cells, true);
            if y + 1 == backend.rows {
                // Полоса под последней строкой — цветом фона этой строки.
                let top = (usize::from(backend.rows)) * ch as usize;
                let row: Vec<u32> = canvas.pixels
                    [(top.saturating_sub(1)).min(height.saturating_sub(1)) * width..][..width]
                    .to_vec();
                for line in top..height {
                    canvas.pixels[line * width..(line + 1) * width].copy_from_slice(&row);
                }
            }
        }
        for (rect, size, pixels) in &images {
            blit(&mut canvas, *rect, (cw, ch), *size, pixels);
        }

        let Ok(mut buffer) = view.surface.buffer_mut() else {
            return;
        };
        if buffer.len() == view.canvas.len() {
            buffer.copy_from_slice(&view.canvas);
        }
        let backend = view.terminal.backend();
        if backend.cursor_visible && buffer.len() == view.canvas.len() {
            let x0 = usize::from(backend.cursor.x) * cw as usize;
            let y0 = usize::from(backend.cursor.y) * ch as usize;
            let bar = (cw as usize / 8).max(2);
            for y in y0..(y0 + ch as usize).min(height) {
                for x in x0..(x0 + bar).min(width) {
                    buffer[y * width + x] = paint::DEFAULT_FG;
                }
            }
        }
        let _ = buffer.present();
        self.update_title();
        self.fit_winamp();
        self.next_frame = Instant::now() + self.app.frame_interval();
    }

    /// Со скином Winamp окно само принимает его размер, без скина — прежний.
    fn fit_winamp(&mut self) {
        let winamp = self.app.view_mode == crate::core::types::PlayerView::Split
            && ui::winamp_player::active().is_some();
        let Some(view) = &self.view else {
            return;
        };
        if winamp == self.before_winamp.is_some() {
            return;
        }
        if view.window.fullscreen().is_some() || view.window.is_maximized() {
            // Развёрнутое окно не трогаем: экран Winamp встанет по центру.
            self.before_winamp = winamp.then_some(None);
            return;
        }
        if winamp {
            let current = view.window.inner_size();
            let screen = view
                .window
                .current_monitor()
                .map(|monitor| monitor.size())
                .unwrap_or(PhysicalSize::new(1920, 1080));
            // Оставляем место под панель задач и заголовок окна.
            let room = (screen.width * 9 / 10, screen.height * 85 / 100);
            let cell = self.painter.cell;
            // Пиксели скина крупнее на экранах с увеличением (HiDPI).
            let dpi = self.scale as f32;
            let size = [2.0, 1.5, 1.0]
                .iter()
                .map(|scale| ui::winamp_desk::window_pixels(scale * dpi, cell))
                .find(|&(w, h)| w <= room.0 && h <= room.1)
                .unwrap_or_else(|| ui::winamp_desk::window_pixels(dpi, cell));
            self.before_winamp = Some(Some(current));
            let _ = view
                .window
                .request_inner_size(PhysicalSize::new(size.0, size.1));
        } else if let Some(Some(size)) = self.before_winamp.take() {
            let _ = view.window.request_inner_size(size);
        }
    }

    fn update_title(&mut self) {
        let title = match self.app.current_track() {
            Some(track) if !track.artist.is_empty() => {
                format!("{} – {} — mus-term", track.artist, track.title)
            }
            Some(track) => format!("{} — mus-term", track.title),
            None => "mus-term".to_string(),
        };
        if title != self.title
            && let Some(view) = &self.view
        {
            view.window.set_title(&title);
            self.title = title;
        }
    }

    /// Сочетания самого окна: масштаб текста и полноэкранный режим.
    fn window_shortcut(&mut self, key: &Key) -> bool {
        let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
        match key {
            Key::Character(c) if ctrl && matches!(c.as_str(), "=" | "+") => {
                self.set_zoom(self.zoom + 0.1);
                true
            }
            Key::Character(c) if ctrl && c.as_str() == "-" => {
                self.set_zoom(self.zoom - 0.1);
                true
            }
            Key::Character(c) if ctrl && c.as_str() == "0" => {
                self.set_zoom(1.0);
                true
            }
            Key::Named(NamedKey::F11) => {
                if let Some(view) = &self.view {
                    let full = view.window.fullscreen().is_some();
                    view.window
                        .set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
                }
                true
            }
            _ => false,
        }
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_none()
            && let Err(error) = self.create(event_loop)
        {
            eprintln!("mus-term: не удалось открыть окно: {error}");
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.app.should_quit = true;
            }
            WindowEvent::Resized(_) => self.resized(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = scale_factor;
                self.painter.set_size(self.line_height());
                self.resized();
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed && self.window_shortcut(&event.logical_key)
                {
                    return;
                }
                if let Some(key) = keys::key(&event, self.modifiers) {
                    self.send(Event::Key(key));
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = Some(position);
                let Some(cell) = self.cell_at(position) else {
                    return;
                };
                if self.hover != Some(cell) {
                    self.hover = Some(cell);
                    let kind = match self.pressed {
                        Some(button) => MouseEventKind::Drag(button),
                        None => MouseEventKind::Moved,
                    };
                    self.mouse(kind, cell);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = None;
                self.hover = None;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    _ => return,
                };
                let Some(cell) = self.pointer.and_then(|p| self.cell_at(p)) else {
                    return;
                };
                let kind = if state == ElementState::Pressed {
                    self.pressed = Some(button);
                    MouseEventKind::Down(button)
                } else {
                    self.pressed = None;
                    MouseEventKind::Up(button)
                };
                self.mouse(kind, cell);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.y / f64::from(self.painter.cell.1),
                };
                if self.modifiers.control_key() {
                    self.set_zoom(self.zoom + if lines > 0.0 { 0.1 } else { -0.1 });
                    return;
                }
                self.wheel += lines;
                let Some(cell) = self.pointer.and_then(|p| self.cell_at(p)) else {
                    return;
                };
                while self.wheel.abs() >= 1.0 {
                    let up = self.wheel > 0.0;
                    self.wheel -= self.wheel.signum();
                    let kind = if up {
                        MouseEventKind::ScrollUp
                    } else {
                        MouseEventKind::ScrollDown
                    };
                    self.mouse(kind, cell);
                }
            }
            WindowEvent::DroppedFile(path) => {
                self.send(Event::Paste(path.display().to_string()));
            }
            WindowEvent::Focused(false) => {
                self.pressed = None;
                self.modifiers = ModifiersState::empty();
            }
            WindowEvent::RedrawRequested => {
                self.redraw = false;
                self.frame();
            }
            _ => {}
        }
        if self.app.should_quit {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.should_quit {
            event_loop.exit();
            return;
        }
        let now = Instant::now();
        if (self.redraw || now >= self.next_frame)
            && let Some(view) = &self.view
        {
            view.window.request_redraw();
            // Если система не пришлёт перерисовку (окно свёрнуто), время всё равно идёт.
            self.next_frame = now + Duration::from_millis(500);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.finish();
    }
}

/// Выводит картинку BGRA в область `rect` (в ячейках), растягивая её при необходимости.
fn blit(canvas: &mut Canvas, rect: Rect, cell: (u32, u32), size: (u32, u32), pixels: &[u8]) {
    let (cw, ch) = (cell.0 as usize, cell.1 as usize);
    let (sw, sh) = (size.0 as usize, size.1 as usize);
    if sw == 0 || sh == 0 || pixels.len() < sw * sh * 4 {
        return;
    }
    let x0 = usize::from(rect.x) * cw;
    let y0 = usize::from(rect.y) * ch;
    let dw = usize::from(rect.width) * cw;
    let dh = usize::from(rect.height) * ch;
    let pixel = |x: usize, y: usize| {
        let i = (y * sw + x) * 4;
        (u32::from(pixels[i + 2]) << 16) | (u32::from(pixels[i + 1]) << 8) | u32::from(pixels[i])
    };
    for dy in 0..dh {
        let y = y0 + dy;
        if y >= canvas.height {
            break;
        }
        let sy = if sh == dh { dy } else { dy * sh / dh };
        let row = y * canvas.width;
        for dx in 0..dw {
            let x = x0 + dx;
            if x >= canvas.width {
                break;
            }
            let sx = if sw == dw { dx } else { dx * sw / dw };
            canvas.pixels[row + x] = pixel(sx, sy);
        }
    }
}

fn icon() -> Option<Icon> {
    let image = image::load_from_memory(include_bytes!("../../assets/app/icon-64.png")).ok()?;
    let image = image.into_rgba8();
    let (w, h) = image.dimensions();
    Icon::from_rgba(image.into_raw(), w, h).ok()
}
