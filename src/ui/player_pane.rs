use crate::app::App;
use crate::core::queue::ytm_track_id;
use crate::core::types::{RepeatMode, TransportState, format_time_ms};
use crate::ui::hitboxes::HitAction;
use crate::ui::icons::{ControlIcons, cells};
use crate::ui::theme;
use crate::ui::{cover_pane, list_pane};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

pub fn draw(frame: &mut Frame, app: &mut App, area: Rect) {
    // Скин Winamp: окно плеера собирается из его деталей, под ним — обложка.
    if let Some(sprites) = crate::ui::winamp_player::active() {
        let buttons = cover_pane::mode_buttons(app, "Tab:вид".into());
        let modes_height = cover_pane::mode_bar_height(&buttons, area.width);
        let [modes, rest] =
            Layout::vertical([Constraint::Length(modes_height), Constraint::Min(0)]).areas(area);
        cover_pane::draw_mode_bar(frame, app, modes, &buttons);
        let window = crate::ui::winamp_player::draw(frame, app, rest, &sprites);
        let below = Rect {
            y: window.bottom().saturating_add(1),
            height: rest
                .bottom()
                .saturating_sub(window.bottom().saturating_add(1)),
            ..rest
        };
        if below.height >= 6 {
            cover_pane::draw(frame, app, below);
        }
        return;
    }
    let buttons = cover_pane::mode_buttons(app, "Tab:вид".into());
    let modes_height = cover_pane::mode_bar_height(&buttons, area.width);
    let spacer = u16::from(area.height >= 24);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(modes_height), // View and art controls
            Constraint::Min(8),               // ASCII cover art (+ optional orbit rays)
            Constraint::Length(spacer),       // Spacer
            Constraint::Length(1),            // Artist
            Constraint::Length(1),            // Title + quality badge
            Constraint::Length(spacer),       // Spacer
            Constraint::Length(1),            // Transport controls: -10  |◀  ▶/||  ▶|  +10
            Constraint::Length(spacer),       // Spacer
            Constraint::Length(1),            // Shuffle, repeat, volume
            Constraint::Length(spacer),       // Spacer
            Constraint::Length(1),            // Progress bar: 0:00 ━━●━━ 1:50
            Constraint::Length(1),            // Bottom breathing space
        ])
        .split(area);

    cover_pane::draw_mode_bar(frame, app, chunks[0], &buttons);
    cover_pane::draw(frame, app, chunks[1]);
    draw_track_info(frame, app, chunks[3], chunks[4]);
    draw_controls(frame, app, chunks[6], chunks[8]);
    draw_progress(frame, app, chunks[10]);
}

fn draw_track_info(frame: &mut Frame, app: &mut App, artist_area: Rect, title_area: Rect) {
    let (artist, title, badge) = match app.current_track() {
        Some(t) => (t.artist.clone(), t.title.clone(), t.quality_badge()),
        None => (
            "ничего не играет".to_string(),
            "выбери трек справа".to_string(),
            String::new(),
        ),
    };
    let playing = app.current_track().map(|track| track.id);
    let heart = app
        .current_soundcloud_track()
        .filter(|item| playing == Some(ytm_track_id(&item.id)))
        .map(|item| list_pane::heart_glyph(app.soundcloud.heart(&item.id), app.icon_set()));

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            artist,
            Style::default().fg(theme::muted()),
        )))
        .alignment(Alignment::Center),
        artist_area,
    );

    let mut spans = vec![Span::styled(
        title,
        Style::default()
            .fg(theme::text())
            .add_modifier(Modifier::BOLD),
    )];
    if !badge.is_empty() {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(badge, Style::default().fg(theme::muted())));
    }
    let Some((glyph, heart_style)) = heart else {
        frame.render_widget(
            Paragraph::new(Line::from(spans)).alignment(Alignment::Center),
            title_area,
        );
        return;
    };
    // Сердечко перед названием сохраняет играющий трек SoundCloud в библиотеку.
    let content = 2 + spans.iter().map(|span| span.width()).sum::<usize>();
    let free = usize::from(title_area.width).saturating_sub(content);
    let x = title_area.x + (free / 2) as u16;
    let heart_rect = Rect::new(x, title_area.y, 2, 1).intersection(title_area);
    app.hitboxes.add(heart_rect, HitAction::ScCurrentHeart);
    frame.render_widget(Paragraph::new(Span::styled(glyph, heart_style)), heart_rect);
    let rest = Rect {
        x: heart_rect.right(),
        width: title_area.right().saturating_sub(heart_rect.right()),
        ..title_area
    };
    frame.render_widget(Paragraph::new(Line::from(spans)), rest);
}

