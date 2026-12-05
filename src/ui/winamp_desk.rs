//! Весь экран в виде Winamp: главное окно из деталей скина, под ним продолжение
//! картинки скина (верх `eqmain.bmp`, без самого эквалайзера), ниже — окно
//! плейлиста. Рамки окон собираются из `pledit.bmp`
//! (углы, полосы заголовка и низа, боковины, ползунок прокрутки, кнопки ADD/REM/
//! SEL/MISC и LIST), а внутри — обычные списки, поиск и вкладки плеера, текстом
//! терминала в цветах `pledit.txt`: кириллица и всё управление сохраняются.

use crate::app::App;
use crate::core::types::SourceTab;
use crate::ui::hitboxes::HitAction;
use crate::ui::terminal_graphics::{PlacementRequest, RasterSource, Surface};
use crate::ui::winamp_player::{self, Sprites};
use crate::ui::{list_pane, theme, ytm_view};
use image::RgbaImage;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Высота заголовка и низа окна плейлиста, ширина боковин — в пикселях скина.
const TOP: u32 = 20;
const BOTTOM: u32 = 38;
const LEFT: u32 = 12;
const RIGHT: u32 = 20;
/// Сколько картинки под главным окном видно над плейлистом (из 116 пикселей окна
/// эквалайзера), в пикселях скина.
const EQ_SHOWN: u32 = 87;

/// Что меняется в рамке: от этого зависит, когда её пересобирать.
#[derive(Clone, Hash, PartialEq, Eq)]
struct Look {
    size: (u32, u32),
    /// Положение ползунка прокрутки, 0–1000.
    scroll: u16,
    /// Время в окошке внизу плейлиста.
    time: String,
}

thread_local! {
    /// Собранные рамки: по окну — ключ и картинка в пикселях экрана.
    static FRAME: RefCell<Option<(u64, Arc<RgbaImage>)>> = const { RefCell::new(None) };
}

/// Рисует экран Winamp. `area` — всё окно терминала, кроме строки подсказок.
pub fn draw(frame: &mut Frame, app: &mut App, area: Rect, sprites: &Sprites) {
    let cell = app.graphics.caps().cell().unwrap_or((8, 16));
    let (cw, ch) = (f32::from(cell.0.max(1)), f32::from(cell.1.max(1)));
    // Как в Winamp: главное окно, под ним продолжение картинки скина и плейлист той
    // же ширины. Столбец по центру; главное окно и картинка занимают до 62% высоты.
    let max_w = f32::from(area.width) * cw;
    let max_h = f32::from(area.height) * ch * 0.62;
    let shown = winamp_player::HEIGHT + EQ_SHOWN;
    let mut scale = (max_w / winamp_player::WIDTH as f32).min(max_h / shown as f32);
    if scale >= 1.0 {
        // Пиксельная графика ровнее при шаге в половину пикселя.
        scale = (scale * 2.0).floor() / 2.0;
    }
    let cols = ((winamp_player::WIDTH as f32 * scale / cw).round() as u16).clamp(1, area.width);
    let rows = winamp_player::rows_for(cols, cell).min(area.height);
    let x = area.x + (area.width - cols) / 2;
    let main = Rect::new(x, area.y, cols, rows);
    winamp_player::draw(frame, app, main, sprites);
    // Между окнами — продолжение картинки скина до самого плейлиста: художники
    // рисуют её в `eqmain.bmp` под главным окном. Берётся только сама картинка.
    let gap = ((EQ_SHOWN as f32 * scale / ch).round() as u16).min(area.bottom() - main.bottom());
    let below = Rect::new(x, main.bottom(), cols, gap);
    if !below.is_empty() && sprites.has("eqmain") {
        draw_backdrop(frame, app, sprites, below, cell);
    }
    let top = main.bottom() + gap;
    let playlist = Rect::new(x, top, cols, area.bottom() - top);

    if playlist.height >= 6 && playlist.width >= 20 {
        let inner = window(frame, app, sprites, playlist, scale, cell);
        theme::enter_panel(theme::Panel::List, frame.buffer_mut(), inner);
        let [tabs, gap, content] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(inner);
        super::draw_source_header(frame, app, tabs);
        let _ = gap;
        if app.showing_ytm() {
            ytm_view::draw(frame, app, content);
        } else {
            list_pane::draw(frame, app, content);
        }
        theme::leave_panel();
    }
}

