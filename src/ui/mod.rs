pub mod art_widget;
pub mod clipboard;
mod compact_player;
pub mod cover_pane;
pub mod customize;
pub mod hitboxes;
pub mod icons;
pub mod input;
pub mod keybinds;
pub mod keymap;
pub mod list_pane;
pub mod player_pane;
pub(crate) mod sc_view;
pub mod settings;
pub mod terminal_graphics;
pub mod text_input;
pub mod theme;
pub mod wallpaper;
pub mod winamp_desk;
pub mod winamp_player;
pub mod winamp_skin;
mod ytm_account;
mod ytm_view;
pub mod zen_view;

use crate::app::App;
use crate::core::types::{PlayerView, SourceTab};
use hitboxes::HitAction;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};

pub fn draw(frame: &mut Frame, app: &mut App) {
    let full = frame.area();
    let layout = theme::layout();
    theme::set_ascii(app.icon_set() == crate::core::types::IconSet::Ascii);
    app.hitboxes.begin_frame(full, app.has_modal());
    let context = terminal_graphics::FrameContext {
        area: full,
        tab: app.active_tab,
        view: app.view_mode,
        ytm: app.showing_ytm(),
        palette: app.config.glyph_palette,
    };
    let modal = app.has_modal();
    app.graphics.begin_frame(context, modal);
    // Скин со своим фоном закрашивает всё окно; остальные виджеты рисуют поверх.
    if let Some(background) = theme::background() {
        frame.render_widget(
            ratatui::widgets::Block::new().style(Style::new().bg(background).fg(theme::text())),
            full,
        );
    }
    let winamp = (app.view_mode == PlayerView::Split)
        .then(winamp_player::active)
        .flatten();
    if let Some(sprites) = winamp {
        // Скин Winamp: весь экран — его окна, внизу строка подсказок.
        let footer_height = u16::from(layout.show_footer);
        let [desk, footer_area] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(footer_height)]).areas(full);
        if app.active_tab != SourceTab::YouTube {
            app.ytm.thumbnails.visible(&[], &[], false);
        }
        if app.active_tab != SourceTab::SoundCloud {
            app.soundcloud.thumbnails.visible(&[], &[], false);
        }
        set_text_only(true);
        winamp_desk::draw(frame, app, desk, &sprites);
        set_text_only(false);
        if layout.show_footer {
            theme::enter_panel(theme::Panel::Footer, frame.buffer_mut(), footer_area);
            draw_footer(frame, app, footer_area);
            theme::leave_panel();
        }
        draw_overlays(frame, app, full);
        return;
    }
    // Рамка вокруг всего окна (скин → «Раскладка»).
    let area = match layout.frame.border_type() {
        Some(border) if full.width > 30 && full.height > 12 => {
            let block = ratatui::widgets::Block::bordered()
                .border_type(border)
                .border_style(Style::new().fg(theme::line()))
                .title(Span::styled(
                    " mus-term ",
                    Style::new()
                        .fg(theme::accent())
                        .add_modifier(Modifier::BOLD),
                ));
            let inner = block.inner(full);
            frame.render_widget(block, full);
            inner
        }
        _ => full,
    };
    let header_height = u16::from(layout.show_tabs);
    let [header, body] =
        Layout::vertical([Constraint::Length(header_height), Constraint::Min(0)]).areas(area);
    if layout.show_tabs && (app.view_mode == PlayerView::Split || app.showing_ytm()) {
        theme::enter_panel(theme::Panel::Tabs, frame.buffer_mut(), header);
        draw_source_header(frame, app, header);
        theme::leave_panel();
    }
    if app.view_mode != PlayerView::Split || app.active_tab != SourceTab::YouTube {
        app.ytm.thumbnails.visible(&[], &[], false);
    }
    if app.view_mode != PlayerView::Split || app.active_tab != SourceTab::SoundCloud {
        app.soundcloud.thumbnails.visible(&[], &[], false);
    }
    if app.showing_ytm() {
        let [content, player] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(3)]).areas(body);
        theme::enter_panel(theme::Panel::List, frame.buffer_mut(), content);
        ytm_view::draw(frame, app, content);
        theme::enter_panel(theme::Panel::Player, frame.buffer_mut(), player);
        compact_player::draw(frame, app, player);
        theme::leave_panel();
    } else {
        let footer_height = u16::from(layout.show_footer);
        let root_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(10),               // Main content
                Constraint::Length(footer_height), // Thin divider
                Constraint::Length(footer_height), // Status / key hints
            ])
            .split(body);

        let main_area = root_chunks[0];
        let sep_area = root_chunks[1];
        let footer_area = root_chunks[2];

        if app.view_mode != PlayerView::Split {
            theme::enter_panel(theme::Panel::Player, frame.buffer_mut(), main_area);
            zen_view::draw(frame, app, main_area);
            theme::leave_panel();
        } else {
            // Плеер и список; ширина, сторона, поля и разделитель — из скина.
            let player = Constraint::Percentage(layout.player_width);
            let list = Constraint::Min(20);
            let (first, second) = if layout.player_right {
                (list, player)
            } else {
                (player, list)
            };
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Length(layout.margin),
                    first,
                    Constraint::Length(3), // Вертикальный разделитель
                    second,
                    Constraint::Length(layout.margin),
                ])
                .split(main_area);
            let (player_area, list_area) = if layout.player_right {
                (cols[3], cols[1])
            } else {
                (cols[1], cols[3])
            };

            theme::enter_panel(theme::Panel::Player, frame.buffer_mut(), player_area);
            player_pane::draw(frame, app, player_area);
            theme::leave_panel();

            let divider = format!(" {} ", theme::divider());
            let vlines: Vec<Line> = (0..cols[2].height)
                .map(|_| {
                    Line::from(Span::styled(
                        divider.clone(),
                        Style::default().fg(theme::line()),
                    ))
                })
                .collect();
            frame.render_widget(Paragraph::new(vlines), cols[2]);

            theme::enter_panel(theme::Panel::List, frame.buffer_mut(), list_area);
            list_pane::draw(frame, app, list_area);
            theme::leave_panel();
        }

        if layout.show_footer {
            // Subtle horizontal separator above footer
            let hline = theme::rule(sep_area.width as usize);
            frame.render_widget(
                Paragraph::new(hline).style(Style::default().fg(theme::line())),
                sep_area,
            );
            theme::enter_panel(theme::Panel::Footer, frame.buffer_mut(), footer_area);
            draw_footer(frame, app, footer_area);
            theme::leave_panel();
        } else if status_text(app).is_some() && main_area.height > 0 {
            // Без строки подсказок сообщения всё равно видны — поверх нижней строки.
            let last = Rect {
                y: main_area.bottom() - 1,
                height: 1,
                ..main_area
            };
            let background = theme::background().unwrap_or(ratatui::style::Color::Reset);
            frame.render_widget(Paragraph::new("").style(Style::new().bg(background)), last);
            draw_footer(frame, app, last);
        }
    }

    draw_overlays(frame, app, full);
}