fn draw_controls(frame: &mut Frame, app: &mut App, btn_area: Rect, aux_area: Rect) {
    let icons = ControlIcons::for_set(app.icon_set());
    let is_playing = app.snapshot.state == TransportState::Playing;
    let play_glyph = if is_playing {
        icons.pause.as_str()
    } else {
        icons.play.as_str()
    };

    // Clean borderless CLI controls, evenly spaced and centered
    let w_seek = cells("-10") + 2;
    let w_prev = cells(&icons.previous) + 2;
    let w_next = cells(&icons.next) + 2;
    let w_play = cells(&icons.play).max(cells(&icons.pause)) + 2;
    let gap: u16 = 2;
    let total_w = 2 * w_seek + w_prev + w_play + w_next + 4 * gap;
    let left_pad = btn_area.width.saturating_sub(total_w) / 2;

    let btns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(left_pad),
            Constraint::Length(w_seek), // -10
            Constraint::Length(gap),
            Constraint::Length(w_prev), // |◀
            Constraint::Length(gap),
            Constraint::Length(w_play), // ▶ / ||
            Constraint::Length(gap),
            Constraint::Length(w_next), // ▶|
            Constraint::Length(gap),
            Constraint::Length(w_seek), // +10
            Constraint::Min(0),
        ])
        .split(btn_area);

    app.hitboxes.add(btns[1], HitAction::Back10);
    app.hitboxes.add(btns[3], HitAction::Previous);
    app.hitboxes.add(btns[5], HitAction::PlayPause);
    app.hitboxes.add(btns[7], HitAction::Next);
    app.hitboxes.add(btns[9], HitAction::Forward10);

    let normal = Style::default().fg(theme::text());
    let primary = Style::default()
        .fg(theme::text())
        .add_modifier(Modifier::BOLD);

    frame.render_widget(
        Paragraph::new("-10")
            .style(normal)
            .alignment(Alignment::Center),
        btns[1],
    );
    frame.render_widget(
        Paragraph::new(icons.previous.as_str())
            .style(normal)
            .alignment(Alignment::Center),
        btns[3],
    );
    frame.render_widget(
        Paragraph::new(play_glyph)
            .style(primary)
            .alignment(Alignment::Center),
        btns[5],
    );
    frame.render_widget(
        Paragraph::new(icons.next.as_str())
            .style(normal)
            .alignment(Alignment::Center),
        btns[7],
    );
    frame.render_widget(
        Paragraph::new("+10")
            .style(normal)
            .alignment(Alignment::Center),
        btns[9],
    );

    draw_aux_controls(frame, app, aux_area, &icons);
}

const AUX_GAP: u16 = 2;

/// Ширина ползунка громкости в ячейках.
pub const VOLUME_SLIDER: u16 = 12;

fn aux_base_width(icons: &ControlIcons) -> u16 {
    icons.aux_widths().into_iter().sum::<u16>() + 2 * AUX_GAP
}

/// Ширина строки с перемешиванием, повтором, громкостью и её ползунком.
pub fn aux_controls_width(icons: &ControlIcons) -> u16 {
    aux_base_width(icons) + 1 + VOLUME_SLIDER
}

/// Полоска громкости: заполненная часть, бегунок и остаток.
pub fn volume_bar(width: u16, volume: f32) -> Line<'static> {
    let width = usize::from(width.max(1));
    let knob = (volume.clamp(0.0, 1.0) * (width - 1) as f32).round() as usize;
    let accent = Style::default().fg(theme::accent());
    Line::from(vec![
        Span::styled(theme::bar_fill(knob), accent),
        Span::styled(theme::knob(), accent.add_modifier(Modifier::BOLD)),
        Span::styled(
            theme::bar_empty(width - 1 - knob),
            Style::default().fg(theme::line()),
        ),
    ])
}