/// Продолжение картинки скина под главным окном (верх `eqmain.bmp`).
fn draw_backdrop(
    frame: &mut Frame,
    app: &mut App,
    sprites: &Sprites,
    rect: Rect,
    cell: (u16, u16),
) {
    let mut picture = RgbaImage::new(winamp_player::WIDTH, EQ_SHOWN);
    sprites.draw(
        &mut picture,
        "eqmain",
        (0, 0, winamp_player::WIDTH, EQ_SHOWN),
        (0, 0),
    );
    // Кнопки эквалайзера (ON, AUTO, PRESETS) нарисованы прямо на картинке:
    // закрашиваем их, протягивая цвета соседних пикселей.
    for rect in [(14, 18, 26, 12), (40, 18, 32, 12), (217, 18, 44, 12)] {
        erase(&mut picture, rect);
    }
    // Ползунки предусилителя и десяти полос (у многих скинов нарисованы на фоне).
    let mut sliders = vec![(21, 38, 14, 63)];
    sliders.extend((0..10).map(|band| (78 + band * 18, 38, 14, 63)));
    for (x, y, w, h) in sliders {
        erase(&mut picture, (x, y, w, h.min(EQ_SHOWN - y)));
    }
    let (w, h) = (
        u32::from(rect.width) * u32::from(cell.0.max(1)),
        u32::from(rect.height) * u32::from(cell.1.max(1)),
    );
    let image = Arc::new(image::imageops::resize(
        &picture,
        w,
        h,
        image::imageops::FilterType::Nearest,
    ));
    let key = {
        let mut hasher = std::hash::DefaultHasher::new();
        ("backdrop", w, h).hash(&mut hasher);
        theme::winamp_skin().hash(&mut hasher);
        hasher.finish()
    };
    let ready = app.graphics.enabled()
        && app.graphics.request(PlacementRequest {
            surface: Surface::WinampPart(4),
            rect,
            texture_key: key,
            source: RasterSource::Thumbnail(image.clone()),
            mode: crate::core::types::CoverMode::StaticGlow,
            angle: 0.0,
        });
    if !ready {
        winamp_player::draw_half_blocks(frame, rect, &image);
    }
}

/// Заполняет прямоугольник плавным переходом между пикселями вокруг него.
pub(crate) fn erase(image: &mut RgbaImage, (x, y, w, h): (u32, u32, u32, u32)) {
    let (iw, ih) = image.dimensions();
    if x == 0 || y == 0 || x + w >= iw || y + h > ih || w == 0 || h == 0 {
        return;
    }
    // Если прямоугольник доходит до низа картинки, цвета берутся только по бокам.
    let has_bottom = y + h < ih;
    let mix = |a: image::Rgba<u8>, b: image::Rgba<u8>, t: f32| {
        image::Rgba(std::array::from_fn(|i| {
            (f32::from(a[i]) * (1.0 - t) + f32::from(b[i]) * t).round() as u8
        }))
    };
    let source = image.clone();
    for py in y..y + h {
        let (left, right) = (*source.get_pixel(x - 1, py), *source.get_pixel(x + w, py));
        let ty = (py - y + 1) as f32 / (h + 1) as f32;
        for px in x..x + w {
            let tx = (px - x + 1) as f32 / (w + 1) as f32;
            let across = mix(left, right, tx);
            let pixel = if has_bottom {
                let (top, bottom) = (*source.get_pixel(px, y - 1), *source.get_pixel(px, y + h));
                mix(across, mix(top, bottom, ty), 0.5)
            } else {
                across
            };
            image.put_pixel(px, py, pixel);
        }
    }
}

