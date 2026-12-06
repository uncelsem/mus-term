//! Рисование ячеек в пиксели окна: шрифт, псевдографика и цвета терминала.

use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use ratatui::buffer::Cell;
use ratatui::style::{Color, Modifier};
use std::collections::HashMap;
use std::path::PathBuf;
use unicode_width::UnicodeWidthStr;

static REGULAR: &[u8] = include_bytes!("../../assets/app/DejaVuSansMono.ttf");
static BOLD: &[u8] = include_bytes!("../../assets/app/DejaVuSansMono-Bold.ttf");

/// Цвета по умолчанию (фон и текст), когда интерфейс берёт цвета терминала.
pub const DEFAULT_BG: u32 = 0x1c1b22;
pub const DEFAULT_FG: u32 = 0xd8d6e0;

const PALETTE: [u32; 16] = [
    0x2e2c36, 0xe0516b, 0x7ec26a, 0xe0b45a, 0x5a8fe0, 0xb072d6, 0x4fc1c9, 0xc8c6d0, //
    0x5f5c6b, 0xff6f88, 0x9fe08a, 0xffd479, 0x7eaaff, 0xd19bff, 0x76e3ea, 0xf4f2fa,
];

/// Глиф: смещение от левого верхнего угла ячейки и прозрачность пикселей.
#[derive(Default)]
struct Glyph {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    alpha: Vec<u8>,
}

impl Glyph {
    fn blank(w: u32, h: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            w: w as usize,
            h: h as usize,
            alpha: vec![0; w as usize * h as usize],
        }
    }

    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, value: u8) {
        let (w, h) = (self.w as i32, self.h as i32);
        for y in y0.max(0)..y1.min(h) {
            for x in x0.max(0)..x1.min(w) {
                let pixel = &mut self.alpha[(y * w + x) as usize];
                *pixel = (*pixel).max(value);
            }
        }
    }
}

pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
}

pub struct Painter {
    fonts: [FontArc; 2],
    fallback: Fallback,
    scale: PxScale,
    pub cell: (u32, u32),
    baseline: f32,
    cache: HashMap<(char, bool), Glyph>,
}

impl Painter {
    /// `size` — высота строки текста в пикселях.
    pub fn new(size: f32) -> Self {
        let regular = FontArc::try_from_slice(REGULAR).expect("встроенный шрифт");
        let bold = FontArc::try_from_slice(BOLD).expect("встроенный шрифт");
        let mut painter = Self {
            fonts: [regular, bold],
            fallback: Fallback::default(),
            scale: PxScale::from(size),
            cell: (1, 1),
            baseline: 0.0,
            cache: HashMap::new(),
        };
        painter.set_size(size);
        painter
    }

    pub fn set_size(&mut self, size: f32) {
        let size = size.clamp(8.0, 96.0);
        self.scale = PxScale::from(size);
        let font = self.fonts[0].as_scaled(self.scale);
        let width = font.h_advance(font.glyph_id('M')).round().max(1.0);
        let height = (font.ascent() - font.descent() + font.line_gap())
            .ceil()
            .max(1.0);
        self.baseline = ((height - (font.ascent() - font.descent())) / 2.0 + font.ascent()).round();
        self.cell = (width as u32, height as u32);
        self.cache.clear();
    }

