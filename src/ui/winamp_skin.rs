//! Классические скины Winamp (`.wsz`) из папки скинов. Скин — zip-архив с
//! картинками BMP и текстовыми файлами: из `pledit.txt` берутся цвета списка,
//! из `viscolor.txt` — цвета визуализатора, `main.bmp` становится картинкой-фоном.

use crate::ui::theme::{self, Skin, WallpaperFit};
use ratatui::style::Color;
use std::path::Path;

/// Не распаковываем ничего больше: скины весят сотни килобайт.
const MAX_ENTRY: usize = 16 * 1024 * 1024;

/// Файлы архива: имя в нижнем регистре без папок и содержимое.
fn unzip(data: &[u8]) -> Vec<(String, Vec<u8>)> {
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
fn hex(raw: &str) -> Option<Color> {
    let hex = raw.trim().trim_start_matches('#');
    let value = u32::from_str_radix(hex.get(..6)?, 16).ok()?;
    Some(Color::Rgb(
        (value >> 16) as u8,
        (value >> 8) as u8,
        value as u8,
    ))
}

/// Строки `r,g,b` из `viscolor.txt` (после чисел бывает комментарий).
fn vis_colors(text: &str) -> Vec<Color> {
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

fn mix(a: Color, b: Color, part_of_a: u16) -> Color {
    match (theme::rgb_of(a), theme::rgb_of(b)) {
        (Some(a), Some(b)) => {
            let m = |x: u8, y: u8| {
                ((u16::from(x) * part_of_a + u16::from(y) * (100 - part_of_a)) / 100) as u8
            };
            Color::Rgb(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b))
        }
        _ => a,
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
    let mut found = false;

    if let Some(text) = file("pledit.txt") {
        let text = String::from_utf8_lossy(text);
        let value = |key: &str| {
            text.lines().find_map(|line| {
                let (k, v) = line.split_once('=')?;
                k.trim().eq_ignore_ascii_case(key).then(|| hex(v)).flatten()
            })
        };
        if let Some(normal) = value("Normal") {
            skin.text = normal;
            found = true;
        }
        if let Some(background) = value("NormalBG") {
            skin.background = Some(background);
        }
        if let Some(current) = value("Current") {
            skin.accent = current;
            skin.accent_alt = current;
            skin.accent_ytm = current;
            skin.accent_sc = current;
            skin.warning = current;
        }
        if let Some(selected) = value("SelectedBG") {
            skin.selection = selected;
            skin.placeholder = selected;
        }
        let background = skin.background.unwrap_or(Color::Black);
        skin.muted = mix(skin.text, background, 70);
        skin.dim = mix(skin.text, background, 45);
        skin.line = mix(skin.text, background, 35);
    }

    if let Some(text) = file("viscolor.txt") {
        let colors = vis_colors(&String::from_utf8_lossy(text));
        // 2–17 — столбики сверху вниз, 23 — пики.
        if colors.len() >= 18 {
            skin.look.visualizer = [Some(colors[17]), Some(colors[2]), colors.get(23).copied()];
            found = true;
        }
    }

    if let Some(bitmap) = file("main.bmp") {
        let dir = theme::skins_dir().join("images");
        let target = dir.join(format!("{stem}-main.png"));
        let fresh = std::fs::metadata(&target)
            .and_then(|t| Ok(t.modified()? >= std::fs::metadata(path)?.modified()?))
            .unwrap_or(false);
        let saved = fresh
            || image::load_from_memory_with_format(bitmap, image::ImageFormat::Bmp)
                .ok()
                .and_then(|image| {
                    std::fs::create_dir_all(&dir).ok()?;
                    image.save(&target).ok()
                })
                .is_some();
        if saved {
            skin.look.wallpaper = format!("images/{stem}-main.png");
            skin.look.wallpaper_fit = WallpaperFit::Cover;
            skin.look.wallpaper_dim = 45;
            found = true;
        }
    }
    found.then_some(skin)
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
