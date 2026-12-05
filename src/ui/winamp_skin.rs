//! Классические скины Winamp (`.wsz`) из папки скинов. Скин — zip-архив с
//! картинками BMP и текстовыми файлами. Берётся палитра: цвета списка из
//! `pledit.txt`, цвета визуализатора из `viscolor.txt` и главные цвета картинки
//! `main.bmp`. Саму картинку на фон не ставим: в ней нарисованы кнопки и ползунки
//! Winamp, а растянутая на весь терминал она мешает читать. Все цвета проверяются
//! на контраст, чтобы текст читался.

use crate::core::art::Rgb;
use crate::ui::theme::{self, Skin};
use ratatui::style::Color;
use std::path::Path;

/// Не распаковываем ничего больше: скины весят сотни килобайт.
const MAX_ENTRY: usize = 16 * 1024 * 1024;

/// Файлы архива: имя в нижнем регистре без папок и содержимое.
pub(crate) fn unzip(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let u16_at = |at: usize| {
        data.get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let u32_at = |at: usize| {
        data.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    // Конец центрального каталога ищем с конца (после него бывает комментарий).
    let Some(end) = (0..data.len().saturating_sub(21))
        .rev()
        .take(65_557)
        .find(|&at| u32_at(at) == Some(0x0605_4b50))
    else {
        return Vec::new();
    };
    let (Some(count), Some(offset)) = (u16_at(end + 10), u32_at(end + 16)) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    let mut at = offset as usize;
    for _ in 0..count {
        if u32_at(at) != Some(0x0201_4b50) {
            break;
        }
        let (
            Some(method),
            Some(size),
            Some(name_len),
            Some(extra_len),
            Some(comment_len),
            Some(local),
        ) = (
            u16_at(at + 10),
            u32_at(at + 20),
            u16_at(at + 28),
            u16_at(at + 30),
            u16_at(at + 32),
            u32_at(at + 42),
        )
        else {
            break;
        };
        let name = data
            .get(at + 46..at + 46 + usize::from(name_len))
            .map(|n| String::from_utf8_lossy(n).to_lowercase())
            .unwrap_or_default();
        at += 46 + usize::from(name_len) + usize::from(extra_len) + usize::from(comment_len);
        let local = local as usize;
        let (Some(local_name), Some(local_extra)) = (u16_at(local + 26), u16_at(local + 28)) else {
            continue;
        };
        let start = local + 30 + usize::from(local_name) + usize::from(local_extra);
        let Some(packed) = data.get(start..start + size as usize) else {
            continue;
        };
        let content = match method {
            0 => Some(packed.to_vec()),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, MAX_ENTRY).ok(),
            _ => None,
        };
        let short = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_owned();
        if let Some(content) = content
            && !short.is_empty()
        {
            files.push((short, content));
        }
    }
    files
}

/// Цвет `#rrggbb` (или `rrggbb`) из файла скина.
pub(crate) fn hex(raw: &str) -> Option<Color> {
    let hex = raw.trim().trim_start_matches('#');
    let value = u32::from_str_radix(hex.get(..6)?, 16).ok()?;
    Some(Color::Rgb(
        (value >> 16) as u8,
        (value >> 8) as u8,
        value as u8,
    ))
}

/// Строки `r,g,b` из `viscolor.txt` (после чисел бывает комментарий).
pub(crate) fn vis_colors(text: &str) -> Vec<Color> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|p| !p.is_empty())
                .take(3)
                .map(|p| p.parse::<u8>().ok());
            Some(Color::Rgb(parts.next()??, parts.next()??, parts.next()??))
        })
        .collect()
}

fn mix_rgb(a: Rgb, b: Rgb, part_of_a: u16) -> Rgb {
    let m =
        |x: u8, y: u8| ((u16::from(x) * part_of_a + u16::from(y) * (100 - part_of_a)) / 100) as u8;
    Rgb::new(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b))
}

/// Главные цвета картинки: самый тёмный, самый яркий и самый светлый из частых.
#[derive(Clone, Copy, Debug)]
struct Palette {
    dark: Rgb,
    accent: Rgb,
    light: Rgb,
}