    /// Рисует строку `y` экрана из ячеек: сначала все фоны, потом символы, чтобы
    /// широкие символы и выступающие глифы не обрезались соседним фоном.
    pub fn paint_row(&mut self, canvas: &mut Canvas, y: u16, cells: &[Cell], margin: bool) {
        let (cw, ch) = (self.cell.0 as usize, self.cell.1 as usize);
        let top = usize::from(y) * ch;
        if top >= canvas.height {
            return;
        }
        let bottom = (top + ch).min(canvas.height);
        let colors: Vec<(u32, u32)> = cells.iter().map(colors).collect();
        for (x, &(_, bg)) in colors.iter().enumerate() {
            let left = x * cw;
            let right = if margin && x + 1 == cells.len() {
                canvas.width
            } else {
                (left + cw).min(canvas.width)
            };
            fill(canvas, left, top, right, bottom, bg);
        }
        for (x, cell) in cells.iter().enumerate() {
            let (fg, _) = colors[x];
            let modifier = cell.modifier;
            let symbol = cell.symbol();
            let left = (x * cw) as i32;
            if !modifier.contains(Modifier::HIDDEN)
                && let Some(c) = symbol.chars().next()
                && !c.is_whitespace()
            {
                let bold = modifier.contains(Modifier::BOLD);
                let wide = symbol.width() > 1;
                let glyph = self.glyph(c, bold, wide);
                blend_glyph(canvas, glyph, left, top as i32, bottom as i32, fg);
            }
            let thickness = (ch / 16).max(1);
            if modifier.contains(Modifier::UNDERLINED) {
                let line = top + (self.baseline as usize + thickness).min(ch - thickness);
                fill(canvas, x * cw, line, x * cw + cw, line + thickness, fg);
            }
            if modifier.contains(Modifier::CROSSED_OUT) {
                let line = top + ch / 2;
                fill(canvas, x * cw, line, x * cw + cw, line + thickness, fg);
            }
        }
    }

    fn glyph(&mut self, c: char, bold: bool, wide: bool) -> &Glyph {
        let key = (c, bold);
        if !self.cache.contains_key(&key) {
            let glyph = self
                .drawn(c)
                .unwrap_or_else(|| self.rasterize(c, bold, wide));
            self.cache.insert(key, glyph);
        }
        &self.cache[&key]
    }

