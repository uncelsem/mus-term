use crate::app::App;
use crate::app::local::{EntryStatus, LocalLocation, LocalRowKey, LocalView};
use crate::app::soundcloud::Heart;
use crate::core::types::{SourceTab, format_time_ms};
use crate::ui::hitboxes::HitAction;
use crate::ui::icons::fit_cells;
use crate::ui::theme;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph};
use unicode_width::UnicodeWidthStr;

pub fn draw(frame: &mut Frame, app: &mut App, area: Rect) {
    if app.active_tab == SourceTab::YouTube {
        super::ytm_view::draw(frame, app, area);
        return;
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Search + Sort
            Constraint::Length(1), // Thin divider
            Constraint::Min(3),    // Track / YouTube / Radio list
        ])
        .split(area);

    draw_search_and_sort(frame, app, chunks[0]);

    let divider = theme::rule(chunks[1].width as usize);
    frame.render_widget(
        Paragraph::new(divider).style(Style::default().fg(theme::line())),
        chunks[1],
    );

    match app.active_tab {
        SourceTab::Local => draw_local(frame, app, chunks[2]),
        SourceTab::YouTube => unreachable!(),
        SourceTab::Radio => draw_radio_list(frame, app, chunks[2]),
        SourceTab::SoundCloud => draw_soundcloud_list(frame, app, chunks[2]),
    }
}

fn draw_search_and_sort(frame: &mut Frame, app: &mut App, area: Rect) {
    let right_hint = match app.active_tab {
        SourceTab::Local => format!(
            "сорт: {} {}",
            app.config.sort_field.label().to_lowercase(),
            app.config.sort_dir.arrow()
        ),
        SourceTab::YouTube => unreachable!(),
        SourceTab::Radio => "enter: играть · b: ★".to_string(),
        SourceTab::SoundCloud => "enter: играть · l: ♥".to_string(),
    };
    let right_w = right_hint.width() as u16 + 1;

    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(right_w)])
        .split(area);

    app.hitboxes.add(chunks[0], HitAction::Search);
    if app.active_tab == SourceTab::Local {
        app.hitboxes.add(chunks[1], HitAction::Sort);
    }

    let placeholder = match app.active_tab {
        SourceTab::Local => "/ поиск в списке...",
        SourceTab::YouTube => "/ поиск youtube или ссылка + enter...",
        SourceTab::Radio => "/ поиск радио (жанр / url) + enter...",
        SourceTab::SoundCloud => "/ поиск soundcloud или ссылка...",
    };

    let field = app.search_field();
    let search_line = if app.search_focused {
        let (before, after) = field.visible_parts(chunks[0].width.saturating_sub(2));
        Line::from(vec![
            Span::styled(
                "/ ",
                Style::default()
                    .fg(theme::accent())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(before, Style::default().fg(theme::text())),
            Span::styled("▌", Style::default().fg(theme::accent())),
            Span::styled(after, Style::default().fg(theme::text())),
        ])
    } else if field.as_str().is_empty() {
        Line::from(Span::styled(placeholder, Style::default().fg(theme::dim())))
    } else {
        Line::from(vec![
            Span::styled("/ ", Style::default().fg(theme::accent())),
            Span::styled(field.as_str(), Style::default().fg(theme::text())),
        ])
    };

    frame.render_widget(Paragraph::new(search_line), chunks[0]);
    frame.render_widget(
        Paragraph::new(right_hint).style(Style::default().fg(theme::muted())),
        chunks[1],
    );
}

