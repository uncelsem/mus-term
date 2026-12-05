//! Окно плеера, собранное из деталей скина Winamp. Скин разбирается на части по
//! классической раскладке Winamp 2: фон `main.bmp`, заголовок `titlebar.bmp`,
//! кнопки `cbuttons.bmp`, цифры времени `numbers.bmp`, шрифт `text.bmp`, полоса
//! перемотки `posbar.bmp`, громкость `volume.bmp`, баланс `balance.bmp`,
//! индикаторы `playpaus.bmp` и `monoster.bmp`, перемешивание и повтор
//! `shufrep.bmp`, цвета визуализатора `viscolor.txt`. Из них каждый кадр заново
//! собирается окно 275×116 с живым временем, названием, громкостью и спектром,
//! и оно показывается картинкой (HD-графика терминала) или пикселями `▀`.

use crate::app::App;
use crate::core::types::{RepeatMode, TransportState};
use crate::ui::hitboxes::HitAction;
use crate::ui::terminal_graphics::{PlacementRequest, RasterSource, Surface};
use image::{Rgba, RgbaImage};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub const WIDTH: u32 = 275;
pub const HEIGHT: u32 = 116;

/// Детали скина.
pub struct Sprites {
    sheets: HashMap<&'static str, RgbaImage>,
    /// 24 цвета визуализатора (`viscolor.txt`).
    vis: Vec<Rgba<u8>>,
    /// Фон списка из `pledit.txt` (NormalBG).
    pub(crate) list_bg: Rgba<u8>,
}

const SHEETS: [&str; 14] = [
    "main", "titlebar", "cbuttons", "numbers", "nums_ex", "text", "posbar", "volume", "balance",
    "playpaus", "monoster", "shufrep", "pledit", "eqmain",
];

