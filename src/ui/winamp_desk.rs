//! Весь экран в виде Winamp: главное окно из деталей скина, под ним окно обложки и
//! визуализации, справа окно плейлиста. Рамки окон собираются из `pledit.bmp`
//! (углы, полосы заголовка и низа, боковины, ползунок прокрутки, кнопки ADD/REM/
//! SEL/MISC и LIST), а внутри — обычные списки, поиск и вкладки плеера, текстом
//! терминала в цветах `pledit.txt`: кириллица и всё управление сохраняются.

use crate::app::App;
use crate::core::types::SourceTab;
use crate::ui::hitboxes::HitAction;
use crate::ui::terminal_graphics::{PlacementRequest, RasterSource, Surface};
use crate::ui::winamp_player::{self, Sprites};
use crate::ui::{cover_pane, list_pane, theme, ytm_view};
use image::RgbaImage;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Высота заголовка и низа окна плейлиста, ширина боковин — в пикселях скина.
const TOP: u32 = 20;
const BOTTOM: u32 = 38;
const PLAIN_BOTTOM: u32 = 14;
const LEFT: u32 = 12;
const RIGHT: u32 = 20;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Kind {
    /// Окно плейлиста: заголовок «PLAYLIST», кнопки внизу, ползунок справа.
    Playlist,
    /// Окно без надписей и кнопок (обложка и визуализация) из деталей плейлиста.
    Plain,
    /// То же окно из `gen.bmp` — рамки «прочих» окон Winamp (медиатека, AVS).
    General,
}

impl Kind {
    fn bottom(self) -> u32 {
        match self {
            Kind::Playlist => BOTTOM,
            Kind::Plain | Kind::General => PLAIN_BOTTOM,
        }
    }

    /// Ширина левой и правой боковин.
    fn sides(self) -> (u32, u32) {
        match self {
            Kind::General => (11, 8),
            _ => (LEFT, RIGHT),
        }
    }

    fn sheet(self) -> &'static str {
        match self {
            Kind::General => "gen",
            _ => "pledit",
        }
    }
}

/// Что меняется в рамке: от этого зависит, когда её пересобирать.
#[derive(Clone, Hash, PartialEq, Eq)]
struct Look {
    kind: Kind,
    size: (u32, u32),
    /// Положение ползунка прокрутки, 0–1000.
    scroll: u16,
    /// Время в окошке внизу плейлиста.
    time: String,
}

thread_local! {
    /// Собранные рамки: по окну — ключ и картинка в пикселях экрана.
    static FRAMES: RefCell<HashMap<Kind, (u64, Arc<RgbaImage>)>> = RefCell::new(HashMap::new());
}