fn draw_local(frame: &mut Frame, app: &mut App, mut area: Rect) {
    const LOCAL_TAB_GAP: u16 = 3;
    let labels = LocalView::ALL.map(|view| format!("F{} {}", view.index() + 1, view.label()));
    let tabs_width = labels.iter().map(|label| label.width()).sum::<usize>()
        + labels.len().saturating_sub(1) * usize::from(LOCAL_TAB_GAP);
    let wrap = usize::from(area.width) < tabs_width && area.height > 2;
    let mut tabs = take_line(&mut area);
    let mut x = tabs.x;
    for (i, (view, label)) in LocalView::ALL.into_iter().zip(&labels).enumerate() {
        if wrap && i == 2 {
            tabs = take_line(&mut area);
            x = tabs.x;
        }
        let style = if view == app.local.view {
            Style::default()
                .fg(theme::text())
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(theme::muted())
        };
        x = draw_local_link(
            frame,
            app,
            tabs,
            x,
            label,
            style,
            Some(HitAction::LocalTab(view)),
        ) + LOCAL_TAB_GAP;
    }

    if app.local.depth() > 0 && area.height > 1 {
        let bar = take_line(&mut area);
        let crumbs = app.local_breadcrumbs();
        let mut x = bar.x;
        let style = Style::default().fg(theme::accent());
        for (i, crumb) in crumbs.iter().enumerate() {
            let remaining = crumbs.len() - i;
            let cells = usize::from(bar.right().saturating_sub(x));
            let separators = (remaining - 1).min(cells.saturating_sub(remaining));
            let width = (cells.saturating_sub(separators) / remaining).max(1);
            let clipped = truncate_width(crumb, width);
            let link = (remaining > 1).then_some(HitAction::LocalBreadcrumb(i));
            x = draw_local_link(frame, app, bar, x, &clipped, style, link);
            if separators > 0 {
                x = draw_local_link(
                    frame,
                    app,
                    bar,
                    x,
                    "›",
                    Style::default().fg(theme::dim()),
                    None,
                );
            }
        }
    }

    if area.height > 1 && matches!(app.local.location(), Some(LocalLocation::Folder(_))) {
        let line = take_line(&mut area);
        draw_local_link(
            frame,
            app,
            line,
            line.x,
            "F5 Играть папку",
            Style::default().fg(theme::accent()),
            Some(HitAction::PlayFolder),
        );
    }

    draw_local_list(frame, app, area);
}

fn take_line(area: &mut Rect) -> Rect {
    let line = Rect {
        height: area.height.min(1),
        ..*area
    };
    area.y += line.height;
    area.height -= line.height;
    line
}

fn draw_local_link(
    frame: &mut Frame,
    app: &mut App,
    bar: Rect,
    x: u16,
    label: &str,
    style: Style,
    action: Option<HitAction>,
) -> u16 {
    let label = truncate_width(label, usize::from(bar.right().saturating_sub(x)));
    let rect = Rect::new(x, bar.y, label.width() as u16, bar.height);
    if !rect.is_empty() {
        frame.render_widget(Paragraph::new(label).style(style), rect);
        if let Some(action) = action {
            app.hitboxes.add(rect, action);
        }
    }
    rect.right()
}

fn draw_local_list(frame: &mut Frame, app: &mut App, area: Rect) {
    if area.is_empty() {
        return;
    }
    if app.local_rows.is_empty() {
        let msg = if app.scanning {
            "сканируем папку с музыкой..."
        } else if !app.search_field().as_str().is_empty() {
            "ничего не найдено"
        } else {
            "треков не найдено · нажми o → c чтобы выбрать папку"
        };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(msg, Style::default().fg(theme::dim()))),
            ]),
            area,
        );
        return;
    }

    let visible_h = area.height as usize;
    if visible_h > 0 {
        if app.selected_idx < app.list_scroll {
            app.list_scroll = app.selected_idx;
        } else if app.selected_idx >= app.list_scroll + visible_h {
            app.list_scroll = app.selected_idx + 1 - visible_h;
        }
    }

    let playing_id = app.snapshot.track_id;
    let total_w = area.width as usize;

    let items: Vec<ListItem> = app
        .local_rows
        .iter()
        .skip(app.list_scroll)
        .take(visible_h.max(1))
        .enumerate()
        .map(|(offset, row)| {
            let abs_idx = app.list_scroll + offset;
            let is_selected = abs_idx == app.selected_idx;

            if let Some(t) = row.track.and_then(|id| app.local_track(id)) {
                let is_playing = playing_id == Some(t.id);
                let prefix = if is_playing {
                    "▶ "
                } else if is_selected {
                    "> "
                } else {
                    "  "
                };
                let dur = t
                    .duration_ms
                    .map(format_time_ms)
                    .unwrap_or_else(|| "--:--".to_string());
                let badge = t.quality_badge();
                let right = format!("  {badge}  {dur}");
                let right_w = right.width();
                let left_budget = total_w.saturating_sub(right_w + 2);
                let label = if row.label.is_empty() {
                    format!("{} — {}", t.artist, t.title)
                } else {
                    row.label.clone()
                };
                let truncated = truncate_width(&label, left_budget);
                let pad = left_budget.saturating_sub(truncated.width());

                let row_style = if is_selected {
                    Style::default()
                        .bg(theme::selection())
                        .fg(if is_playing {
                            theme::accent()
                        } else {
                            theme::text()
                        })
                        .add_modifier(Modifier::BOLD)
                } else if is_playing {
                    Style::default()
                        .fg(theme::accent())
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme::text())
                };

                let badge_style = if is_selected {
                    Style::default().bg(theme::selection()).fg(theme::muted())
                } else {
                    Style::default().fg(theme::dim())
                };

                ListItem::new(Line::from(vec![
                    Span::styled(prefix, row_style),
                    Span::styled(truncated, row_style),
                    Span::styled(" ".repeat(pad), row_style),
                    Span::styled(right, badge_style),
                ]))
            } else {
                let marker = match (&row.key, row.status) {
                    (_, Some(EntryStatus::Missing)) => "Нет файла · ",
                    (_, Some(EntryStatus::Unsupported)) => "Не поддерживается · ",
                    (LocalRowKey::Back, _) => "← ",
                    (LocalRowKey::Open(LocalLocation::Folder(_)), _) => "▸ ",
                    (LocalRowKey::Open(LocalLocation::Imported(_)), _) => "≡ ",
                    _ => "› ",
                };
                let color = if row.status.is_some() {
                    theme::warning()
                } else {
                    theme::accent()
                };
                let mut style = Style::default().fg(color);
                if is_selected {
                    style = style.bg(theme::selection()).add_modifier(Modifier::BOLD);
                }
                let prefix = if is_selected { "> " } else { "  " };
                let label = truncate_width(&format!("{prefix}{marker}{}", row.label), total_w);
                ListItem::new(Line::from(Span::styled(label, style)))
            }
        })
        .collect();

    let hit_area = Rect {
        height: area.height.min(items.len() as u16),
        ..area
    };
    app.hitboxes.add(hit_area, HitAction::TrackList);
    let mut state = ListState::default();
    frame.render_stateful_widget(List::new(items), area, &mut state);
}

