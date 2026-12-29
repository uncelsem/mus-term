//! Текст шрифтом DejaVu Sans Mono — тем же, что в приложении для компьютера.
//! Глифы растеризуются один раз и хранятся в кэше.

use ab_glyph::{point, Font as _, FontRef, PxScale, ScaleFont};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gfx::{Canvas, Color};

static REGULAR: &[u8] = include_bytes!("../../assets/app/DejaVuSansMono.ttf");
static BOLD: &[u8] = include_bytes!("../../assets/app/DejaVuSansMono-Bold.ttf");

struct Glyph {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    alpha: Vec<u8>,
}

pub struct Font {
    regular: FontRef<'static>,
    bold: FontRef<'static>,
    cache: BTreeMap<(u8, bool, char), Glyph>,
}

/// Размеры шрифта, которыми рисует интерфейс.
pub const NORMAL: u8 = 13;
pub const SMALL: u8 = 11;
pub const BIG: u8 = 15;

impl Default for Font {
    fn default() -> Self {
        Self::new()
    }
}

impl Font {
    pub fn new() -> Self {
        Font {
            regular: FontRef::try_from_slice(REGULAR).expect("шрифт"),
            bold: FontRef::try_from_slice(BOLD).expect("шрифт"),
            cache: BTreeMap::new(),
        }
    }

    /// Ширина одного символа (шрифт моноширинный).
    pub fn advance(&self, size: u8) -> f32 {
        let f = self.regular.as_scaled(PxScale::from(size as f32));
        f.h_advance(self.regular.glyph_id('M'))
    }

    pub fn ascent(&self, size: u8) -> f32 {
        self.regular.as_scaled(PxScale::from(size as f32)).ascent()
    }

    pub fn width(&self, text: &str, size: u8) -> f32 {
        text.chars().count() as f32 * self.advance(size)
    }

    fn glyph(&mut self, size: u8, bold: bool, ch: char) -> &Glyph {
        let font = if bold { &self.bold } else { &self.regular };
        self.cache.entry((size, bold, ch)).or_insert_with(|| {
            let scale = PxScale::from(size as f32);
            let scaled = font.as_scaled(scale);
            let mut id = font.glyph_id(ch);
            if id.0 == 0 {
                id = font.glyph_id('?');
            }
            let g = id.with_scale_and_position(scale, point(0.0, scaled.ascent()));
            match font.outline_glyph(g) {
                Some(outline) => {
                    let b = outline.px_bounds();
                    let w = b.width() as usize;
                    let h = b.height() as usize;
                    let mut alpha = alloc::vec![0u8; w * h];
                    outline.draw(|x, y, c| {
                        let i = y as usize * w + x as usize;
                        if i < alpha.len() {
                            // Чуть плотнее линейного покрытия: мелкий текст на тёмном фоне не «тает».
                            let c = libm::powf(c.clamp(0.0, 1.0), 0.8);
                            alpha[i] = (c * 255.0) as u8;
                        }
                    });
                    Glyph { x: b.min.x as i32, y: b.min.y as i32, w, h, alpha }
                }
                None => Glyph { x: 0, y: 0, w: 0, h: 0, alpha: Vec::new() },
            }
        })
    }

    /// Рисует строку от (x, y) — y это верх строки. Возвращает ширину.
    pub fn draw(&mut self, cv: &mut Canvas, x: f32, y: i32, text: &str, size: u8, bold: bool, color: Color) -> f32 {
        let adv = self.advance(size);
        let mut pen = x;
        for ch in text.chars() {
            if ch != ' ' {
                let gx = libm::roundf(pen) as i32;
                let g = self.glyph(size, bold, ch);
                for yy in 0..g.h {
                    for xx in 0..g.w {
                        let a = g.alpha[yy * g.w + xx];
                        if a != 0 {
                            cv.blend(gx + g.x + xx as i32, y + g.y + yy as i32, color, a as u32);
                        }
                    }
                }
            }
            pen += adv;
        }
        pen - x
    }

    /// Строка, обрезанная многоточием по ширине `max_w`.
    pub fn fit(&self, text: &str, size: u8, max_w: f32) -> String {
        let adv = self.advance(size);
        let max = (max_w / adv) as usize;
        let n = text.chars().count();
        if n <= max {
            return String::from(text);
        }
        if max == 0 {
            return String::new();
        }
        let mut s: String = text.chars().take(max - 1).collect();
        let trimmed = s.trim_end().len();
        s.truncate(trimmed);
        s.push('…');
        s
    }

    pub fn draw_fit(
        &mut self,
        cv: &mut Canvas,
        x: f32,
        y: i32,
        text: &str,
        size: u8,
        bold: bool,
        color: Color,
        max_w: f32,
    ) -> f32 {
        let s = self.fit(text, size, max_w);
        self.draw(cv, x, y, &s, size, bold, color)
    }
}