/// Рамка окна из `pledit.bmp`; возвращает место внутри неё.
fn window(
    frame: &mut Frame,
    app: &mut App,
    sprites: &Sprites,
    rect: Rect,
    scale: f32,
    cell: (u16, u16),
) -> Rect {
    let (cw, ch) = (u32::from(cell.0.max(1)), u32::from(cell.1.max(1)));
    let cells = |pixels: u32, size: u32| ((pixels as f32 * scale) / size as f32).ceil() as u16;
    let (top, bottom) = (cells(TOP, ch).max(1), cells(BOTTOM, ch).max(1));
    let (left, right) = (cells(LEFT, cw).max(1), cells(RIGHT, cw).max(1));
    if !sprites.has("pledit") || rect.width <= left + right + 4 || rect.height <= top + bottom + 2 {
        return plain_frame(frame, rect);
    }
    let inner = Rect::new(
        rect.x + left,
        rect.y + top,
        rect.width - left - right,
        rect.height - top - bottom,
    );
    let bg = sprites.list_bg;
    frame.render_widget(
        ratatui::widgets::Block::new()
            .style(Style::new().bg(ratatui::style::Color::Rgb(bg[0], bg[1], bg[2]))),
        inner,
    );

    // Рамка собирается в пикселях скина и увеличивается до пикселей экрана.
    let screen = (u32::from(rect.width) * cw, u32::from(rect.height) * ch);
    let skin = (
        ((screen.0 as f32 / scale).round() as u32).max(LEFT + RIGHT + 1),
        ((screen.1 as f32 / scale).round() as u32).max(TOP + BOTTOM + 1),
    );
    let look = Look {
        size: screen,
        scroll: scroll(app),
        time: running_time(app),
    };
    let key = {
        let mut hasher = std::hash::DefaultHasher::new();
        look.hash(&mut hasher);
        theme::winamp_skin().hash(&mut hasher);
        hasher.finish()
    };
    let image = FRAME.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((cached, image)) = &*cache
            && *cached == key
        {
            return Arc::clone(image);
        }
        let small = compose(sprites, &look, skin);
        let image = Arc::new(image::imageops::resize(
            &small,
            screen.0,
            screen.1,
            image::imageops::FilterType::Nearest,
        ));
        *cache = Some((key, Arc::clone(&image)));
        image
    });

    // Четыре полосы вокруг текста — отдельные картинки, ровно по клеткам.
    let strips = [
        Rect::new(rect.x, rect.y, rect.width, top),
        Rect::new(rect.x, inner.bottom(), rect.width, bottom),
        Rect::new(rect.x, inner.y, left, inner.height),
        Rect::new(inner.right(), inner.y, right, inner.height),
    ];
    for (index, strip) in strips.into_iter().enumerate() {
        let (x, y) = (
            u32::from(strip.x - rect.x) * cw,
            u32::from(strip.y - rect.y) * ch,
        );
        let (w, h) = (u32::from(strip.width) * cw, u32::from(strip.height) * ch);
        let part = Arc::new(image::imageops::crop_imm(&*image, x, y, w, h).to_image());
        let ready = app.graphics.enabled()
            && app.graphics.request(PlacementRequest {
                surface: Surface::WinampPart(index as u8),
                rect: strip,
                texture_key: key ^ (index as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15),
                source: RasterSource::Thumbnail(part.clone()),
                mode: crate::core::types::CoverMode::StaticGlow,
                angle: 0.0,
            });
        if !ready {
            winamp_player::draw_half_blocks(frame, strip, &part);
        }
    }
    register_playlist_buttons(app, rect, skin, inner);
    inner
}

/// Скин без `pledit.bmp`: простая рамка в цветах скина.
fn plain_frame(frame: &mut Frame, rect: Rect) -> Rect {
    let block = ratatui::widgets::Block::bordered()
        .border_type(ratatui::widgets::BorderType::Thick)
        .border_style(Style::new().fg(theme::line()));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    inner
}

/// Положение ползунка прокрутки списка, 0–1000.
fn scroll(app: &App) -> u16 {
    let (index, len) = match app.active_tab {
        SourceTab::Local => (app.selected_idx, app.local_rows.len()),
        SourceTab::Radio => (app.radio_selected, app.radio_stations.len()),
        _ => (0, 0),
    };
    if len <= 1 {
        0
    } else {
        (index.min(len - 1) * 1000 / (len - 1)) as u16
    }
}

fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// «0:42/3:15» — как в окошке внизу плейлиста Winamp.
fn running_time(app: &App) -> String {
    let snapshot = &app.snapshot;
    match snapshot.duration_ms {
        Some(duration) if duration > 0 => {
            format!("{}/{}", clock(snapshot.position_ms), clock(duration))
        }
        _ => clock(snapshot.position_ms),
    }
}

/// Собирает рамку окна размером `size` пикселей скина; внутри — фон списка.
fn compose(sprites: &Sprites, look: &Look, size: (u32, u32)) -> RgbaImage {
    let (w, h) = size;
    let mut out = RgbaImage::from_pixel(w, h, sprites.list_bg);
    let put = |out: &mut RgbaImage, src: (u32, u32, u32, u32), dst: (u32, u32)| {
        sprites.draw(out, "pledit", src, dst);
    };
    // Боковины.
    let mut y = TOP;
    while y < h.saturating_sub(BOTTOM) {
        put(&mut out, (0, 42, LEFT, 29), (0, y));
        put(&mut out, (31, 42, RIGHT, 29), (w - RIGHT, y));
        y += 29;
    }
    // Заголовок: углы, полосы и надпись по центру.
    let mut x = 25;
    while x < w.saturating_sub(25) {
        put(&mut out, (127, 0, 25, TOP), (x, 0));
        x += 25;
    }
    if w >= 150 {
        put(&mut out, (26, 0, 100, TOP), ((w - 100) / 2, 0));
    }
    put(&mut out, (0, 0, 25, TOP), (0, 0));
    put(&mut out, (153, 0, 25, TOP), (w - 25, 0));
    // Низ.
    let base = h - BOTTOM;
    let mut x = 0;
    while x < w {
        put(&mut out, (179, 0, 25, BOTTOM), (x, base));
        x += 25;
    }
    if w >= 125 + 150 + 75 {
        put(&mut out, (205, 0, 75, BOTTOM), (w - 150 - 75, base));
    }
    put(&mut out, (0, 72, 125, BOTTOM), (0, base));
    put(
        &mut out,
        (126, 72, 150, BOTTOM),
        (w.saturating_sub(150), base),
    );
    // Время в окошке, шрифтом скина.
    winamp_player::draw_text(
        sprites,
        &mut out,
        &look.time,
        (w.saturating_sub(150) + 7, base + 10),
        look.time.chars().count().min(17),
    );
    // Ползунок прокрутки в желобе правой боковины.
    let track = h.saturating_sub(TOP + BOTTOM + 18);
    let at = TOP + track * u32::from(look.scroll) / 1000;
    put(&mut out, (52, 53, 8, 18), (w - 15, at));
    out
}

