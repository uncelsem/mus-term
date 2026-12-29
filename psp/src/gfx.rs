//! Рисование в кадре 480×272: прямоугольники, картинки, значки кнопок PSP.

use alloc::vec::Vec;

/// Цвет в порядке байтов кадра PSP (A, B, G, R от старшего к младшему).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    pub const fn rgb(rgb: u32) -> Color {
        let r = (rgb >> 16) & 0xFF;
        let g = (rgb >> 8) & 0xFF;
        let b = rgb & 0xFF;
        Color(0xFF00_0000 | (b << 16) | (g << 8) | r)
    }
    pub const fn r(self) -> u32 {
        self.0 & 0xFF
    }
    pub const fn g(self) -> u32 {
        (self.0 >> 8) & 0xFF
    }
    pub const fn b(self) -> u32 {
        (self.0 >> 16) & 0xFF
    }
    /// Смесь двух цветов, `t` от 0 до 255.
    pub fn mix(self, other: Color, t: u32) -> Color {
        let m = |a: u32, b: u32| (a * (255 - t) + b * t) / 255;
        Color(0xFF00_0000 | (m(self.b(), other.b()) << 16) | (m(self.g(), other.g()) << 8) | m(self.r(), other.r()))
    }
}

pub const WIDTH: usize = 480;
pub const HEIGHT: usize = 272;

pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub stride: usize,
    /// Область, за пределы которой рисовать нельзя.
    pub clip: (i32, i32, i32, i32),
}

/// Картинка RGB для обложек.
#[derive(Clone)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], stride: usize) -> Self {
        Canvas { pixels, stride, clip: (0, 0, WIDTH as i32, HEIGHT as i32) }
    }

    pub fn set_clip(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.clip = (x.max(0), y.max(0), (x + w).min(WIDTH as i32), (y + h).min(HEIGHT as i32));
    }

    pub fn reset_clip(&mut self) {
        self.clip = (0, 0, WIDTH as i32, HEIGHT as i32);
    }

    pub fn clear(&mut self, c: Color) {
        for y in 0..HEIGHT {
            self.pixels[y * self.stride..y * self.stride + WIDTH].fill(c.0);
        }
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        let x0 = x.max(cx0);
        let y0 = y.max(cy0);
        let x1 = (x + w).min(cx1);
        let y1 = (y + h).min(cy1);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = yy as usize * self.stride;
            self.pixels[row + x0 as usize..row + x1 as usize].fill(c.0);
        }
    }

    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, c: Color, alpha: u32) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        if x < cx0 || y < cy0 || x >= cx1 || y >= cy1 || alpha == 0 {
            return;
        }
        let i = y as usize * self.stride + x as usize;
        if alpha >= 255 {
            self.pixels[i] = c.0;
        } else {
            self.pixels[i] = Color(self.pixels[i]).mix(c, alpha).0;
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color) {
        self.fill(x, y, w, 1, c);
        self.fill(x, y + h - 1, w, 1, c);
        self.fill(x, y, 1, h, c);
        self.fill(x + w - 1, y, 1, h, c);
    }

    pub fn image(&mut self, img: &Image, x: i32, y: i32) {
        for yy in 0..img.h {
            for xx in 0..img.w {
                self.blend(x + xx as i32, y + yy as i32, Color(img.px[yy * img.w + xx]), 255);
            }
        }
    }

    /// Закрашенный круг со сглаживанием.
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        let x0 = (cx - r - 1.0) as i32;
        let y0 = (cy - r - 1.0) as i32;
        for y in y0..=(cy + r + 1.0) as i32 {
            for x in x0..=(cx + r + 1.0) as i32 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = libm::sqrtf(dx * dx + dy * dy);
                let a = (r + 0.5 - d).clamp(0.0, 1.0);
                self.blend(x, y, c, (a * 255.0) as u32);
            }
        }
    }

    /// Кольцо толщиной `t`.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, t: f32, c: Color) {
        let x0 = (cx - r - 1.0) as i32;
        let y0 = (cy - r - 1.0) as i32;
        for y in y0..=(cy + r + 1.0) as i32 {
            for x in x0..=(cx + r + 1.0) as i32 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = libm::sqrtf(dx * dx + dy * dy);
                let a = (t / 2.0 + 0.5 - (d - (r - t / 2.0)).abs()).clamp(0.0, 1.0);
                self.blend(x, y, c, (a * 255.0) as u32);
            }
        }
    }

    /// Отрезок толщиной `t` со сглаживанием.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, t: f32, c: Color) {
        let (minx, maxx) = (x0.min(x1) - t, x0.max(x1) + t);
        let (miny, maxy) = (y0.min(y1) - t, y0.max(y1) + t);
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len2 = (dx * dx + dy * dy).max(0.0001);
        for y in miny as i32..=maxy as i32 {
            for x in minx as i32..=maxx as i32 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let k = (((px - x0) * dx + (py - y0) * dy) / len2).clamp(0.0, 1.0);
                let ex = px - (x0 + k * dx);
                let ey = py - (y0 + k * dy);
                let d = libm::sqrtf(ex * ex + ey * ey);
                let a = (t / 2.0 + 0.5 - d).clamp(0.0, 1.0);
                if a > 0.0 {
                    self.blend(x, y, c, (a * 255.0) as u32);
                }
            }
        }
    }
}

/// Кнопки PSP для подсказок, в фирменных цветах.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Cross,
    Circle,
    Square,
    Triangle,
}

/// Рисует значок кнопки в квадрате `size` с левым верхним углом (x, y).
pub fn button_icon(cv: &mut Canvas, b: Button, x: i32, y: i32, size: i32) {
    let s = size as f32;
    let cx = x as f32 + s / 2.0;
    let cy = y as f32 + s / 2.0;
    let r = s * 0.36;
    let t = (s / 8.0).max(1.4);
    match b {
        Button::Cross => {
            let c = Color::rgb(0x7aa7ff);
            cv.line(cx - r, cy - r, cx + r, cy + r, t, c);
            cv.line(cx - r, cy + r, cx + r, cy - r, t, c);
        }
        Button::Circle => cv.ring(cx, cy, r + t / 2.0, t, Color::rgb(0xff6b6b)),
        Button::Square => {
            let c = Color::rgb(0xff8fd0);
            let (a, b2) = (cx - r, cx + r);
            let (u, d) = (cy - r, cy + r);
            cv.line(a, u, b2, u, t, c);
            cv.line(b2, u, b2, d, t, c);
            cv.line(b2, d, a, d, t, c);
            cv.line(a, d, a, u, t, c);
        }
        Button::Triangle => {
            let c = Color::rgb(0x5fd6a4);
            let top = (cx, cy - r * 1.05);
            let left = (cx - r * 1.1, cy + r * 0.8);
            let right = (cx + r * 1.1, cy + r * 0.8);
            cv.line(top.0, top.1, left.0, left.1, t, c);
            cv.line(left.0, left.1, right.0, right.1, t, c);
            cv.line(right.0, right.1, top.0, top.1, t, c);
        }
    }
}