impl Palette {
    fn of(image: &image::RgbaImage) -> Self {
        // Цвета собираются в корзины по 16 оттенков на канал.
        let mut buckets: std::collections::HashMap<(u8, u8, u8), (u64, u64, u64, u64)> =
            std::collections::HashMap::new();
        for pixel in image.pixels() {
            let [r, g, b, _] = pixel.0;
            let entry = buckets.entry((r >> 4, g >> 4, b >> 4)).or_default();
            entry.0 += 1;
            entry.1 += u64::from(r);
            entry.2 += u64::from(g);
            entry.3 += u64::from(b);
        }
        let total = (image.width() * image.height()).max(1) as u64;
        let colors: Vec<(u64, Rgb)> = buckets
            .values()
            .map(|&(n, r, g, b)| (n, Rgb::new((r / n) as u8, (g / n) as u8, (b / n) as u8)))
            .collect();
        let frequent = |share: u64| {
            colors
                .iter()
                .filter(move |(n, _)| n * 1000 >= total * share)
        };
        let saturation = |c: Rgb| {
            let max = c.r.max(c.g).max(c.b);
            let min = c.r.min(c.g).min(c.b);
            f32::from(max - min) / f32::from(max.max(1))
        };
        let by = |items: Vec<&(u64, Rgb)>, key: &dyn Fn(&(u64, Rgb)) -> f32| {
            items
                .into_iter()
                .max_by(|a, b| key(a).total_cmp(&key(b)))
                .map(|(_, c)| *c)
        };
        let dark = by(frequent(20).collect(), &|(_, c)| -theme::luminance(*c))
            .unwrap_or(Rgb::new(12, 12, 16));
        let light = by(frequent(5).collect(), &|(_, c)| theme::luminance(*c))
            .unwrap_or(Rgb::new(230, 230, 230));
        let accent = by(
            frequent(5)
                .filter(|(_, c)| (0.05..0.75).contains(&theme::luminance(*c)))
                .collect(),
            &|(n, c)| saturation(*c) * (*n as f32).sqrt(),
        )
        .unwrap_or(light);
        Self {
            dark,
            accent,
            light,
        }
    }
}