fn draw_radio_list(frame: &mut Frame, app: &mut App, area: Rect) {
    if app.radio_stations.is_empty() {
        let msg = if app.radio_busy {
            "загружаю станции с radio-browser.info..."
        } else {
            "нажми / чтобы найти радио (lofi, rock, synthwave) или вставить прямой url"
        };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(msg, Style::default().fg(theme::dim()))),
            ]),
            area,
        );
        return;
    }

    let visible_h = area.height as usize;
    if visible_h > 0 {
        if app.radio_selected < app.radio_scroll {
            app.radio_scroll = app.radio_selected;
        } else if app.radio_selected >= app.radio_scroll + visible_h {
            app.radio_scroll = app.radio_selected + 1 - visible_h;
        }
    }

    let total_w = area.width as usize;
    let items: Vec<ListItem> = app
        .radio_stations
        .iter()
        .skip(app.radio_scroll)
        .take(visible_h.max(1))
        .enumerate()
        .map(|(off, st)| {
            let abs = app.radio_scroll + off;
            let is_sel = abs == app.radio_selected;
            let is_fav = app
                .config
                .favorite_stations
                .iter()
                .any(|f| f.uuid == st.uuid);
            let prefix = if is_fav {
                "★ "
            } else if is_sel {
                "> "
            } else {
                "  "
            };
            let right = if st.bitrate > 0 {
                format!("  {} {}k  {}", st.codec, st.bitrate, st.country)
            } else {
                format!("  {}  {}", st.codec, st.country)
            };
            let left_budget = total_w.saturating_sub(right.width() + 2);
            let truncated = truncate_width(&st.name, left_budget);
            let pad = left_budget.saturating_sub(truncated.width());

            let row_style = if is_sel {
                Style::default()
                    .bg(theme::selection())
                    .fg(theme::text())
                    .add_modifier(Modifier::BOLD)
            } else if is_fav {
                Style::default().fg(theme::accent())
            } else {
                Style::default().fg(theme::text())
            };
            let right_style = if is_sel {
                Style::default().bg(theme::selection()).fg(theme::muted())
            } else {
                Style::default().fg(theme::dim())
            };

            ListItem::new(Line::from(vec![
                Span::styled(prefix, row_style),
                Span::styled(truncated, row_style),
                Span::styled(" ".repeat(pad), row_style),
                Span::styled(right, right_style),
            ]))
        })
        .collect();

    let hit_area = Rect {
        height: area.height.min(items.len() as u16),
        ..area
    };
    app.hitboxes.add(hit_area, HitAction::TrackList);
    let mut state = ListState::default();
    frame.render_stateful_widget(List::new(items), area, &mut state);
}