thread_local! {
    static TEXT_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Режим Winamp: у песен в списках нет картинок, только текст.
pub fn set_text_only(on: bool) {
    TEXT_ONLY.with(|flag| flag.set(on));
}

pub fn text_only() -> bool {
    TEXT_ONLY.with(std::cell::Cell::get)
}

static BASIC_COLORS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Консоль без escape-последовательностей (Windows XP, 2000) знает только 16
/// цветов: остальные она показала бы чёрными, поэтому кадр к ним приводится.
pub fn set_basic_colors(on: bool) {
    BASIC_COLORS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Ближайший из 16 цветов консоли.
fn basic_color(color: ratatui::style::Color) -> ratatui::style::Color {
    use ratatui::style::Color;
    let rgb = match color {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::Indexed(index) if index < 16 => {
            return [
                Color::Black,
                Color::Red,
                Color::Green,
                Color::Yellow,
                Color::Blue,
                Color::Magenta,
                Color::Cyan,
                Color::Gray,
                Color::DarkGray,
                Color::LightRed,
                Color::LightGreen,
                Color::LightYellow,
                Color::LightBlue,
                Color::LightMagenta,
                Color::LightCyan,
                Color::White,
            ][usize::from(index)];
        }
        Color::Indexed(index) if index >= 232 => {
            let level = 8 + (index - 232) * 10;
            (level, level, level)
        }
        Color::Indexed(index) => {
            let cube = index - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            (level(cube / 36), level(cube / 6 % 6), level(cube % 6))
        }
        other => return other,
    };
    // Цвета классической консоли Windows.
    const PALETTE: [(Color, (u8, u8, u8)); 16] = [
        (Color::Black, (0, 0, 0)),
        (Color::Red, (128, 0, 0)),
        (Color::Green, (0, 128, 0)),
        (Color::Yellow, (128, 128, 0)),
        (Color::Blue, (0, 0, 128)),
        (Color::Magenta, (128, 0, 128)),
        (Color::Cyan, (0, 128, 128)),
        (Color::Gray, (192, 192, 192)),
        (Color::DarkGray, (128, 128, 128)),
        (Color::LightRed, (255, 0, 0)),
        (Color::LightGreen, (0, 255, 0)),
        (Color::LightYellow, (255, 255, 0)),
        (Color::LightBlue, (0, 0, 255)),
        (Color::LightMagenta, (255, 0, 255)),
        (Color::LightCyan, (0, 255, 255)),
        (Color::White, (255, 255, 255)),
    ];
    let distance = |(r, g, b): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        d(r, rgb.0) * 3 + d(g, rgb.1) * 4 + d(b, rgb.2) * 2
    };
    PALETTE
        .iter()
        .min_by_key(|(_, value)| distance(*value))
        .map_or(color, |(named, _)| *named)
}

/// Картинка-фон и окна поверх всего.
fn draw_overlays(frame: &mut Frame, app: &mut App, full: Rect) {
    // Картинка-фон скина ложится под всё, у чего нет своего фона; окна поверх — без неё.
    let images = app.graphics.placement_rects();
    wallpaper::paint(frame.buffer_mut(), full, &images);

    let area = full;
    if app.ytm.account.dialog.is_some() {
        ytm_account::draw(frame, app, area);
    } else if app.show_folder_picker {
        draw_folder_picker(frame, app, area);
    } else if app.show_settings {
        settings::draw_settings_overlay(frame, app, area);
    } else if app.show_help {
        draw_help_overlay(frame, area, app.active_tab);
    }
    if app.customize.is_some() {
        customize::draw(frame, app, area);
    }
    if BASIC_COLORS.load(std::sync::atomic::Ordering::Relaxed) {
        for cell in frame.buffer_mut().content.iter_mut() {
            cell.fg = basic_color(cell.fg);
            cell.bg = basic_color(cell.bg);
        }
    }
}

fn draw_source_header(frame: &mut Frame, app: &mut App, area: Rect) {
    let dim = Style::new().fg(theme::muted());
    // В узком окне (плейлист Winamp, маленький терминал) — короткие подписи.
    let tabs = if area.width >= 48 {
        [
            (SourceTab::Local, "1 локальные", 0),
            (SourceTab::YouTube, "2 youtube", 14),
            (SourceTab::Radio, "3 радио", 26),
            (SourceTab::SoundCloud, "4 soundcloud", 36),
        ]
    } else {
        [
            (SourceTab::Local, "1 лок", 0),
            (SourceTab::YouTube, "2 yt", 7),
            (SourceTab::Radio, "3 радио", 13),
            (SourceTab::SoundCloud, "4 sc", 22),
        ]
    };
    for (tab, label, offset) in tabs {
        let rect = Rect::new(
            area.x.saturating_add(offset),
            area.y,
            icons::cells(label),
            1,
        )
        .intersection(area);
        let style = if app.active_tab == tab {
            Style::new()
                .fg(theme::text())
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            dim
        };
        frame.render_widget(Paragraph::new(label).style(style), rect);
        app.hitboxes.add(rect, HitAction::Tab(tab));
    }

    let count = match app.active_tab {
        SourceTab::Local if app.scanning => format!("Скан: {}…", app.scanned_count),
        SourceTab::Local => app.visible_ids.len().to_string(),
        SourceTab::YouTube
            if app.ytm.current.status == crate::core::ytm::model::YtmShelfStatus::Loading =>
        {
            "Загрузка…".into()
        }
        SourceTab::YouTube => app.ytm.current.grid_len().to_string(),
        SourceTab::Radio if app.radio_busy => "Загрузка…".into(),
        SourceTab::Radio => app.radio_stations.len().to_string(),
        SourceTab::SoundCloud if app.soundcloud.busy => "Поиск…".into(),
        SourceTab::SoundCloud => app.soundcloud.len().to_string(),
    };
    let width = icons::cells(&count);
    let (_, last, offset) = tabs[3];
    let used = offset + icons::cells(last) + 2;
    if area.width >= used.saturating_add(width) {
        let rect = Rect::new(area.right() - width, area.y, width, area.height);
        frame.render_widget(Paragraph::new(count).style(dim), rect);
    }
}

fn status_text(app: &App) -> Option<&str> {
    app.config_save_error
        .as_deref()
        .or_else(|| app.status_msg.as_ref().map(|(message, _)| message.as_str()))
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let status = status_text(app);
    let text = if let Some(msg) = status {
        Line::from(vec![
            Span::styled(
                "  ! ",
                Style::default()
                    .fg(theme::warning())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(msg, Style::default().fg(theme::warning())),
        ])
    } else {
        let out_info = app
            .snapshot
            .output_format
            .as_ref()
            .map(|o| {
                format!(
                    "{} · {:.1}kHz",
                    o.device_name,
                    o.sample_rate as f32 / 1000.0
                )
            })
            .unwrap_or_else(|| {
                #[cfg(windows)]
                {
                    "WASAPI".to_string()
                }
                #[cfg(not(windows))]
                {
                    "ALSA".to_string()
                }
            });
        use keybinds::{Action, label};
        let key = Style::default().fg(theme::text());
        let dim = Style::default().fg(theme::dim());
        // Подписи показывают клавиши с учётом переназначения в меню `T`.
        let pair = |a: Action, b: Action| format!("{}/{}", label(a), label(b));
        Line::from(vec![
            Span::styled(format!("  {}", label(Action::PlayPause)), key),
            Span::styled(" пауза  ", dim),
            Span::styled(pair(Action::SeekBack, Action::SeekForward), key),
            Span::styled(" ±10с  ", dim),
            Span::styled(pair(Action::Next, Action::Previous), key),
            Span::styled(" трек  ", dim),
            Span::styled(label(Action::View), key),
            Span::styled(" вид  ", dim),
            Span::styled(label(Action::Customize), key),
            Span::styled(" скин  ", dim),
            Span::styled(label(Action::Search), key),
            Span::styled(" поиск  ", dim),
            Span::styled(label(Action::Settings), key),
            Span::styled(" настр  ", dim),
            Span::styled(label(Action::Help), key),
            Span::styled(" справка  ", dim),
            Span::styled(label(Action::Quit), key),
            Span::styled(" выход   ", dim),
            Span::styled(out_info, dim),
        ])
    };
    frame.render_widget(Paragraph::new(text), area);
}

fn draw_help_overlay(frame: &mut Frame, area: Rect, tab: SourceTab) {
    let popup = centered_rect(64, 68, area);
    frame.render_widget(Clear, popup);
    let rule = theme::rule(popup.width as usize);
    let dim = Style::default().fg(theme::dim());
    let key = Style::default()
        .fg(theme::text())
        .add_modifier(Modifier::BOLD);

    let lines = vec![
        Line::from(Span::styled(&rule, dim)),
        Line::from(Span::styled("  mus-term — управление", key)),
        Line::from(Span::styled(&rule, dim)),
        Line::from(""),
        if tab == SourceTab::YouTube {
            Line::from("  F1–F4  Главная / Навигатор / Библиотека / Лайки")
        } else {
            Line::from("  1 / 2 / 3 / 4     локальные / youtube / радио / soundcloud")
        },
        Line::from("  enter / 2×клик    воспроизвести выбранный трек"),
        Line::from("  space             пауза / продолжить"),
        Line::from("  ← / →             перемотка −10с / +10с (или клик по полосе)"),
        Line::from("  n / p             следующий / предыдущий трек"),
        Line::from("  - / +  ([ / ])    громкость −5% / +5%"),
        Line::from("  ↑ / ↓  (j / k)    навигация по списку (и колесо мыши)"),
        Line::from("  / или .           поиск (esc — выход)"),
        Line::from("  s / shift+s       сменить сортировку / направление"),
        Line::from("  z / r             перемешивание / повтор"),
        Line::from("  x                 плавный переход: выкл / 3 / 6 / 10 с"),
        Line::from("  w                 радио по треку: после него похожие, без конца"),
        Line::from(
            "  t                 скин: Терминал / Классика / Оранж / Неон / Бумага / Моно / свои",
        ),
        Line::from("  tab / f           сменить вид плеера (esc — Split)"),
        Line::from("  клик по «вид»     сменить вид плеера"),
        Line::from("  v / g / e         обложка · ASCII/Pixel/HD · визуализатор"),
        Line::from("  h / р              руки в Zen с обложкой по центру"),
        Line::from("  d / b / i         скачать с youtube / ★ радио / установить yt-dlp"),
        Line::from("  l / клик по ♥     сохранить трек или весь плейлист (♥ ещё раз — удалить)"),
        Line::from("  delete ×2         удалить выбранный трек с диска"),
        Line::from("  backspace         назад из плейлиста soundcloud"),
        #[cfg(windows)]
        Line::from("  o                 настройки (выбор ЦАП / WASAPI Shared & Exclusive)"),
        #[cfg(not(windows))]
        Line::from("  o                 настройки (выбор ЦАП / ALSA & PipeWire)"),
        Line::from("  ? / , / esc       закрыть справку"),
        Line::from("  q                 выход"),
        Line::from(""),
        Line::from(Span::styled(&rule, dim)),
    ];
    let p = Paragraph::new(lines).wrap(Wrap { trim: false });
    frame.render_widget(p, popup);
}

fn draw_folder_picker(frame: &mut Frame, app: &App, area: Rect) {
    let popup = centered_rect(72, 62, area);
    frame.render_widget(Clear, popup);
    let rule = theme::rule(popup.width as usize);
    let dim = Style::default().fg(theme::dim());
    let key = Style::default()
        .fg(theme::text())
        .add_modifier(Modifier::BOLD);
    let (before, after) = app
        .folder_input
        .visible_parts(popup.width.saturating_sub(4));

    let mut lines = vec![
        Line::from(Span::styled(&rule, dim)),
        Line::from(Span::styled("  выбор папки с музыкой", key)),
        Line::from(Span::styled(&rule, dim)),
        Line::from(""),
        Line::from(Span::styled(
            "  введи или вставь путь (ctrl+v) и нажми enter — или выбери ниже (↑/↓):",
            dim,
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "  > ",
                Style::default()
                    .fg(theme::accent())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(before, Style::default().fg(theme::text())),
            Span::styled("▌", Style::default().fg(theme::accent())),
            Span::styled(after, Style::default().fg(theme::text())),
        ]),
        Line::from(""),
    ];

    if !app.folder_presets.is_empty() {
        lines.push(Line::from(Span::styled("  быстрый выбор:", dim)));
        for (i, (label, _)) in app.folder_presets.iter().enumerate() {
            let is_sel = i == app.folder_preset_idx;
            let prefix = if is_sel { "  ▸ " } else { "    " };
            let st = if is_sel {
                Style::default()
                    .bg(theme::selection())
                    .fg(theme::accent())
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::text())
            };
            lines.push(Line::from(Span::styled(format!("{prefix}{label}"), st)));
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  enter: открыть папку · ↑/↓: выбрать из списка · esc: закрыть (можно слушать youtube/радио)",
        dim,
    )));
    lines.push(Line::from(Span::styled(&rule, dim)));

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), popup);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vert[1])[1]
}

#[cfg(test)]
mod basic_color_tests {
    use super::basic_color;
    use ratatui::style::Color;

    #[test]
    fn rgb_becomes_the_nearest_console_color() {
        assert_eq!(basic_color(Color::Rgb(250, 10, 10)), Color::LightRed);
        assert_eq!(basic_color(Color::Rgb(20, 20, 20)), Color::Black);
        assert_eq!(basic_color(Color::Rgb(120, 40, 140)), Color::Magenta);
        assert_eq!(basic_color(Color::Indexed(4)), Color::Blue);
        assert_eq!(basic_color(Color::Reset), Color::Reset);
    }
}