/// Кнопки низа плейлиста: ADD — папка с музыкой, SEL — поиск, MISC — сортировка,
/// LIST — настройки; маленькие кнопки управления — как в главном окне.
fn register_playlist_buttons(app: &mut App, rect: Rect, skin: (u32, u32), inner: Rect) {
    let (w, h) = skin;
    let base = h - BOTTOM;
    let right = w.saturating_sub(150);
    let to_cells = |x: u32, y: u32, bw: u32, bh: u32| {
        let left = rect.x + (x * u32::from(rect.width) / w) as u16;
        let top = rect.y + (y * u32::from(rect.height) / h) as u16;
        let r = rect.x + ((x + bw) * u32::from(rect.width)).div_ceil(w) as u16;
        let b = rect.y + ((y + bh) * u32::from(rect.height)).div_ceil(h) as u16;
        Rect::new(
            left,
            top,
            r.saturating_sub(left).max(1),
            b.saturating_sub(top).max(1),
        )
        .intersection(rect)
    };
    let buttons = [
        (13, base + 7, 24, 18, HitAction::OpenFolderPicker),
        (71, base + 7, 24, 18, HitAction::Search),
        (100, base + 7, 24, 18, HitAction::Sort),
        (right + 105, base + 7, 24, 18, HitAction::YtmOpenSettings),
        (right + 6, base + 22, 8, 8, HitAction::Previous),
        (right + 14, base + 22, 8, 8, HitAction::PlayPause),
        (right + 22, base + 22, 8, 8, HitAction::PlayPause),
        (right + 38, base + 22, 8, 8, HitAction::Next),
    ];
    for (x, y, bw, bh, action) in buttons {
        let area = to_cells(x, y, bw, bh);
        if !area.intersects(inner) {
            app.hitboxes.add(area, action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn equalizer_buttons_are_painted_over_from_their_surroundings() {
        let mut image = RgbaImage::from_pixel(20, 20, Rgba([100, 0, 0, 255]));
        for y in 5..10 {
            for x in 5..10 {
                image.put_pixel(x, y, Rgba([0, 255, 0, 255]));
            }
        }
        erase(&mut image, (5, 5, 5, 5));
        assert!(image.pixels().all(|p| p.0 == [100, 0, 0, 255]));
    }

    #[test]
    fn playlist_frame_is_built_from_pledit_pieces() {
        let mut pledit = RgbaImage::from_pixel(280, 186, Rgba([1, 1, 1, 255]));
        // Углы заголовка красные, полоса низа синяя, ползунок зелёный.
        for (x, y, w, h, color) in [
            (0, 0, 25, 20, [255, 0, 0, 255]),
            (179, 0, 25, 38, [0, 0, 255, 255]),
            (52, 53, 8, 18, [0, 255, 0, 255]),
        ] {
            for py in y..y + h {
                for px in x..x + w {
                    pledit.put_pixel(px, py, Rgba(color));
                }
            }
        }
        let sprites = Sprites::for_tests(&[("pledit", pledit)], Rgba([9, 9, 9, 255]));
        let look = Look {
            size: (0, 0),
            scroll: 1000,
            time: String::new(),
        };
        let image = compose(&sprites, &look, (400, 300));
        assert_eq!(image.get_pixel(3, 3).0, [255, 0, 0, 255]);
        // Внутри — фон списка из pledit.txt.
        assert_eq!(image.get_pixel(200, 150).0, [9, 9, 9, 255]);
        // Низ между углами — повторённая полоса.
        assert_eq!(image.get_pixel(150, 300 - 20).0, [0, 0, 255, 255]);
        // Ползунок внизу желоба, когда выбран последний трек.
        assert_eq!(
            image.get_pixel(400 - 12, 300 - BOTTOM - 5).0,
            [0, 255, 0, 255]
        );
    }
}