/// Сердечко: ♥ / … / ♡, а в простом наборе значков * / . / o.
pub fn heart_glyph(heart: Heart, icons: crate::core::types::IconSet) -> (&'static str, Style) {
    let ascii = icons == crate::core::types::IconSet::Ascii;
    match heart {
        Heart::Saved => (
            if ascii { "*" } else { "♥" },
            Style::default()
                .fg(theme::heart())
                .add_modifier(Modifier::BOLD),
        ),
        Heart::Saving => (
            if ascii { "." } else { "…" },
            Style::default().fg(theme::warning()),
        ),
        Heart::Empty => (
            if ascii { "o" } else { "♡" },
            Style::default().fg(theme::dim()),
        ),
    }
}

fn draw_soundcloud_list(frame: &mut Frame, app: &mut App, mut area: Rect) {
    let back = app.soundcloud.can_go_back();
    // Строка заголовка с «← Назад» видна и пока плейлист загружается.
    if (back || !app.soundcloud.title.is_empty()) && area.height > 4 {
        let line = take_line(&mut area);
        let mut title_x = line.x;
        if back {
            let label = "← Назад";
            let rect = Rect::new(line.x, line.y, label.width() as u16, 1).intersection(line);
            frame.render_widget(
                Paragraph::new(label).style(Style::default().fg(theme::accent())),
                rect,
            );
            app.hitboxes.add(rect, HitAction::ScBack);
            title_x = rect.right() + 3;
        }
        let state = &app.soundcloud;
        let label = if state.busy && !state.is_empty() {
            format!("{} · обновляю…", state.title)
        } else {
            state.title.clone()
        };
        let rect = Rect::new(title_x, line.y, line.right().saturating_sub(title_x), 1);
        frame.render_widget(
            Paragraph::new(label).style(
                Style::default()
                    .fg(theme::muted())
                    .add_modifier(Modifier::BOLD),
            ),
            rect,
        );
        take_line(&mut area);
    }

    // Разделы «треки / плейлисты», когда нашлись плейлисты.
    if !app.soundcloud.playlists.is_empty() && area.height > 4 {
        use crate::app::soundcloud::ScView;
        let line = take_line(&mut area);
        let mut x = line.x;
        let tabs = [
            (ScView::Tracks, "F1 треки", app.soundcloud.tracks.len()),
            (
                ScView::Playlists,
                "F2 плейлисты",
                app.soundcloud.playlists.len(),
            ),
        ];
        for (view, label, count) in tabs {
            let text = format!("{label} {count}");
            let width = text.width() as u16;
            let rect = Rect::new(x, line.y, width, 1).intersection(line);
            let style = if app.soundcloud.view == view {
                Style::default()
                    .fg(theme::text())
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else {
                Style::default().fg(theme::muted())
            };
            frame.render_widget(Paragraph::new(text).style(style), rect);
            app.hitboxes.add(rect, HitAction::ScView(view));
            x = rect.right() + 3;
        }
        take_line(&mut area);
    }

    let state = &app.soundcloud;
    if state.is_empty() {
        let msg = if state.busy && state.title == crate::app::soundcloud::POPULAR_TITLE {
            "загружаю популярное на soundcloud…".to_string()
        } else if state.busy && back {
            "загружаю треки плейлиста…".to_string()
        } else if state.busy {
            "ищу на soundcloud…".to_string()
        } else if let Some(error) = &state.error {
            error.clone()
        } else if state.searched {
            "ничего не найдено".to_string()
        } else {
            "нажми / и введи запрос или вставь ссылку soundcloud · ♥ сохраняет трек в библиотеку"
                .to_string()
        };
        frame.render_widget(
            Paragraph::new(Span::styled(msg, Style::default().fg(theme::dim())))
                .wrap(ratatui::widgets::Wrap { trim: true }),
            area,
        );
        return;
    }
    super::sc_view::draw_grid(frame, app, area);
}

fn truncate_width(s: &str, max_w: usize) -> String {
    if max_w == 0 {
        return String::new();
    }
    if s.width() <= max_w {
        return s.to_string();
    }
    let budget = u16::try_from(max_w - 1).unwrap_or(u16::MAX);
    format!("{}…", fit_cells(s, budget))
}