    fn rasterize(&mut self, c: char, bold: bool, wide: bool) -> Glyph {
        let own = if bold { &self.fonts[1] } else { &self.fonts[0] };
        let font = if own.glyph_id(c).0 != 0 {
            own.clone()
        } else if self.fonts[0].glyph_id(c).0 != 0 {
            self.fonts[0].clone()
        } else if let Some(font) = self.fallback.find(c) {
            font
        } else {
            return self.missing(wide);
        };
        let id = font.glyph_id(c);
        let scaled = font.as_scaled(self.scale);
        // Символ из другого шрифта ставится по центру своих ячеек.
        let span = self.cell.0 as f32 * if wide { 2.0 } else { 1.0 };
        let advance = scaled.h_advance(id);
        let x = ((span - advance) / 2.0).max(0.0);
        let glyph = id.with_scale_and_position(self.scale, point(x, self.baseline));
        let Some(outline) = font.outline_glyph(glyph) else {
            return Glyph::default();
        };
        let bounds = outline.px_bounds();
        let w = bounds.width().max(0.0) as usize;
        let h = bounds.height().max(0.0) as usize;
        let mut alpha = vec![0u8; w * h];
        outline.draw(|gx, gy, coverage| {
            let index = gy as usize * w + gx as usize;
            if let Some(pixel) = alpha.get_mut(index) {
                *pixel = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        Glyph {
            x: bounds.min.x as i32,
            y: bounds.min.y as i32,
            w,
            h,
            alpha,
        }
    }

    /// Рамка на месте символа, которого нет ни в одном шрифте.
    fn missing(&self, wide: bool) -> Glyph {
        let (cw, ch) = self.cell;
        let w = if wide { cw * 2 } else { cw };
        let mut glyph = Glyph::blank(w, ch);
        let (w, h) = (w as i32, ch as i32);
        let (x0, y0, x1, y1) = (w / 6, h / 5, w - w / 6, h - h / 5);
        glyph.fill(x0, y0, x1, y0 + 1, 160);
        glyph.fill(x0, y1 - 1, x1, y1, 160);
        glyph.fill(x0, y0, x0 + 1, y1, 160);
        glyph.fill(x1 - 1, y0, x1, y1, 160);
        glyph
    }

    /// Псевдографика рисуется сама: блоки и линии стыкуются без щелей.
    fn drawn(&self, c: char) -> Option<Glyph> {
        let (cw, ch) = self.cell;
        let (w, h) = (cw as i32, ch as i32);
        let code = c as u32;
        let mut glyph = Glyph::blank(cw, ch);
        let lower = |n: i32| h - (h * n + 4) / 8;
        let left = |n: i32| (w * n + 4) / 8;
        match code {
            0x2580 => glyph.fill(0, 0, w, lower(4), 255),
            0x2581..=0x2588 => glyph.fill(0, lower(code as i32 - 0x2580), w, h, 255),
            0x2589..=0x258F => glyph.fill(0, 0, left(0x2590 - code as i32), h, 255),
            0x2590 => glyph.fill(left(4), 0, w, h, 255),
            0x2591 => glyph.fill(0, 0, w, h, 64),
            0x2592 => glyph.fill(0, 0, w, h, 128),
            0x2593 => glyph.fill(0, 0, w, h, 192),
            0x2594 => glyph.fill(0, 0, w, h - lower(1), 255),
            0x2595 => glyph.fill(left(7), 0, w, h, 255),
            0x2596..=0x259F => {
                // Четверти: верх-лево, верх-право, низ-лево, низ-право.
                let quads: [u8; 10] = [
                    0b0010, 0b0001, 0b1000, 0b1011, 0b1001, 0b1110, 0b1101, 0b0100, 0b0110, 0b0111,
                ];
                let q = quads[(code - 0x2596) as usize];
                let (mx, my) = (left(4), lower(4));
                if q & 0b1000 != 0 {
                    glyph.fill(0, 0, mx, my, 255);
                }
                if q & 0b0100 != 0 {
                    glyph.fill(mx, 0, w, my, 255);
                }
                if q & 0b0010 != 0 {
                    glyph.fill(0, my, mx, h, 255);
                }
                if q & 0b0001 != 0 {
                    glyph.fill(mx, my, w, h, 255);
                }
            }
            0x2800..=0x28FF => {
                let bits = code - 0x2800;
                let dot = (w / 4).max(1).min((h / 8).max(1) + 1);
                let positions = [
                    (0, 0),
                    (0, 1),
                    (0, 2),
                    (1, 0),
                    (1, 1),
                    (1, 2),
                    (0, 3),
                    (1, 3),
                ];
                for (bit, (col, row)) in positions.iter().enumerate() {
                    if bits & (1 << bit) != 0 {
                        let cx = w * (2 * col + 1) / 4;
                        let cy = h * (2 * row + 1) / 8;
                        glyph.fill(
                            cx - dot / 2,
                            cy - dot / 2,
                            cx - dot / 2 + dot,
                            cy - dot / 2 + dot,
                            255,
                        );
                    }
                }
            }
            0x256D..=0x2570 => self.arc(&mut glyph, code),
            _ => {
                let [up, right, down, leftw] = box_arms(c)?;
                let light = ((w as f32) / 8.0).round().max(1.0) as i32;
                let thick = |weight: u8| if weight == 2 { light * 2 } else { light };
                let (cx, cy) = (w / 2, h / 2);
                if up > 0 {
                    let t = thick(up);
                    glyph.fill(
                        cx - t / 2,
                        0,
                        cx - t / 2 + t,
                        cy + light.max(t) / 2 + 1,
                        255,
                    );
                }
                if down > 0 {
                    let t = thick(down);
                    glyph.fill(cx - t / 2, cy - light.max(t) / 2, cx - t / 2 + t, h, 255);
                }
                if leftw > 0 {
                    let t = thick(leftw);
                    glyph.fill(
                        0,
                        cy - t / 2,
                        cx + light.max(t) / 2 + 1,
                        cy - t / 2 + t,
                        255,
                    );
                }
                if right > 0 {
                    let t = thick(right);
                    glyph.fill(cx - light.max(t) / 2, cy - t / 2, w, cy - t / 2 + t, 255);
                }
            }
        }
        Some(glyph)
    }

    /// Скруглённые углы ╭ ╮ ╯ ╰: четверть окружности и прямые до краёв ячейки.
    fn arc(&self, glyph: &mut Glyph, code: u32) {
        let (w, h) = (glyph.w as i32, glyph.h as i32);
        let t = ((w as f32) / 8.0).round().max(1.0);
        let (cx, cy) = (w / 2, h / 2);
        let r = (w / 2).min(h / 2).max(1);
        // Направление к краям: (вправо?, вниз?).
        let (to_right, to_down) = match code {
            0x256D => (true, true),
            0x256E => (false, true),
            0x256F => (false, false),
            _ => (true, false),
        };
        let center_x = if to_right { cx + r } else { cx - r };
        let center_y = if to_down { cy + r } else { cy - r };
        let half = (t as i32) / 2;
        // Прямые участки от конца дуги до краёв.
        if to_down {
            glyph.fill(cx - half, center_y, cx - half + t as i32, h, 255);
        } else {
            glyph.fill(cx - half, 0, cx - half + t as i32, center_y + 1, 255);
        }
        if to_right {
            glyph.fill(center_x, cy - half, w, cy - half + t as i32, 255);
        } else {
            glyph.fill(0, cy - half, center_x + 1, cy - half + t as i32, 255);
        }
        let line_x = (cx - half) as f32 + t / 2.0;
        let line_y = (cy - half) as f32 + t / 2.0;
        let radius_x = (center_x as f32 - line_x).abs();
        let radius_y = (center_y as f32 - line_y).abs();
        let radius = (radius_x + radius_y) / 2.0;
        for y in 0..h {
            for x in 0..w {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let inside_x = if to_right {
                    px <= center_x as f32
                } else {
                    px >= center_x as f32
                };
                let inside_y = if to_down {
                    py <= center_y as f32
                } else {
                    py >= center_y as f32
                };
                if !(inside_x && inside_y) {
                    continue;
                }
                let dist = ((px - center_x as f32).powi(2) + (py - center_y as f32).powi(2)).sqrt();
                let coverage = (t / 2.0 + 0.5 - (dist - radius).abs()).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    let pixel = &mut glyph.alpha[(y * w + x) as usize];
                    *pixel = (*pixel).max((coverage * 255.0) as u8);
                }
            }
        }
    }
}

/// Линии рамок: вверх, вправо, вниз, влево (1 — тонкая, 2 — толстая).
fn box_arms(c: char) -> Option<[u8; 4]> {
    Some(match c {
        '─' => [0, 1, 0, 1],
        '│' => [1, 0, 1, 0],
        '┌' => [0, 1, 1, 0],
        '┐' => [0, 0, 1, 1],
        '└' => [1, 1, 0, 0],
        '┘' => [1, 0, 0, 1],
        '├' => [1, 1, 1, 0],
        '┤' => [1, 0, 1, 1],
        '┬' => [0, 1, 1, 1],
        '┴' => [1, 1, 0, 1],
        '┼' => [1, 1, 1, 1],
        '╴' => [0, 0, 0, 1],
        '╵' => [1, 0, 0, 0],
        '╶' => [0, 1, 0, 0],
        '╷' => [0, 0, 1, 0],
        '━' => [0, 2, 0, 2],
        '┃' => [2, 0, 2, 0],
        '┏' => [0, 2, 2, 0],
        '┓' => [0, 0, 2, 2],
        '┗' => [2, 2, 0, 0],
        '┛' => [2, 0, 0, 2],
        '┣' => [2, 2, 2, 0],
        '┫' => [2, 0, 2, 2],
        '┳' => [0, 2, 2, 2],
        '┻' => [2, 2, 0, 2],
        '╋' => [2, 2, 2, 2],
        '╸' => [0, 0, 0, 2],
        '╹' => [2, 0, 0, 0],
        '╺' => [0, 2, 0, 0],
        '╻' => [0, 0, 2, 0],
        _ => return None,
    })
}

fn rgb(color: Color, default: u32) -> u32 {
    match color {
        Color::Reset => default,
        Color::Black => PALETTE[0],
        Color::Red => PALETTE[1],
        Color::Green => PALETTE[2],
        Color::Yellow => PALETTE[3],
        Color::Blue => PALETTE[4],
        Color::Magenta => PALETTE[5],
        Color::Cyan => PALETTE[6],
        Color::Gray => PALETTE[7],
        Color::DarkGray => PALETTE[8],
        Color::LightRed => PALETTE[9],
        Color::LightGreen => PALETTE[10],
        Color::LightYellow => PALETTE[11],
        Color::LightBlue => PALETTE[12],
        Color::LightMagenta => PALETTE[13],
        Color::LightCyan => PALETTE[14],
        Color::White => PALETTE[15],
        Color::Rgb(r, g, b) => (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        Color::Indexed(i) => indexed(i),
    }
}

fn indexed(i: u8) -> u32 {
    match i {
        0..=15 => PALETTE[usize::from(i)],
        16..=231 => {
            let i = u32::from(i - 16);
            let level = |v: u32| if v == 0 { 0 } else { 55 + v * 40 };
            (level(i / 36) << 16) | (level(i / 6 % 6) << 8) | level(i % 6)
        }
        _ => {
            let v = 8 + 10 * u32::from(i - 232);
            (v << 16) | (v << 8) | v
        }
    }
}

fn mix(a: u32, b: u32, t: u32) -> u32 {
    let channel = |shift: u32| {
        let x = (a >> shift) & 0xff;
        let y = (b >> shift) & 0xff;
        ((x * t + y * (255 - t)) / 255) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// Цвета ячейки (текст, фон) с учётом инверсии и приглушения.
fn colors(cell: &Cell) -> (u32, u32) {
    let mut fg = rgb(cell.fg, DEFAULT_FG);
    let mut bg = rgb(cell.bg, DEFAULT_BG);
    if cell.modifier.contains(Modifier::REVERSED) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cell.modifier.contains(Modifier::DIM) {
        fg = mix(fg, bg, 150);
    }
    (fg, bg)
}

pub fn fill(canvas: &mut Canvas, x0: usize, y0: usize, x1: usize, y1: usize, color: u32) {
    let x1 = x1.min(canvas.width);
    let y1 = y1.min(canvas.height);
    if x0 >= x1 {
        return;
    }
    for y in y0..y1 {
        let row = y * canvas.width;
        canvas.pixels[row + x0..row + x1].fill(color);
    }
}

fn blend_glyph(canvas: &mut Canvas, glyph: &Glyph, left: i32, top: i32, bottom: i32, color: u32) {
    for gy in 0..glyph.h {
        let y = top + glyph.y + gy as i32;
        if y < top || y >= bottom || y < 0 || y as usize >= canvas.height {
            continue;
        }
        let row = y as usize * canvas.width;
        for gx in 0..glyph.w {
            let a = u32::from(glyph.alpha[gy * glyph.w + gx]);
            if a == 0 {
                continue;
            }
            let x = left + glyph.x + gx as i32;
            if x < 0 || x as usize >= canvas.width {
                continue;
            }
            let pixel = &mut canvas.pixels[row + x as usize];
            *pixel = if a == 255 {
                color
            } else {
                mix(color, *pixel, a)
            };
        }
    }
}

/// Шрифты системы для символов, которых нет во встроенном (иероглифы, редкие значки).
#[derive(Default)]
struct Fallback {
    candidates: Option<Vec<PathBuf>>,
    loaded: Vec<FontArc>,
    next: usize,
}

impl Fallback {
    fn find(&mut self, c: char) -> Option<FontArc> {
        if let Some(font) = self.loaded.iter().find(|font| font.glyph_id(c).0 != 0) {
            return Some(font.clone());
        }
        let candidates = self.candidates.get_or_insert_with(system_fonts);
        while self.next < candidates.len() {
            let path = &candidates[self.next];
            self.next += 1;
            let Ok(data) = std::fs::read(path) else {
                continue;
            };
            let Ok(font) = ab_glyph::FontVec::try_from_vec_and_index(data, 0) else {
                continue;
            };
            let font = FontArc::new(font);
            self.loaded.push(font.clone());
            if font.glyph_id(c).0 != 0 {
                return Some(font);
            }
        }
        None
    }
}

fn system_fonts() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if cfg!(windows) {
        let dir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"))
            .join("Fonts");
        for name in [
            "seguisym.ttf",
            "msyh.ttc",
            "YuGothM.ttc",
            "meiryo.ttc",
            "msgothic.ttc",
            "malgun.ttf",
            "Nirmala.ttf",
            "seguiemj.ttf",
            "arialuni.ttf",
        ] {
            found.push(dir.join(name));
        }
    } else if cfg!(target_os = "macos") {
        for path in [
            "/System/Library/Fonts/Apple Symbols.ttf",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/Library/Fonts/Arial Unicode.ttf",
        ] {
            found.push(PathBuf::from(path));
        }
    } else {
        let mut dirs = vec![
            PathBuf::from("/usr/share/fonts"),
            PathBuf::from("/usr/local/share/fonts"),
        ];
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join(".local/share/fonts"));
            dirs.push(home.join(".fonts"));
        }
        let mut files = Vec::new();
        for dir in dirs {
            collect_fonts(&dir, 4, &mut files);
        }
        // Сначала шрифты с иероглифами и значками, остальные потом.
        let wanted = [
            "NotoSansCJK",
            "NotoSansMonoCJK",
            "SourceHanSans",
            "DroidSansFallback",
            "wqy",
            "NotoSansSymbols",
            "Symbola",
            "DejaVuSans.ttf",
            "unifont",
        ];
        for key in wanted {
            for file in &files {
                let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.contains(key) && !found.contains(file) {
                    found.push(file.clone());
                }
            }
        }
    }
    found.retain(|path| path.is_file());
    found
}

fn collect_fonts(dir: &std::path::Path, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect_fonts(&path, depth - 1, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"))
        {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_has_sensible_proportions() {
        let painter = Painter::new(18.0);
        let (w, h) = painter.cell;
        assert!((8..=13).contains(&w), "{w}");
        assert!((17..=24).contains(&h), "{h}");
    }

    #[test]
    fn half_blocks_split_the_cell_without_gaps() {
        let painter = Painter::new(19.0);
        let upper = painter.drawn('▀').unwrap();
        let lower = painter.drawn('▄').unwrap();
        for (a, b) in upper.alpha.iter().zip(&lower.alpha) {
            assert_eq!(u32::from(*a) + u32::from(*b), 255);
        }
    }

    #[test]
    fn text_is_painted_in_the_foreground_color() {
        let mut painter = Painter::new(18.0);
        let (cw, ch) = painter.cell;
        let mut pixels = vec![0u32; (cw * 4 * ch) as usize];
        let mut canvas = Canvas {
            pixels: &mut pixels,
            width: (cw * 4) as usize,
            height: ch as usize,
        };
        let mut cells = vec![Cell::EMPTY; 4];
        cells[1]
            .set_symbol("Ж")
            .set_fg(Color::Rgb(255, 0, 0))
            .set_bg(Color::Rgb(0, 0, 255));
        painter.paint_row(&mut canvas, 0, &cells, false);
        assert!(pixels.contains(&0xff0000));
        assert!(pixels.contains(&0x0000ff));
        assert!(pixels.contains(&DEFAULT_BG));
    }
}
