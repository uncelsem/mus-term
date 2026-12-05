//! Сетка карточек SoundCloud: обложка, сердечко с названием, исполнитель и длительность.

use super::list_pane::heart_glyph;
use super::ytm_view::{centered, clip};
use crate::app::App;
use crate::app::soundcloud::ScCard;
use crate::core::art::AsciiFrame;
use crate::core::types::{CoverMode, format_time_ms};
use crate::core::ytm::thumbnails::{LARGE_SIDE, SMALL_SIDE};
use crate::ui::art_widget::AsciiFrameWidget;
use crate::ui::hitboxes::HitAction;
use crate::ui::terminal_graphics::{PlacementRequest, RasterSource, Surface};
use crate::ui::theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

/// Раскладка сетки для области: колонки, ширина ячейки и сторона обложки.
pub struct GridLayout {
    pub columns: usize,
    pub slot: u16,
    pub side: u16,
    pub show_art: bool,
    pub large: bool,
}

pub fn layout(area: Rect) -> GridLayout {
    let large = area.width >= 54 && area.height >= 16;
    let side = if large { LARGE_SIDE } else { SMALL_SIDE };
    let text_only = crate::ui::text_only();
    // Без картинок (режим Winamp) — одна колонка, как строки плейлиста.
    let columns = if text_only {
        1
    } else {
        (area.width / (side + 3)).clamp(1, 6)
    };
    let slot = if text_only {
        area.width
    } else {
        (area.width / columns).min(26)
    };
    GridLayout {
        columns: usize::from(columns),
        slot,
        side,
        show_art: !text_only && area.height >= 7 && slot > side,
        large,
    }
}