/// Скин из архива Winamp; `None`, если в архиве нет ничего, что можно взять.
pub fn import(path: &Path) -> Option<Skin> {
    let data = std::fs::read(path).ok()?;
    let files = unzip(&data);
    let file = |name: &str| {
        files
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, c)| c.as_slice())
    };
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let mut skin = Skin::terminal();
    skin.name = format!("Winamp: {stem}");

    // Цвета, как их задал автор скина.
    let pledit = |key: &str| -> Option<Color> {
        let text = String::from_utf8_lossy(file("pledit.txt")?).into_owned();
        text.lines().find_map(|line| {
            let (k, v) = line.split_once('=')?;
            k.trim().eq_ignore_ascii_case(key).then(|| hex(v)).flatten()
        })
    };
    let normal = pledit("Normal");
    let current = pledit("Current");
    let normal_bg = pledit("NormalBG");
    let selected_bg = pledit("SelectedBG");
    // Палитра картинки главного окна: тёмный фон, яркий акцент, светлый текст.
    let palette = file("main.bmp")
        .and_then(|bitmap| {
            image::load_from_memory_with_format(bitmap, image::ImageFormat::Bmp).ok()
        })
        .map(|image| Palette::of(&image.into_rgba8()));
    let vis = file("viscolor.txt")
        .map(|text| vis_colors(&String::from_utf8_lossy(text)))
        .filter(|colors| colors.len() >= 18);
    if normal.is_none() && palette.is_none() && vis.is_none() {
        return None;
    }

    let rgb = |color: Option<Color>| color.and_then(theme::rgb_of);
    let background = rgb(normal_bg)
        .or(palette.map(|p| p.dark))
        .unwrap_or(Rgb::new(12, 12, 16));
    let accent_raw = rgb(current)
        .or(palette.map(|p| p.accent))
        .or(rgb(normal))
        .unwrap_or(Rgb::new(79, 209, 197));
    // Панели чуть светлее окна и в тон акцента — как рамки окон Winamp.
    let panel = mix_rgb(accent_raw, background, 14);
    let text = theme::readable_on(
        rgb(normal)
            .or(palette.map(|p| p.light))
            .unwrap_or(Rgb::new(230, 230, 230)),
        panel,
        7.0,
    );
    let accent = theme::readable_on(accent_raw, panel, 4.5);
    let muted = theme::readable_on(mix_rgb(text, panel, 72), panel, 4.5);
    let dim = theme::readable_on(mix_rgb(text, panel, 45), panel, 2.6);
    let line = theme::readable_on(mix_rgb(accent, panel, 40), panel, 1.8);
    // Выделение: цвет скина, но текст на нём обязан читаться.
    let selection = theme::readable_on(
        rgb(selected_bg).unwrap_or(mix_rgb(accent_raw, background, 35)),
        text,
        4.5,
    );
    let c = |v: Rgb| Color::Rgb(v.r, v.g, v.b);
    skin.background = Some(c(background));
    skin.text = c(text);
    skin.muted = c(muted);
    skin.dim = c(dim);
    skin.line = c(line);
    skin.selection = c(selection);
    skin.placeholder = c(mix_rgb(accent_raw, background, 25));
    skin.accent = c(accent);
    skin.accent_alt = c(accent);
    skin.accent_ytm = c(accent);
    skin.accent_sc = c(accent);
    skin.warning = c(theme::readable_on(
        palette.map_or(accent, |p| p.light),
        panel,
        4.5,
    ));
    skin.heart = c(accent);
    skin.layout.frame = theme::WindowFrame::Rounded;
    // Окна плейлиста и обложки — в цветах списка Winamp (pledit.txt), как в
    // настоящем Winamp: фон NormalBG, текст Normal, текущий трек Current.
    let list_bg = rgb(normal_bg).unwrap_or(background);
    let list_text = theme::readable_on(rgb(normal).unwrap_or(text), list_bg, 4.5);
    let list_accent = theme::readable_on(rgb(current).unwrap_or(accent_raw), list_bg, 4.5);
    for which in [theme::Panel::Player, theme::Panel::List] {
        let colors = &mut skin.look.panels[which.index()];
        colors.background = Some(c(list_bg));
        colors.text = Some(c(list_text));
        colors.accent = Some(c(list_accent));
    }
    // Окно плеера собирается из картинок самого скина (см. winamp_player).
    skin.look.winamp = path
        .strip_prefix(theme::skins_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string_lossy().into_owned());
    if let Some(colors) = vis {
        // 2–17 — столбики сверху вниз, 23 — пики.
        skin.look.visualizer = [Some(colors[17]), Some(colors[2]), colors.get(23).copied()];
    }
    Some(skin)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Архив из несжатых файлов, как его пишет любой zip.
    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, content) in files {
            let offset = out.len() as u32;
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend((content.len() as u32).to_le_bytes());
            out.extend((content.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            out.extend(*content);
            central.extend(0x0201_4b50u32.to_le_bytes());
            central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend((content.len() as u32).to_le_bytes());
            central.extend((content.len() as u32).to_le_bytes());
            central.extend((name.len() as u16).to_le_bytes());
            central.extend([0; 12]);
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        let size = central.len() as u32;
        out.extend(central);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0, 0, 0, 0]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn winamp_colors_become_a_skin() {
        let pledit = b"[Text]\r\nNormal=#00FF00\r\nCurrent=#FFFFFF\r\nNormalBG=#000000\r\nSelectedBG=#0000C6\r\n";
        let mut viscolor = String::new();
        for i in 0..24u8 {
            viscolor.push_str(&format!("{i},{},{} // color {i}\n", i * 2, i * 3));
        }
        let zip = stored_zip(&[
            ("MySkin/PLEDIT.TXT", pledit),
            ("MySkin/viscolor.txt", viscolor.as_bytes()),
        ]);
        let files = unzip(&zip);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].0, "pledit.txt");

        let dir = std::env::temp_dir().join(format!("mus-term-wsz-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Green.wsz");
        std::fs::write(&path, zip).unwrap();
        let skin = import(&path).unwrap();
        assert_eq!(skin.name, "Winamp: Green");
        assert_eq!(skin.text, Color::Rgb(0, 255, 0));
        assert_eq!(skin.accent, Color::Rgb(255, 255, 255));
        assert_eq!(skin.selection, Color::Rgb(0, 0, 0xc6));
        assert_eq!(skin.look.visualizer[0], Some(Color::Rgb(17, 34, 51)));
        assert_eq!(skin.look.visualizer[1], Some(Color::Rgb(2, 4, 6)));
        assert_eq!(skin.look.visualizer[2], Some(Color::Rgb(23, 46, 69)));
        let _ = std::fs::remove_dir_all(dir);
    }
}
