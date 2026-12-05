//! Картинка-фон скина: рисуется цветами ячеек, поэтому работает в любом терминале
//! с truecolor, без графических протоколов. Пустые ячейки показывают её в двойном
//! разрешении символом `▀` (верх и низ ячейки — разные пиксели), под текстом —
//! средним цветом ячейки.

use crate::core::art::Rgb;
use crate::ui::theme::{self, WallpaperFit};
use image::RgbaImage;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Больше не нужно: ячейка — это два пикселя по вертикали.
const MAX_SIDE: u32 = 640;

#[derive(Default)]
struct Cache {
    /// Загруженная картинка: путь, время изменения файла и сама картинка (или ошибка).
    image: Option<(PathBuf, Option<SystemTime>, Option<Arc<RgbaImage>>)>,
    /// Готовая сетка пикселей под окно: ключ и пиксели (ширина × 2·высота).
    grid: Option<(GridKey, Vec<Rgb>)>,
}

#[derive(Clone, PartialEq)]
struct GridKey {
    path: PathBuf,
    modified: Option<SystemTime>,
    size: (u16, u16),
    dim: u8,
    fit: WallpaperFit,
    background: Option<(u8, u8, u8)>,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Загружает картинку (один раз, пока файл не изменится).
pub fn load(path: &Path) -> Option<Arc<RgbaImage>> {
    let stamp = modified(path);
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((cached, when, image)) = &cache.image
            && cached == path
            && *when == stamp
        {
            return image.clone();
        }
        let image = image::open(path).ok().map(|image| {
            let image = if image.width().max(image.height()) > MAX_SIDE {
                image.thumbnail(MAX_SIDE, MAX_SIDE)
            } else {
                image
            };
            Arc::new(image.into_rgba8())
        });
        cache.image = Some((path.to_owned(), stamp, image.clone()));
        image
    })
}

/// Проверка пути из меню: картинка открывается.
pub fn readable(path: &Path) -> bool {
    load(path).is_some()
}

fn sample(image: &RgbaImage, x: u32, y: u32, background: Rgb) -> Rgb {
    let [r, g, b, a] = image.get_pixel(x, y).0;
    let mix = |c: u8, bg: u8| {
        ((u16::from(c) * u16::from(a) + u16::from(bg) * (255 - u16::from(a))) / 255) as u8
    };
    Rgb::new(
        mix(r, background.r),
        mix(g, background.g),
        mix(b, background.b),
    )
}

/// Пиксели под окно `width × 2·height` с учётом способа заполнения.
fn build_grid(
    image: &RgbaImage,
    width: u16,
    height: u16,
    fit: WallpaperFit,
    background: Rgb,
) -> Vec<Rgb> {
    let (w, h) = (u32::from(width), u32::from(height) * 2);
    let (iw, ih) = image.dimensions();
    let mut grid = vec![background; (w * h) as usize];
    if iw == 0 || ih == 0 || w == 0 || h == 0 {
        return grid;
    }
    // Ячейка обычно вдвое выше своей ширины, поэтому её половинка почти квадратная.
    match fit {
        WallpaperFit::Tile => {
            for y in 0..h {
                for x in 0..w {
                    grid[(y * w + x) as usize] = sample(image, x % iw, y % ih, background);
                }
            }
        }
        WallpaperFit::Stretch => {
            for y in 0..h {
                for x in 0..w {
                    grid[(y * w + x) as usize] = sample(image, x * iw / w, y * ih / h, background);
                }
            }
        }
        WallpaperFit::Cover | WallpaperFit::Fit => {
            // Масштаб в 1/1024: по большей (заполнить) или меньшей (целиком) стороне.
            let sx = w * 1024 / iw;
            let sy = h * 1024 / ih;
            let scale = if fit == WallpaperFit::Cover {
                sx.max(sy)
            } else {
                sx.min(sy)
            }
            .max(1);
            let (dw, dh) = (iw * scale / 1024, ih * scale / 1024);
            let (ox, oy) = (w as i64 - dw as i64, h as i64 - dh as i64);
            let (ox, oy) = (ox / 2, oy / 2);
            for y in 0..h {
                for x in 0..w {
                    let (px, py) = (x as i64 - ox, y as i64 - oy);
                    if px < 0 || py < 0 || px >= dw as i64 || py >= dh as i64 {
                        continue;
                    }
                    let sx = (px as u32 * 1024 / scale).min(iw - 1);
                    let sy = (py as u32 * 1024 / scale).min(ih - 1);
                    grid[(y * w + x) as usize] = sample(image, sx, sy, background);
                }
            }
        }
    }
    grid
}

fn darken(color: Rgb, toward: Rgb, dim: u8) -> Rgb {
    let keep = u16::from(100 - dim.min(100));
    let mix = |c: u8, t: u8| ((u16::from(c) * keep + u16::from(t) * (100 - keep)) / 100) as u8;
    Rgb::new(
        mix(color.r, toward.r),
        mix(color.g, toward.g),
        mix(color.b, toward.b),
    )
}

fn color(rgb: Rgb) -> Color {
    Color::Rgb(rgb.r, rgb.g, rgb.b)
}