/// Громкость для точки на ползунке: левая ячейка — 0%, правая — 100%.
pub fn volume_at(rect: Rect, column: u16) -> f32 {
    let offset = column
        .saturating_sub(rect.x)
        .min(rect.width.saturating_sub(1));
    f32::from(offset) / f32::from(rect.width.saturating_sub(1).max(1))
}

pub fn draw_aux_controls(frame: &mut Frame, app: &mut App, aux_area: Rect, icons: &ControlIcons) {
    let base = aux_base_width(icons);
    if aux_area.width < base || aux_area.height == 0 {
        return;
    }
    // Ползунок появляется, только когда для него хватает места.
    let slider = aux_area.width >= aux_controls_width(icons);
    let aux_total = if slider {
        aux_controls_width(icons)
    } else {
        base
    };
    let vol_pct = (app.config.volume.clamp(0.0, 1.0) * 100.0).round() as u32;
    let [shuf_w, rep_w, vol_w] = icons.aux_widths();
    let aux_pad = aux_area.width.saturating_sub(aux_total) / 2;

    let aux = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(aux_pad),
            Constraint::Length(shuf_w),
            Constraint::Length(AUX_GAP),
            Constraint::Length(rep_w),
            Constraint::Length(AUX_GAP),
            Constraint::Length(vol_w),
            Constraint::Length(u16::from(slider)),
            Constraint::Length(if slider { VOLUME_SLIDER } else { 0 }),
            Constraint::Min(0),
        ])
        .split(aux_area);

    app.hitboxes.add(aux[1], HitAction::Shuffle);
    app.hitboxes.add(aux[3], HitAction::Repeat);
    app.hitboxes.add(aux[5], HitAction::Volume);
    if slider {
        app.hitboxes.add(aux[7], HitAction::VolumeSlider);
        frame.render_widget(
            Paragraph::new(volume_bar(aux[7].width, app.config.volume)),
            aux[7],
        );
    }

    let dim = Style::default().fg(theme::dim());
    let active = Style::default()
        .fg(theme::accent())
        .add_modifier(Modifier::BOLD);

    let shuf_style = if app.config.shuffle { active } else { dim };
    let rep_style = if app.config.repeat == RepeatMode::Off {
        dim
    } else {
        active
    };

    frame.render_widget(
        Paragraph::new(icons.shuffle(app.config.shuffle))
            .style(shuf_style)
            .alignment(Alignment::Center),
        aux[1],
    );
    frame.render_widget(
        Paragraph::new(icons.repeat(app.config.repeat))
            .style(rep_style)
            .alignment(Alignment::Center),
        aux[3],
    );
    frame.render_widget(
        Paragraph::new(icons.volume(vol_pct))
            .style(Style::default().fg(theme::muted()))
            .alignment(Alignment::Center),
        aux[5],
    );
}

fn draw_progress(frame: &mut Frame, app: &mut App, area: Rect) {
    let pos_ms = app.snapshot.position_ms;
    let dur_ms = app.snapshot.duration_ms.unwrap_or(0);
    let left_txt = format!("{} ", format_time_ms(pos_ms));
    let right_txt = format!(" {}", format_time_ms(dur_ms));

    let lw = cells(&left_txt);
    let rw = cells(&right_txt);
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(lw),
            Constraint::Min(4),
            Constraint::Length(rw),
        ])
        .split(area);

    app.hitboxes.add(chunks[1], HitAction::Progress);

    let time_style = Style::default().fg(theme::muted());
    frame.render_widget(Paragraph::new(left_txt).style(time_style), chunks[0]);
    frame.render_widget(Paragraph::new(right_txt).style(time_style), chunks[2]);

    let bar_w = chunks[1].width as usize;
    if bar_w == 0 {
        return;
    }
    let ratio = if dur_ms > 0 {
        (pos_ms as f64 / dur_ms as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let knob = ((bar_w.saturating_sub(1)) as f64 * ratio).round() as usize;
    let filled = theme::bar_fill(knob);
    let rest = theme::bar_empty(bar_w.saturating_sub(knob + 1));

    let line = Line::from(vec![
        Span::styled(filled, Style::default().fg(theme::text())),
        Span::styled(
            theme::knob(),
            Style::default()
                .fg(theme::accent())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(rest, Style::default().fg(theme::line())),
    ]);
    frame.render_widget(Paragraph::new(line), chunks[1]);
}