/// Рисует экран Winamp. `area` — всё окно терминала, кроме строки подсказок.
pub fn draw(frame: &mut Frame, app: &mut App, area: Rect, sprites: &Sprites) {
    let cell = app.graphics.caps().cell().unwrap_or((8, 16));
    let (cw, ch) = (f32::from(cell.0.max(1)), f32::from(cell.1.max(1)));
    // Окно терминала обычно шире, чем выше: плейлист справа. На узком — снизу.
    let side = area.width >= 72;
    let (max_w, max_h) = if side {
        (
            f32::from(area.width) * cw * 0.5,
            f32::from(area.height) * ch * 0.55,
        )
    } else {
        (
            f32::from(area.width) * cw,
            f32::from(area.height) * ch * 0.42,
        )
    };
    let mut scale = (max_w / winamp_player::WIDTH as f32).min(max_h / winamp_player::HEIGHT as f32);
    if scale >= 1.0 {
        // Пиксельная графика ровнее при шаге в половину пикселя.
        scale = (scale * 2.0).floor() / 2.0;
    }
    let main_cols =
        ((winamp_player::WIDTH as f32 * scale / cw).round() as u16).clamp(1, area.width);
    let main_rows = winamp_player::rows_for(main_cols, cell).min(area.height);
    let main = Rect::new(area.x, area.y, main_cols, main_rows);
    winamp_player::draw(frame, app, main, sprites);

    let (cover, playlist) = if side {
        (
            Rect::new(
                area.x,
                main.bottom(),
                main_cols,
                area.bottom() - main.bottom(),
            ),
            Rect::new(
                main.right(),
                area.y,
                area.right() - main.right(),
                area.height,
            ),
        )
    } else {
        (
            Rect::default(),
            Rect::new(
                area.x,
                main.bottom(),
                area.width,
                area.bottom() - main.bottom(),
            ),
        )
    };

    if cover.height >= 6 {
        let kind = if sprites.has("gen") {
            Kind::General
        } else {
            Kind::Plain
        };
        let inner = window(frame, app, sprites, cover, kind, scale, cell);
        theme::enter_panel(theme::Panel::Player, frame.buffer_mut(), inner);
        let buttons = cover_pane::mode_buttons(app, "Tab:вид".into());
        let modes_height = cover_pane::mode_bar_height(&buttons, inner.width);
        let [modes, art] =
            Layout::vertical([Constraint::Length(modes_height), Constraint::Min(0)]).areas(inner);
        cover_pane::draw_mode_bar(frame, app, modes, &buttons);
        if art.height >= 3 {
            cover_pane::draw(frame, app, art);
        }
        theme::leave_panel();
    }

    if playlist.height >= 6 && playlist.width >= 20 {
        let inner = window(frame, app, sprites, playlist, Kind::Playlist, scale, cell);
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

/// Рамка окна из `pledit.bmp`; возвращает место внутри неё.
fn window(
    frame: &mut Frame,
    app: &mut App,
    sprites: &Sprites,
    rect: Rect,
    kind: Kind,
    scale: f32,
    cell: (u16, u16),
) -> Rect {
    let (cw, ch) = (u32::from(cell.0.max(1)), u32::from(cell.1.max(1)));
    let cells = |pixels: u32, size: u32| ((pixels as f32 * scale) / size as f32).ceil() as u16;
    let (top, bottom) = (cells(TOP, ch).max(1), cells(kind.bottom(), ch).max(1));
    let (side_left, side_right) = kind.sides();
    let (left, right) = (cells(side_left, cw).max(1), cells(side_right, cw).max(1));
    if !sprites.has(kind.sheet())
        || rect.width <= left + right + 4
        || rect.height <= top + bottom + 2
    {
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
        ((screen.0 as f32 / scale).round() as u32).max(side_left + side_right + 1),
        ((screen.1 as f32 / scale).round() as u32).max(TOP + kind.bottom() + 1),
    );
    let look = Look {
        kind,
        size: screen,
        scroll: if kind == Kind::Playlist {
            scroll(app)
        } else {
            0
        },
        time: if kind == Kind::Playlist {
            running_time(app)
        } else {
            String::new()
        },
    };
    let key = {
        let mut hasher = std::hash::DefaultHasher::new();
        look.hash(&mut hasher);
        theme::winamp_skin().hash(&mut hasher);
        hasher.finish()
    };
    let image = FRAMES.with(|frames| {
        let mut frames = frames.borrow_mut();
        if let Some((cached, image)) = frames.get(&kind)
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
        frames.insert(kind, (key, Arc::clone(&image)));
        image
    });

    // Четыре полосы вокруг текста — отдельные картинки, ровно по клеткам.
    let base = match kind {
        Kind::Playlist => 0,
        Kind::Plain | Kind::General => 4,
    };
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
                surface: Surface::WinampPart(base + index as u8),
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
    if kind == Kind::Playlist {
        register_playlist_buttons(app, rect, skin, inner);
    }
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
    if look.kind == Kind::General {
        return compose_general(sprites, size);
    }
    let (w, h) = size;
    let mut out = RgbaImage::from_pixel(w, h, sprites.list_bg);
    let bottom = look.kind.bottom();
    let put = |out: &mut RgbaImage, src: (u32, u32, u32, u32), dst: (u32, u32)| {
        sprites.draw(out, "pledit", src, dst);
    };
    // Боковины.
    let mut y = TOP;
    while y < h.saturating_sub(bottom) {
        put(&mut out, (0, 42, LEFT, 29), (0, y));
        put(&mut out, (31, 42, RIGHT, 29), (w - RIGHT, y));
        y += 29;
    }
    // Заголовок: углы, полосы и, у плейлиста, надпись по центру.
    let mut x = 25;
    while x < w.saturating_sub(25) {
        put(&mut out, (127, 0, 25, TOP), (x, 0));
        x += 25;
    }
    if look.kind == Kind::Playlist && w >= 150 {
        put(&mut out, (26, 0, 100, TOP), ((w - 100) / 2, 0));
    }
    put(&mut out, (0, 0, 25, TOP), (0, 0));
    put(&mut out, (153, 0, 25, TOP), (w - 25, 0));
    // Низ.
    let base = h - bottom;
    match look.kind {
        Kind::Playlist => {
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
        }
        Kind::Plain | Kind::General => {
            // Нижний край — последние строки полосы низа плейлиста.
            let from = BOTTOM - PLAIN_BOTTOM;
            let mut x = 0;
            while x < w {
                put(&mut out, (179, from, 25, PLAIN_BOTTOM), (x, base));
                x += 25;
            }
            put(&mut out, (0, 72 + from, LEFT, PLAIN_BOTTOM), (0, base));
            put(
                &mut out,
                (126 + 150 - 25, 72 + from, 25, PLAIN_BOTTOM),
                (w.saturating_sub(25), base),
            );
        }
    }
    out
}

/// Окно из `gen.bmp`: заголовок из концов и заливок, боковины, низ из двух
/// половин и заливки между ними — как окна медиатеки и визуализации Winamp.
fn compose_general(sprites: &Sprites, size: (u32, u32)) -> RgbaImage {
    let (w, h) = size;
    let mut out = RgbaImage::from_pixel(w, h, sprites.list_bg);
    let put = |out: &mut RgbaImage, src: (u32, u32, u32, u32), dst: (u32, u32)| {
        sprites.draw(out, "gen", src, dst);
    };
    let fill = |out: &mut RgbaImage, src: (u32, u32, u32, u32), from: u32, to: u32, y: u32| {
        let mut x = from;
        while x < to {
            put(out, (src.0, src.1, src.2.min(to - x), src.3), (x, y));
            x += src.2;
        }
    };
    // Заголовок: угол, заливка, конец, середина, конец, заливка, угол.
    let middle = (w / 2).saturating_sub(50);
    fill(&mut out, (104, 0, 25, TOP), 25, w.saturating_sub(25), 0);
    fill(
        &mut out,
        (52, 0, 25, TOP),
        middle + 25,
        w.saturating_sub(middle + 25),
        0,
    );
    put(&mut out, (26, 0, 25, TOP), (middle, 0));
    put(
        &mut out,
        (78, 0, 25, TOP),
        (w.saturating_sub(middle + 25), 0),
    );
    put(&mut out, (0, 0, 25, TOP), (0, 0));
    put(&mut out, (130, 0, 25, TOP), (w.saturating_sub(25), 0));
    // Боковины: повтор, у самого низа — свои нижние куски.
    let base = h.saturating_sub(PLAIN_BOTTOM);
    let mut y = TOP;
    while y < base {
        put(&mut out, (127, 42, 11, 29), (0, y));
        put(&mut out, (139, 42, 8, 29), (w.saturating_sub(8), y));
        y += 29;
    }
    if base >= TOP + 24 {
        put(&mut out, (158, 42, 11, 24), (0, base - 24));
        put(&mut out, (170, 42, 8, 24), (w.saturating_sub(8), base - 24));
    }
    // Низ.
    fill(&mut out, (127, 72, 25, PLAIN_BOTTOM), 0, w, base);
    put(&mut out, (0, 42, 125.min(w / 2), PLAIN_BOTTOM), (0, base));
    let half = 125.min(w - w / 2);
    put(
        &mut out,
        (125 - half, 57, half, PLAIN_BOTTOM),
        (w - half, base),
    );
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
            kind: Kind::Playlist,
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