/// Рисует картинку-фон скина под всем, у чего нет своего фона.
pub fn paint(buffer: &mut Buffer, area: Rect, images: &[Rect]) {
    let Some((path, dim, fit)) = theme::wallpaper() else {
        return;
    };
    if area.is_empty() {
        return;
    }
    let Some(image) = load(&path) else {
        return;
    };
    let window = theme::background();
    let toward = window.and_then(theme::rgb_of).unwrap_or(Rgb::BLACK);
    let key = GridKey {
        path: path.clone(),
        modified: modified(&path),
        size: (area.width, area.height),
        dim,
        fit,
        background: Some((toward.r, toward.g, toward.b)),
    };
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.grid.as_ref().is_none_or(|(cached, _)| *cached != key) {
            let grid = build_grid(&image, area.width, area.height, fit, toward)
                .into_iter()
                .map(|pixel| darken(pixel, toward, dim))
                .collect();
            cache.grid = Some((key, grid));
        }
        let (_, grid) = cache.grid.as_ref().expect("grid just built");
        let width = usize::from(area.width);
        for row in 0..area.height {
            for column in 0..area.width {
                let position = (area.x + column, area.y + row);
                // Под картинками (обложки) ничего не рисуем: иначе старая консоль
                // Windows перерисовывает эти клетки поверх картинки.
                if images
                    .iter()
                    .any(|r| r.contains(ratatui::layout::Position::new(position.0, position.1)))
                {
                    continue;
                }
                let Some(cell) = buffer.cell_mut(position) else {
                    continue;
                };
                let transparent = cell.bg == Color::Reset || Some(cell.bg) == window;
                if !transparent {
                    continue;
                }
                let top = grid[usize::from(row) * 2 * width + usize::from(column)];
                let bottom = grid[(usize::from(row) * 2 + 1) * width + usize::from(column)];
                if cell.symbol() == " " {
                    cell.set_symbol("▀")
                        .set_fg(color(top))
                        .set_bg(color(bottom));
                } else {
                    // Под текстом картинка темнее (или светлее у светлого фона окна),
                    // а сам текст при нужде сдвигается к белому или чёрному: читается
                    // на любой картинке.
                    let average = Rgb::new(
                        ((u16::from(top.r) + u16::from(bottom.r)) / 2) as u8,
                        ((u16::from(top.g) + u16::from(bottom.g)) / 2) as u8,
                        ((u16::from(top.b) + u16::from(bottom.b)) / 2) as u8,
                    );
                    let under_text = darken(average, toward, 55);
                    cell.set_bg(color(under_text));
                    let fg = match cell.fg {
                        Color::Reset => {
                            theme::rgb_of(theme::text()).unwrap_or(Rgb::new(229, 229, 229))
                        }
                        other => theme::rgb_of(other).unwrap_or(Rgb::new(229, 229, 229)),
                    };
                    cell.set_fg(color(theme::readable_on(fg, under_text, 4.5)));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_fills_the_whole_window_and_fit_leaves_bars() {
        let mut image = RgbaImage::new(4, 2);
        for pixel in image.pixels_mut() {
            *pixel = image::Rgba([200, 10, 10, 255]);
        }
        let background = Rgb::new(1, 2, 3);
        let cover = build_grid(&image, 10, 10, WallpaperFit::Cover, background);
        assert!(cover.iter().all(|p| p.r == 200));
        let fit = build_grid(&image, 10, 10, WallpaperFit::Fit, background);
        assert!(fit.iter().any(|p| p.r == 1) && fit.iter().any(|p| p.r == 200));
        let dark = darken(Rgb::new(200, 100, 0), Rgb::BLACK, 50);
        assert_eq!((dark.r, dark.g), (100, 50));
    }

    #[test]
    fn wallpaper_shows_in_blank_cells_and_behind_text_but_not_on_panels() {
        let path = std::env::temp_dir().join(format!("mus-term-wall-{}.png", std::process::id()));
        let mut image = RgbaImage::new(2, 2);
        for pixel in image.pixels_mut() {
            *pixel = image::Rgba([200, 100, 0, 255]);
        }
        image.save(&path).unwrap();
        let mut skin = theme::Skin::terminal();
        skin.look.wallpaper = path.to_string_lossy().into_owned();
        skin.look.wallpaper_dim = 0;
        theme::set(skin);

        let area = Rect::new(0, 0, 6, 2);
        let mut buffer = Buffer::empty(area);
        buffer.set_string(0, 0, "ab", ratatui::style::Style::new());
        buffer.set_style(
            Rect::new(4, 1, 2, 1),
            ratatui::style::Style::new().bg(Color::Blue),
        );
        paint(&mut buffer, area, &[]);
        theme::set(theme::Skin::terminal());
        let _ = std::fs::remove_file(&path);

        assert_eq!(buffer[(0, 0)].symbol(), "a");
        assert_eq!(buffer[(0, 0)].bg, Color::Rgb(90, 45, 0));
        assert_eq!(buffer[(3, 0)].symbol(), "▀");
        assert_eq!(buffer[(3, 0)].fg, Color::Rgb(200, 100, 0));
        assert_eq!(buffer[(5, 1)].bg, Color::Blue);
        assert_eq!(buffer[(5, 1)].symbol(), " ");
    }
}