pub fn draw_grid(frame: &mut Frame, app: &mut App, area: Rect) {
    let grid = layout(area);
    let cover_height = if grid.show_art { grid.side / 2 } else { 0 };
    let card_height = cover_height + 2;
    let stride = card_height + u16::from(grid.show_art);
    let rows = usize::from(area.height.saturating_add(u16::from(grid.show_art)) / stride).max(1);
    let columns = grid.columns;
    let origin = centered(area, grid.slot * columns as u16);

    let playing = app.current_soundcloud_track().map(|item| item.id.clone());
    let state = &mut app.soundcloud;
    state.columns = columns;
    let count = state.len();
    let selected_row = state.selected / columns;
    let total_rows = count.div_ceil(columns);
    state.scroll = state
        .scroll
        .min(total_rows.saturating_sub(rows))
        .clamp((selected_row + 1).saturating_sub(rows), selected_row);
    let start = state.scroll * columns;
    let end = (start + rows * columns).min(count);
    let thumbnail = |index: usize| {
        let thumbnail = match state.card(index)? {
            ScCard::Playlist(playlist) => playlist.thumbnail.clone(),
            ScCard::Track(item) => item.thumbnail.clone(),
        };
        grid.show_art.then_some(thumbnail).flatten()
    };
    let urls: Vec<String> = (start..end).filter_map(thumbnail).collect();
    let nearby: Vec<String> = (end..(end + columns).min(count))
        .chain(start.saturating_sub(columns)..start)
        .filter_map(thumbnail)
        .collect();
    let urls: Vec<&str> = urls.iter().map(String::as_str).collect();
    let nearby: Vec<&str> = nearby.iter().map(String::as_str).collect();
    let covers = state.thumbnails.visible(&urls, &nearby, grid.large);
    let mut covers = covers.into_iter();

    for (offset, index) in (start..end).enumerate() {
        let Some(card) = CardText::new(&app.soundcloud, index) else {
            continue;
        };
        let art = if grid.show_art && card.has_thumbnail {
            covers.next().flatten()
        } else {
            None
        };
        let rect = Rect::new(
            origin.x + (offset % columns) as u16 * grid.slot,
            origin.y + (offset / columns) as u16 * stride,
            grid.slot.saturating_sub(1),
            card_height,
        )
        .intersection(area);
        // Сердечко добавляется позже карточки и поэтому перехватывает клик по себе.
        app.hitboxes.add(rect, HitAction::ScCard(index));
        let cover = centered(
            Rect {
                height: cover_height.min(rect.height),
                ..rect
            },
            cover_height * 2,
        );
        let ready = app.graphics.enabled()
            && art.as_ref().is_some_and(|art| {
                app.graphics.request(PlacementRequest {
                    surface: Surface::ScCard(index),
                    rect: cover,
                    texture_key: art.id,
                    source: RasterSource::Thumbnail(art.rgba.clone()),
                    mode: CoverMode::StaticGlow,
                    angle: 0.0,
                })
            });
        if !ready && !cover.is_empty() {
            let glyph = if card.track_id.is_some() {
                "♪"
            } else {
                "▤"
            };
            draw_placeholder(
                frame,
                cover,
                art.as_deref().map(|art| &art.half_blocks),
                glyph,
            );
        }

        let selected = index == app.soundcloud.selected && !app.search_focused;
        let is_playing = card.track_id.is_some() && playing == card.track_id;
        let title_style = if selected {
            Style::new()
                .fg(theme::accent_sc())
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else if is_playing {
            Style::new().fg(theme::accent_sc())
        } else {
            Style::new().fg(theme::text())
        };
        let heart = match (&card.track_id, &card.playlist_url) {
            (Some(id), _) => app.soundcloud.heart(id),
            (None, Some(url)) => app.soundcloud.playlist_heart(url),
            (None, None) => crate::app::soundcloud::Heart::Empty,
        };
        let icons = app.icon_set();
        let (badge, badge_style) = heart_glyph(heart, icons);
        let marker = if is_playing {
            theme::row_prefix(true, false)
        } else {
            String::new()
        };
        let title = format!("{marker}{}", card.title);
        let title_width = rect.width.saturating_sub(2);
        let meta_y = cover.bottom();
        if meta_y < area.bottom() {
            let mut line = vec![Span::styled(badge, badge_style), Span::raw(" ")];
            line.extend(clip(&title, title_width, title_style).spans);
            frame.render_widget(
                Paragraph::new(Line::from(line)),
                Rect::new(rect.x, meta_y, rect.width, 1),
            );
            app.hitboxes.add(
                Rect::new(rect.x, meta_y, 2.min(rect.width), 1),
                HitAction::ScHeart(index),
            );
        }
        if meta_y + 1 < area.bottom() {
            frame.render_widget(
                Paragraph::new(clip(
                    &card.subtitle,
                    rect.width,
                    Style::new().fg(theme::muted()),
                )),
                Rect::new(rect.x, meta_y + 1, rect.width, 1),
            );
        }
    }
}

/// Текст карточки: у трека есть сердечко, у плейлиста — значок ▤ и число треков.
struct CardText {
    title: String,
    subtitle: String,
    track_id: Option<String>,
    playlist_url: Option<String>,
    has_thumbnail: bool,
}

impl CardText {
    fn new(state: &crate::app::soundcloud::ScState, index: usize) -> Option<Self> {
        Some(match state.card(index)? {
            ScCard::Playlist(playlist) => Self {
                title: format!("▤ {}", playlist.title),
                // Карточка узкая: значок ▤ уже говорит, что это плейлист.
                subtitle: format!(
                    "{}{} · {}",
                    if playlist.album {
                        "Альбом · "
                    } else {
                        ""
                    },
                    match state.playlist_progress(&playlist.url) {
                        Some((done, total)) => format!("сохраняю {done} из {total}"),
                        None => tracks_label(playlist.track_count),
                    },
                    playlist.author
                ),
                track_id: None,
                playlist_url: Some(playlist.url.clone()),
                has_thumbnail: playlist.thumbnail.is_some(),
            },
            ScCard::Track(item) => Self {
                title: item.title.clone(),
                subtitle: match item.duration_ms {
                    Some(ms) => format!("{} · {}", item.artist, format_time_ms(ms)),
                    None => item.artist.clone(),
                },
                track_id: Some(item.id.clone()),
                playlist_url: None,
                has_thumbnail: item.thumbnail.is_some(),
            },
        })
    }
}

/// «1 трек», «3 трека», «12 треков».
pub fn tracks_label(count: u32) -> String {
    let word = match (count % 10, count % 100) {
        (1, n) if n != 11 => "трек",
        (2..=4, n) if !(12..=14).contains(&n) => "трека",
        _ => "треков",
    };
    format!("{count} {word}")
}

fn draw_placeholder(frame: &mut Frame, cover: Rect, art: Option<&AsciiFrame>, glyph: &str) {
    if let Some(art) = art {
        frame.render_widget(AsciiFrameWidget { frame: art }, cover);
        return;
    }
    let mut rows = vec![Line::default(); usize::from(cover.height)];
    rows[usize::from(cover.height / 2)] = Line::from(glyph.to_owned());
    frame.render_widget(
        Paragraph::new(rows)
            .centered()
            .style(Style::new().fg(theme::muted()).bg(theme::placeholder())),
        cover,
    );
}