impl Sprites {
    fn load(path: &Path) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        let files = crate::ui::winamp_skin::unzip(&data);
        let mut sheets = HashMap::new();
        for name in SHEETS {
            let file = format!("{name}.bmp");
            if let Some((_, bytes)) = files.iter().find(|(n, _)| *n == file)
                && let Ok(image) = image::load_from_memory(bytes)
            {
                sheets.insert(name, image.into_rgba8());
            }
        }
        sheets.get("main")?;
        let vis = files
            .iter()
            .find(|(n, _)| n == "viscolor.txt")
            .map(|(_, text)| {
                crate::ui::winamp_skin::vis_colors(&String::from_utf8_lossy(text))
                    .into_iter()
                    .filter_map(|c| match c {
                        Color::Rgb(r, g, b) => Some(Rgba([r, g, b, 255])),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let list_bg = files
            .iter()
            .find(|(n, _)| n == "pledit.txt")
            .and_then(|(_, text)| {
                String::from_utf8_lossy(text).lines().find_map(|line| {
                    let (k, v) = line.split_once('=')?;
                    if !k.trim().eq_ignore_ascii_case("NormalBG") {
                        return None;
                    }
                    match crate::ui::winamp_skin::hex(v)? {
                        Color::Rgb(r, g, b) => Some(Rgba([r, g, b, 255])),
                        _ => None,
                    }
                })
            })
            .unwrap_or(Rgba([0, 0, 0, 255]));
        Some(Self {
            sheets,
            vis,
            list_bg,
        })
    }

    /// Кусок `w×h` листа `sheet` из точки `(sx, sy)` — в окно в точку `(dx, dy)`.
    pub(crate) fn draw(
        &self,
        out: &mut RgbaImage,
        sheet: &str,
        src: (u32, u32, u32, u32),
        dst: (u32, u32),
    ) {
        let Some(sheet) = self.sheets.get(sheet) else {
            return;
        };
        let (sx, sy, w, h) = src;
        for y in 0..h {
            for x in 0..w {
                let (px, py) = (sx + x, sy + y);
                let (ox, oy) = (dst.0 + x, dst.1 + y);
                if px < sheet.width()
                    && py < sheet.height()
                    && ox < out.width()
                    && oy < out.height()
                {
                    out.put_pixel(ox, oy, *sheet.get_pixel(px, py));
                }
            }
        }
    }

    pub(crate) fn has(&self, sheet: &str) -> bool {
        self.sheets.contains_key(sheet)
    }

    #[cfg(test)]
    pub(crate) fn for_tests(sheets: &[(&'static str, RgbaImage)], list_bg: Rgba<u8>) -> Self {
        Self {
            sheets: sheets.iter().cloned().collect(),
            vis: Vec::new(),
            list_bg,
        }
    }

    fn vis_color(&self, index: usize, fallback: Rgba<u8>) -> Rgba<u8> {
        self.vis.get(index).copied().unwrap_or(fallback)
    }
}

thread_local! {
    static CACHE: RefCell<Option<(PathBuf, Option<SystemTime>, Option<Arc<Sprites>>)>> =
        const { RefCell::new(None) };
}

/// Детали текущего скина, если он собран из скина Winamp.
pub fn active() -> Option<Arc<Sprites>> {
    let path = crate::ui::theme::winamp_skin()?;
    let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((cached, when, sprites)) = &*cache
            && *cached == path
            && *when == stamp
        {
            return sprites.clone();
        }
        let sprites = Sprites::load(&path).map(Arc::new);
        *cache = Some((path, stamp, sprites.clone()));
        sprites
    })
}

/// Всё, что окно показывает.
#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct State {
    pub seconds: u64,
    pub transport: Transport,
    pub title: String,
    /// Сдвиг бегущей строки названия, в символах.
    pub scroll: usize,
    pub kbps: Option<u32>,
    pub khz: Option<u32>,
    pub stereo: Option<bool>,
    /// 0–1000.
    pub volume: u16,
    /// 0–1000; `None` — длина неизвестна.
    pub position: Option<u16>,
    pub shuffle: bool,
    pub repeat: bool,
    /// Высота 19 столбиков спектра, 0–16.
    pub bars: [u8; 19],
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Transport {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// Кириллица и прочее, чего нет в шрифте Winamp, — латиницей.
fn transliterate(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let latin = match lower {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            'г' => "g",
            'д' => "d",
            'е' => "e",
            'ё' => "e",
            'ж' => "zh",
            'з' => "z",
            'и' => "i",
            'й' => "y",
            'к' => "k",
            'л' => "l",
            'м' => "m",
            'н' => "n",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'у' => "u",
            'ф' => "f",
            'х' => "h",
            'ц' => "c",
            'ч' => "ch",
            'ш' => "sh",
            'щ' => "sch",
            'ъ' => "",
            'ы' => "y",
            'ь' => "",
            'э' => "e",
            'ю' => "yu",
            'я' => "ya",
            'і' => "i",
            'ї' => "yi",
            'є' => "ye",
            'ґ' => "g",
            _ => {
                out.push(if c.is_ascii() { c } else { ' ' });
                continue;
            }
        };
        out.push_str(latin);
    }
    out
}

/// Место символа в `text.bmp` (столбец, строка) по раскладке Winamp.
fn glyph(c: char) -> (u32, u32) {
    let c = c.to_ascii_lowercase();
    if c.is_ascii_lowercase() {
        return (c as u32 - 'a' as u32, 0);
    }
    if c.is_ascii_digit() {
        return (c as u32 - '0' as u32, 1);
    }
    match c {
        '"' => (26, 0),
        '@' => (27, 0),
        '.' => (11, 1),
        ':' => (12, 1),
        '(' | '<' | '{' => (13, 1),
        ')' | '>' | '}' => (14, 1),
        '-' | '~' => (15, 1),
        '\'' | '`' => (16, 1),
        '!' => (17, 1),
        '_' => (18, 1),
        '+' => (19, 1),
        '\\' => (20, 1),
        '/' | '|' => (21, 1),
        '[' => (22, 1),
        ']' => (23, 1),
        '^' => (24, 1),
        '&' => (25, 1),
        '%' => (26, 1),
        ',' | ';' => (27, 1),
        '=' => (28, 1),
        '$' => (29, 1),
        '#' => (30, 1),
        '?' => (3, 2),
        '*' => (4, 2),
        _ => (30, 0),
    }
}

pub(crate) fn draw_text(
    sprites: &Sprites,
    out: &mut RgbaImage,
    text: &str,
    at: (u32, u32),
    chars: usize,
) {
    for (index, c) in text
        .chars()
        .chain(std::iter::repeat(' '))
        .take(chars)
        .enumerate()
    {
        let (col, row) = glyph(c);
        sprites.draw(
            out,
            "text",
            (col * 5, row * 6, 5, 6),
            (at.0 + index as u32 * 5, at.1),
        );
    }
}

/// Собирает окно плеера.
pub fn compose(sprites: &Sprites, state: &State) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(WIDTH, HEIGHT, Rgba([0, 0, 0, 255]));
    sprites.draw(&mut out, "main", (0, 0, WIDTH, HEIGHT), (0, 0));
    sprites.draw(&mut out, "titlebar", (27, 0, WIDTH, 14), (0, 0));

    // Индикатор: играет, пауза, стоп.
    let indicator = match state.transport {
        Transport::Playing => 0,
        Transport::Paused => 9,
        Transport::Stopped => 18,
    };
    sprites.draw(&mut out, "playpaus", (indicator, 0, 9, 9), (26, 28));

    // Время: минуты и секунды цифрами скина.
    if state.transport != Transport::Stopped {
        let sheet = if sprites.has("numbers") {
            "numbers"
        } else {
            "nums_ex"
        };
        let minutes = (state.seconds / 60).min(99);
        let seconds = state.seconds % 60;
        for (digit, x) in [
            (minutes / 10, 48),
            (minutes % 10, 60),
            (seconds / 10, 78),
            (seconds % 10, 90),
        ] {
            sprites.draw(&mut out, sheet, (digit as u32 * 9, 0, 9, 13), (x, 26));
        }
    }

    // Бегущая строка названия, битрейт и частота.
    let title: String = {
        let text = transliterate(&state.title);
        if text.chars().count() > 31 {
            let padded = format!("{text}  ***  ");
            let len = padded.chars().count();
            padded
                .chars()
                .cycle()
                .skip(state.scroll % len)
                .take(31)
                .collect()
        } else {
            text
        }
    };
    draw_text(sprites, &mut out, &title, (111, 27), 31);
    if let Some(kbps) = state.kbps {
        draw_text(
            sprites,
            &mut out,
            &format!("{:>3}", kbps.min(999)),
            (111, 43),
            3,
        );
    }
    if let Some(khz) = state.khz {
        draw_text(
            sprites,
            &mut out,
            &format!("{:>2}", khz.min(99)),
            (156, 43),
            2,
        );
    }
    let (stereo_row, mono_row) = match state.stereo {
        Some(true) => (0, 12),
        Some(false) => (12, 0),
        None => (12, 12),
    };
    sprites.draw(&mut out, "monoster", (0, stereo_row, 29, 12), (239, 41));
    sprites.draw(&mut out, "monoster", (29, mono_row, 27, 12), (212, 41));

    // Спектр цветами viscolor.txt: строка 0 сверху — цвет 2, нижняя — 17.
    let peak = sprites.vis_color(23, Rgba([255, 255, 255, 255]));
    for (bar, &height) in state.bars.iter().enumerate() {
        let x0 = 24 + bar as u32 * 4;
        for level in 0..u32::from(height.min(16)) {
            let row = 15 - level;
            let color = sprites.vis_color(2 + row as usize, Rgba([0, 255, 0, 255]));
            for dx in 0..3 {
                out.put_pixel(x0 + dx, 43 + row, color);
            }
        }
        if height > 0 && height < 16 {
            let row = 15 - u32::from(height);
            for dx in 0..3 {
                out.put_pixel(x0 + dx, 43 + row, peak);
            }
        }
    }

    // Громкость и баланс.
    let volume = u32::from(state.volume.min(1000));
    let frame = (volume * 27 + 500) / 1000;
    sprites.draw(&mut out, "volume", (0, frame * 15, 68, 13), (107, 57));
    if sprites
        .sheets
        .get("volume")
        .is_some_and(|s| s.height() >= 433)
    {
        sprites.draw(
            &mut out,
            "volume",
            (15, 422, 14, 11),
            (107 + volume * 54 / 1000, 58),
        );
    }
    sprites.draw(&mut out, "balance", (9, 0, 38, 13), (177, 57));
    if sprites
        .sheets
        .get("balance")
        .is_some_and(|s| s.height() >= 433)
    {
        sprites.draw(&mut out, "balance", (15, 422, 14, 11), (177 + 12, 58));
    }

    // Перемотка: ползунок только у трека известной длины.
    sprites.draw(&mut out, "posbar", (0, 0, 248, 10), (16, 72));
    if let Some(position) = state.position {
        let x = 16 + u32::from(position.min(1000)) * 219 / 1000;
        sprites.draw(&mut out, "posbar", (248, 0, 29, 10), (x, 72));
    }

    // Кнопки.
    for (sx, w, h, dx, dy) in [
        (0, 23, 18, 16, 88),
        (23, 23, 18, 39, 88),
        (46, 23, 18, 62, 88),
        (69, 23, 18, 85, 88),
        (92, 22, 18, 108, 88),
        (114, 22, 16, 136, 89),
    ] {
        sprites.draw(&mut out, "cbuttons", (sx, 0, w, h), (dx, dy));
    }
    let shuffle_row = if state.shuffle { 30 } else { 0 };
    let repeat_row = if state.repeat { 30 } else { 0 };
    sprites.draw(&mut out, "shufrep", (28, shuffle_row, 47, 15), (164, 89));
    sprites.draw(&mut out, "shufrep", (0, repeat_row, 28, 15), (210, 89));
    // Кнопок EQ и PL нет: эквалайзера в плеере нет, плейлист всегда на экране.
    // Если они нарисованы прямо на фоне скина, закрашиваем их.
    crate::ui::winamp_desk::erase(&mut out, (219, 58, 23, 12));
    crate::ui::winamp_desk::erase(&mut out, (242, 58, 23, 12));
    out
}

/// Состояние окна по состоянию плеера.
pub fn state(app: &App) -> State {
    let snapshot = &app.snapshot;
    let transport = match snapshot.state {
        TransportState::Playing | TransportState::Buffering => Transport::Playing,
        TransportState::Paused => Transport::Paused,
        _ => Transport::Stopped,
    };
    let track = app.current_track();
    let title = track.map_or_else(String::new, |t| {
        if t.artist.is_empty() {
            t.title.clone()
        } else {
            format!("{} - {}", t.artist, t.title)
        }
    });
    let bands = &app.analyzer.frame().bands;
    let mut bars = [0u8; 19];
    if transport == Transport::Playing {
        for (index, bar) in bars.iter_mut().enumerate() {
            let band = bands[index * (bands.len() - 1) / 18];
            *bar = (band.clamp(0.0, 1.0) * 16.0).round() as u8;
        }
    }
    State {
        seconds: snapshot.position_ms / 1000,
        transport,
        title,
        // Строка сдвигается на символ каждые 250 мс.
        scroll: (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() / 250)) as usize,
        kbps: track.and_then(|t| t.bitrate_kbps),
        khz: snapshot
            .source_format
            .as_ref()
            .map(|f| f.sample_rate)
            .or(track.and_then(|t| t.sample_rate))
            .map(|rate| (rate + 500) / 1000),
        stereo: snapshot
            .source_format
            .as_ref()
            .map(|f| f.channels >= 2)
            .or(track.and_then(|t| t.channels).map(|c| c >= 2)),
        volume: (app.config.volume.clamp(0.0, 1.0) * 1000.0).round() as u16,
        position: snapshot
            .duration_ms
            .filter(|d| *d > 0)
            .map(|d| (snapshot.position_ms.min(d) * 1000 / d) as u16),
        shuffle: app.config.shuffle,
        repeat: app.config.repeat != RepeatMode::Off,
        bars,
    }
}

/// Сколько строк займёт окно шириной `width` ячеек.
pub fn rows_for(width: u16, cell: (u16, u16)) -> u16 {
    let px_width = u32::from(width) * u32::from(cell.0);
    let px_height = px_width * HEIGHT / WIDTH;
    px_height.div_ceil(u32::from(cell.1.max(1))) as u16
}

/// Рисует окно в `area` (по ширине, сохраняя пропорции); возвращает занятую область.
pub fn draw(frame: &mut Frame, app: &mut App, area: Rect, sprites: &Sprites) -> Rect {
    let cell = app.graphics.caps().cell().unwrap_or((8, 16));
    let mut width = area.width;
    while width > 10 && rows_for(width, cell) > area.height {
        width -= 1;
    }
    let height = rows_for(width, cell).min(area.height);
    let rect = Rect::new(area.x + (area.width - width) / 2, area.y, width, height);
    if rect.is_empty() {
        return rect;
    }
    let state = state(app);
    let image = compose(sprites, &state);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        state.hash(&mut hasher);
        crate::ui::theme::winamp_skin().hash(&mut hasher);
        hasher.finish()
    };
    // Пиксельная графика: увеличиваем без размытия, кратно, до размера области.
    let target = u32::from(rect.width) * u32::from(cell.0);
    let factor = (target / WIDTH).max(1);
    let sharp = image::imageops::resize(
        &image,
        WIDTH * factor,
        HEIGHT * factor,
        image::imageops::FilterType::Nearest,
    );
    let ready = app.graphics.enabled()
        && app.graphics.request(PlacementRequest {
            surface: Surface::Winamp,
            rect,
            texture_key: key,
            source: RasterSource::Thumbnail(Arc::new(sharp)),
            mode: crate::core::types::CoverMode::StaticGlow,
            angle: 0.0,
        });
    if !ready {
        draw_half_blocks(frame, rect, &image);
    }
    register_buttons(app, rect);
    rect
}

