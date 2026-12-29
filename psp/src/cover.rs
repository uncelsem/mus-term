//! Обложки: JPEG и PNG из тегов или из файла cover.jpg рядом с музыкой.

use alloc::vec::Vec;

use crate::gfx::{Color, Image};
use zune_core::bit_depth::BitDepth;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;

/// Картинки больше этого PSP разжимает слишком долго.
pub const MAX_BYTES: usize = 3 * 1024 * 1024;
const MAX_SIDE: usize = 3000;

/// Разжимает картинку и уменьшает до квадрата `size`×`size` (обрезая края).
pub fn decode(data: &[u8], size: usize) -> Option<Image> {
    if data.len() > MAX_BYTES || data.len() < 8 {
        return None;
    }
    let (w, h, rgb) = if data[0] == 0xFF && data[1] == 0xD8 {
        let opts = DecoderOptions::default()
            .jpeg_set_out_colorspace(ColorSpace::RGB)
            .set_max_width(MAX_SIDE)
            .set_max_height(MAX_SIDE);
        let mut dec = zune_jpeg::JpegDecoder::new_with_options(data, opts);
        let px = dec.decode().ok()?;
        let (w, h) = dec.dimensions()?;
        (w, h, px)
    } else if &data[1..4] == b"PNG" {
        let opts =
            DecoderOptions::default().png_set_strip_to_8bit(true).set_max_width(MAX_SIDE).set_max_height(MAX_SIDE);
        let mut dec = zune_png::PngDecoder::new_with_options(data, opts);
        let px = dec.decode_raw().ok()?;
        let (w, h) = dec.get_dimensions()?;
        if dec.get_depth()? != BitDepth::Eight {
            return None;
        }
        let cs = dec.get_colorspace()?;
        let n = cs.num_components();
        let rgb: Vec<u8> = match n {
            3 => px,
            4 => px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect(),
            1 => px.iter().flat_map(|&v| [v, v, v]).collect(),
            2 => px.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0]]).collect(),
            _ => return None,
        };
        (w, h, rgb)
    } else {
        return None;
    };
    if w == 0 || h == 0 || rgb.len() < w * h * 3 {
        return None;
    }
    Some(scale_square(&rgb, w, h, size))
}

/// Усреднение по площади: обложка 1000×1000 становится 128×128 без «лесенки».
pub fn scale_square(rgb: &[u8], w: usize, h: usize, size: usize) -> Image {
    let side = w.min(h);
    let ox = (w - side) / 2;
    let oy = (h - side) / 2;
    let mut px = Vec::with_capacity(size * size);
    for ty in 0..size {
        let y0 = oy + ty * side / size;
        let y1 = (oy + (ty + 1) * side / size).max(y0 + 1);
        for tx in 0..size {
            let x0 = ox + tx * side / size;
            let x1 = (ox + (tx + 1) * side / size).max(x0 + 1);
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            // На больших картинках берём не каждый пиксель: быстрее и почти незаметно.
            let step = ((x1 - x0) / 4).max(1);
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let i = (y * w + x) * 3;
                    r += rgb[i] as u32;
                    g += rgb[i + 1] as u32;
                    b += rgb[i + 2] as u32;
                    n += 1;
                    x += step;
                }
                y += step;
            }
            px.push(Color::rgb(((r / n) << 16) | ((g / n) << 8) | (b / n)).0);
        }
    }
    Image { w: size, h: size, px }
}

fn hash(text: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for c in text.chars() {
        h = (h ^ c as u32).wrapping_mul(16777619);
    }
    h
}

fn hsl(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h % 360.0) / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    (r + m, g + m, b + m)
}

/// Обложка без картинки: вихрь цветов по названию альбома, как в браузерной версии.
pub fn swirl(seed_text: &str, size: usize) -> Image {
    let seed = hash(seed_text);
    let hue = (seed % 360) as f32;
    let hue2 = (hue + 120.0 + ((seed >> 9) % 90) as f32) % 360.0;
    let rot = (seed % 628) as f32 / 100.0;
    let a = hsl(hue, 0.70, 0.55);
    let b = hsl(hue2, 0.75, 0.45);
    let mut px = Vec::with_capacity(size * size);
    let c = size as f32 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - c;
            let dy = y as f32 + 0.5 - c;
            let ang = libm::atan2f(dy, dx) - rot;
            let t = (libm::cosf(ang) + 1.0) / 2.0;
            let mut col = [a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t];
            let d = libm::sqrtf(dx * dx + dy * dy) / (size as f32 * 0.7);
            let light = 0.25 * (1.0 - d) - 0.35 * d;
            for v in col.iter_mut() {
                *v = if light > 0.0 { *v + (1.0 - *v) * light } else { *v * (1.0 + light) };
            }
            let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32;
            px.push(Color::rgb((to(col[0]) << 16) | (to(col[1]) << 8) | to(col[2])).0);
        }
    }
    Image { w: size, h: size, px }
}