/// Без графики терминала: окно пикселями `▀` (верх и низ ячейки — разные пиксели).
pub(crate) fn draw_half_blocks(frame: &mut Frame, rect: Rect, image: &RgbaImage) {
    let small = image::imageops::resize(
        image,
        u32::from(rect.width),
        u32::from(rect.height) * 2,
        image::imageops::FilterType::Triangle,
    );
    let buffer = frame.buffer_mut();
    for y in 0..rect.height {
        for x in 0..rect.width {
            let top = small.get_pixel(u32::from(x), u32::from(y) * 2).0;
            let bottom = small.get_pixel(u32::from(x), u32::from(y) * 2 + 1).0;
            if let Some(cell) = buffer.cell_mut((rect.x + x, rect.y + y)) {
                cell.set_symbol("▀")
                    .set_fg(Color::Rgb(top[0], top[1], top[2]))
                    .set_bg(Color::Rgb(bottom[0], bottom[1], bottom[2]));
            }
        }
    }
}

/// Кнопки, перемотка и громкость окна отвечают на клики мышью.
fn register_buttons(app: &mut App, rect: Rect) {
    let to_cells = |x: u32, y: u32, w: u32, h: u32| {
        let left = rect.x + (x * u32::from(rect.width) / WIDTH) as u16;
        let top = rect.y + (y * u32::from(rect.height) / HEIGHT) as u16;
        let right = rect.x + ((x + w) * u32::from(rect.width)).div_ceil(WIDTH) as u16;
        let bottom = rect.y + ((y + h) * u32::from(rect.height)).div_ceil(HEIGHT) as u16;
        Rect::new(
            left,
            top,
            right.saturating_sub(left).max(1),
            bottom.saturating_sub(top).max(1),
        )
        .intersection(rect)
    };
    for (x, y, w, h, action) in [
        (16, 72, 248, 10, HitAction::Progress),
        (107, 57, 68, 13, HitAction::VolumeSlider),
        (16, 88, 23, 18, HitAction::Previous),
        (39, 88, 23, 18, HitAction::PlayPause),
        (62, 88, 23, 18, HitAction::PlayPause),
        (85, 88, 23, 18, HitAction::PlayPause),
        (108, 88, 22, 18, HitAction::Next),
        (164, 89, 47, 15, HitAction::Shuffle),
        (210, 89, 28, 15, HitAction::Repeat),
    ] {
        app.hitboxes.add(to_cells(x, y, w, h), action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprites() -> Sprites {
        let mut sheets = HashMap::new();
        sheets.insert(
            "main",
            RgbaImage::from_pixel(WIDTH, HEIGHT, Rgba([10, 0, 20, 255])),
        );
        let mut numbers = RgbaImage::new(108, 13);
        for (x, _, pixel) in numbers.enumerate_pixels_mut() {
            // Каждая цифра своего цвета: по нему видно, какая нарисована.
            *pixel = Rgba([(x / 9) as u8 * 20, 200, 0, 255]);
        }
        sheets.insert("numbers", numbers);
        Sprites {
            sheets,
            vis: (0..24).map(|i| Rgba([i * 10, 0, 0, 255])).collect(),
            list_bg: Rgba([0, 0, 0, 255]),
        }
    }

    #[test]
    fn the_window_shows_time_digits_and_spectrum_from_the_skin() {
        let state = State {
            seconds: 125,
            transport: Transport::Playing,
            bars: [16; 19],
            ..State::default()
        };
        let image = compose(&sprites(), &state);
        assert_eq!(image.dimensions(), (WIDTH, HEIGHT));
        // 02:05 — цифры 0, 2, 0, 5.
        assert_eq!(image.get_pixel(48, 26).0[0], 0);
        assert_eq!(image.get_pixel(60, 26).0[0], 40);
        assert_eq!(image.get_pixel(90, 26).0[0], 100);
        // Верх столбика — цвет 2, низ — цвет 17.
        assert_eq!(image.get_pixel(24, 43).0[0], 20);
        assert_eq!(image.get_pixel(24, 58).0[0], 170);
        // Пустое место — фон main.bmp.
        assert_eq!(image.get_pixel(200, 100).0, [10, 0, 20, 255]);
    }

    #[test]
    fn cyrillic_titles_use_the_latin_skin_font() {
        assert_eq!(transliterate("Молчат Дома"), "molchat doma");
        assert_eq!(glyph('A'), (0, 0));
        assert_eq!(glyph('7'), (7, 1));
        assert_eq!(rows_for(55, (8, 16)), 12);
    }
}
