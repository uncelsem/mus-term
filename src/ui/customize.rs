//! Меню кастомизации (`T`): скин, каждый цвет и символ интерфейса, вид плеера.
//!
//! Панель стоит у правого края, поэтому плеер за ней виден целиком и каждое
//! изменение сразу видно вживую. Свои правки сохраняются скином «Свой» в папку
//! `skins` и запоминаются в настройках.

use crate::app::App;
use crate::ui::hitboxes::{HitAction, HitLayer};
use crate::ui::text_input::TextField;
use crate::ui::theme::{self, Skin};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

/// Имя скина, в который складываются правки из меню.
pub const CUSTOM_NAME: &str = "Свой";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Background,
    Text,
    Muted,
    Dim,
    Line,
    Selection,
    Accent,
    AccentAlt,
    Warning,
    Heart,
    AccentYtm,
    AccentSc,
}

impl Role {
    const ALL: [Role; 12] = [
        Role::Background,
        Role::Text,
        Role::Muted,
        Role::Dim,
        Role::Line,
        Role::Selection,
        Role::Accent,
        Role::AccentAlt,
        Role::Warning,
        Role::Heart,
        Role::AccentYtm,
        Role::AccentSc,
    ];

    fn label(self) -> &'static str {
        match self {
            Role::Background => "Фон окна",
            Role::Text => "Текст",
            Role::Muted => "Второстепенный текст",
            Role::Dim => "Приглушённый текст",
            Role::Line => "Линии и пустые полосы",
            Role::Selection => "Выделение",
            Role::Accent => "Акцент",
            Role::AccentAlt => "Второй акцент",
            Role::Warning => "Предупреждения",
            Role::Heart => "Сердечко",
            Role::AccentYtm => "Акцент YouTube",
            Role::AccentSc => "Акцент SoundCloud",
        }
    }

    fn get(self, skin: &Skin) -> Color {
        match self {
            Role::Background => skin.background.unwrap_or(Color::Reset),
            Role::Text => skin.text,
            Role::Muted => skin.muted,
            Role::Dim => skin.dim,
            Role::Line => skin.line,
            Role::Selection => skin.selection,
            Role::Accent => skin.accent,
            Role::AccentAlt => skin.accent_alt,
            Role::Warning => skin.warning,
            Role::Heart => skin.heart,
            Role::AccentYtm => skin.accent_ytm,
            Role::AccentSc => skin.accent_sc,
        }
    }

    fn set(self, skin: &mut Skin, color: Color) {
        match self {
            Role::Background => skin.background = (color != Color::Reset).then_some(color),
            Role::Text => skin.text = color,
            Role::Muted => skin.muted = color,
            Role::Dim => skin.dim = color,
            Role::Line => skin.line = color,
            Role::Selection => {
                skin.selection = color;
                skin.placeholder = color;
            }
            Role::Accent => skin.accent = color,
            Role::AccentAlt => skin.accent_alt = color,
            Role::Warning => skin.warning = color,
            Role::Heart => skin.heart = color,
            Role::AccentYtm => skin.accent_ytm = color,
            Role::AccentSc => skin.accent_sc = color,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Glyph {
    Fill,
    Empty,
    Knob,
    Rule,
}

impl Glyph {
    const ALL: [Glyph; 4] = [Glyph::Fill, Glyph::Empty, Glyph::Knob, Glyph::Rule];

    fn label(self) -> &'static str {
        match self {
            Glyph::Fill => "Полоса: заполнено",
            Glyph::Empty => "Полоса: пусто",
            Glyph::Knob => "Ползунок",
            Glyph::Rule => "Разделитель",
        }
    }

    fn choices(self) -> &'static [&'static str] {
        match self {
            Glyph::Fill => &["━", "═", "█", "▬", "■", "▓", "=", "#", "─"],
            Glyph::Empty => &["─", "┄", "░", "·", "-", " ", "═", "▒"],
            Glyph::Knob => &["●", "◆", "◉", "■", "▐", "█", "♦", "O", "|"],
            Glyph::Rule => &["─", "═", "━", "┄", "-", "·", "~"],
        }
    }

    fn slot(self, skin: &mut Skin) -> &mut String {
        match self {
            Glyph::Fill => &mut skin.bar_fill,
            Glyph::Empty => &mut skin.bar_empty,
            Glyph::Knob => &mut skin.knob,
            Glyph::Rule => &mut skin.rule,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewOption {
    PlayerView,
    Cover,
    CoverGlyphs,
    Visualizer,
    Icons,
    Hands,
    Crossfade,
}

impl ViewOption {
    const ALL: [ViewOption; 7] = [
        ViewOption::PlayerView,
        ViewOption::Cover,
        ViewOption::CoverGlyphs,
        ViewOption::Visualizer,
        ViewOption::Icons,
        ViewOption::Hands,
        ViewOption::Crossfade,
    ];

    fn label(self) -> &'static str {
        match self {
            ViewOption::PlayerView => "Вид плеера",
            ViewOption::Cover => "Обложка",
            ViewOption::CoverGlyphs => "Символы обложки",
            ViewOption::Visualizer => "Визуализатор",
            ViewOption::Icons => "Значки",
            ViewOption::Hands => "Руки в Zen",
            ViewOption::Crossfade => "Плавный переход",
        }
    }

    fn value(self, app: &App) -> String {
        match self {
            ViewOption::PlayerView => app.view_mode.label().into(),
            ViewOption::Cover => app.config.cover_mode.label().into(),
            ViewOption::CoverGlyphs => app.config.glyph_palette.label().into(),
            ViewOption::Visualizer => app.config.visualizer_mode.label().into(),
            ViewOption::Icons => match app.config.icon_set {
                crate::core::types::IconSet::Ascii => "простые".into(),
                _ => "Unicode".into(),
            },
            ViewOption::Hands => if app.config.zen_hands {
                "вкл"
            } else {
                "выкл"
            }
            .into(),
            ViewOption::Crossfade => match app.config.crossfade_secs {
                0 => "выкл".into(),
                s => format!("{s} с"),
            },
        }
    }

    fn cycle(self, app: &mut App) {
        match self {
            ViewOption::PlayerView => app.cycle_player_view(),
            ViewOption::Cover => app.cycle_cover_mode(),
            ViewOption::CoverGlyphs => app.cycle_glyph_palette(),
            ViewOption::Visualizer => app.cycle_visualizer_mode(),
            ViewOption::Icons => app.toggle_icon_set(),
            ViewOption::Hands => app.toggle_zen_hands(),
            ViewOption::Crossfade => app.cycle_crossfade(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Section(&'static str),
    Preset,
    Color(Role),
    Glyph(Glyph),
    View(ViewOption),
    Save,
    Reset,
    Close,
}

impl Row {
    fn selectable(self) -> bool {
        !matches!(self, Row::Section(_))
    }
}

fn rows() -> Vec<Row> {
    let mut rows = vec![Row::Section("Скин"), Row::Preset, Row::Section("Цвета")];
    rows.extend(Role::ALL.map(Row::Color));
    rows.push(Row::Section("Символы"));
    rows.extend(Glyph::ALL.map(Row::Glyph));
    rows.push(Row::Section("Вид"));
    rows.extend(ViewOption::ALL.map(Row::View));
    rows.push(Row::Section(""));
    rows.extend([Row::Save, Row::Reset, Row::Close]);
    rows
}

/// Цвета, по которым ходят стрелки: цвета терминала и подобранные RGB.
fn palette() -> Vec<Color> {
    let mut colors = vec![
        Color::Reset,
        Color::Black,
        Color::DarkGray,
        Color::Gray,
        Color::White,
        Color::Red,
        Color::LightRed,
        Color::Green,
        Color::LightGreen,
        Color::Yellow,
        Color::LightYellow,
        Color::Blue,
        Color::LightBlue,
        Color::Magenta,
        Color::LightMagenta,
        Color::Cyan,
        Color::LightCyan,
    ];
    colors.extend(
        [
            0x0d0221, 0x14161f, 0x1b2130, 0x22232a, 0x2b3447, 0x3a3f55, 0x5d6577, 0x9aa3b5,
            0xd8d8d8, 0xf4efe6, 0xff2a6d, 0xff5c5c, 0xff8c1a, 0xffd166, 0x3ee03e, 0x4fd1c5,
            0x05d9e8, 0x4f8cff, 0xa66cff, 0xf687b3,
        ]
        .map(|v: u32| Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
    );
    colors
}

fn color_name(color: Color) -> String {
    match color {
        Color::Reset => "терминал".into(),
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Indexed(i) => format!("№{i}"),
        other => other.to_string().to_lowercase(),
    }
}

#[derive(Debug, Default)]
pub struct CustomizeState {
    focus: usize,
    scroll: usize,
    /// Ввод цвета `#rrggbb` для выбранной строки.
    hex: Option<TextField>,
    /// Есть несохранённые правки цветов или символов.
    dirty: bool,
}

impl CustomizeState {
    fn new() -> Self {
        let first = rows().iter().position(|row| row.selectable()).unwrap_or(0);
        Self {
            focus: first,
            ..Self::default()
        }
    }
}

pub fn open(app: &mut App) {
    app.customize = Some(CustomizeState::new());
    app.hitboxes.invalidate();
}

pub fn close(app: &mut App) {
    if app.customize.take().is_some_and(|state| state.dirty) {
        save_custom(app, false);
    }
    app.graphics.invalidate();
    app.hitboxes.invalidate();
}

/// Правка текущего скина: дальше он живёт как «Свой».
fn edit(app: &mut App, change: impl FnOnce(&mut Skin)) {
    let mut skin = theme::current();
    change(&mut skin);
    skin.name = CUSTOM_NAME.into();
    theme::set(skin);
    if let Some(state) = &mut app.customize {
        state.dirty = true;
    }
    app.graphics.invalidate();
}

fn save_custom(app: &mut App, announce: bool) {
    let mut skin = theme::current();
    if skin.name != CUSTOM_NAME {
        // Сохранение встроенного скина делает его копию, которую можно править.
        skin.name = CUSTOM_NAME.into();
        theme::set(skin.clone());
    }
    match theme::save(&skin) {
        Ok(path) => {
            app.config.skin = CUSTOM_NAME.into();
            app.persist_config();
            if announce {
                app.set_status(format!("Скин сохранён: {}", path.display()));
            }
        }
        Err(err) => app.set_status(format!("Не удалось сохранить скин: {err}")),
    }
    if let Some(state) = &mut app.customize {
        state.dirty = false;
    }
}

fn switch_preset(app: &mut App, step: isize) {
    let skins = theme::available();
    let current = theme::current_name();
    let index = skins.iter().position(|s| s.name == current).unwrap_or(0) as isize;
    let next = &skins[(index + step).rem_euclid(skins.len() as isize) as usize];
    let name = theme::apply(&next.name);
    app.config.skin = if name == Skin::terminal().name {
        String::new()
    } else {
        name
    };
    app.persist_config();
    if let Some(state) = &mut app.customize {
        state.dirty = false;
    }
    app.graphics.invalidate();
}

fn change(app: &mut App, row: Row, step: isize) {
    match row {
        Row::Preset => switch_preset(app, step),
        Row::Color(role) => {
            let colors = palette();
            let current = role.get(&theme::current());
            let index = colors.iter().position(|c| *c == current);
            let next = match index {
                Some(i) => (i as isize + step).rem_euclid(colors.len() as isize) as usize,
                None => 0,
            };
            edit(app, |skin| role.set(skin, colors[next]));
        }
        Row::Glyph(glyph) => {
            let choices = glyph.choices();
            edit(app, |skin| {
                let slot = glyph.slot(skin);
                let index = choices.iter().position(|c| c == slot);
                let next = match index {
                    Some(i) => (i as isize + step).rem_euclid(choices.len() as isize) as usize,
                    None => 0,
                };
                *slot = choices[next].to_owned();
            });
        }
        Row::View(option) => option.cycle(app),
        Row::Section(_) | Row::Save | Row::Reset | Row::Close => {}
    }
}

fn activate(app: &mut App, row: Row) {
    match row {
        Row::Color(role) => {
            let mut field = TextField::default();
            let current = role.get(&theme::current());
            if let Color::Rgb(..) = current {
                field.set(&color_name(current));
            } else {
                field.set("#");
            }
            if let Some(state) = &mut app.customize {
                state.hex = Some(field);
            }
        }
        Row::Save => save_custom(app, true),
        Row::Reset => switch_preset_to(app, &Skin::terminal().name),
        Row::Close => close(app),
        other => change(app, other, 1),
    }
}

fn switch_preset_to(app: &mut App, name: &str) {
    theme::apply(name);
    app.config.skin.clear();
    app.persist_config();
    if let Some(state) = &mut app.customize {
        state.dirty = false;
    }
    app.graphics.invalidate();
    app.set_status("Скин сброшен: цвета терминала");
}

fn move_focus(app: &mut App, step: isize) {
    let rows = rows();
    let Some(state) = &mut app.customize else {
        return;
    };
    let mut index = state.focus as isize;
    loop {
        index = (index + step).rem_euclid(rows.len() as isize);
        if rows[index as usize].selectable() {
            break;
        }
    }
    state.focus = index as usize;
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    let rows = rows();
    let Some(state) = &mut app.customize else {
        return;
    };
    let focus_row = rows[state.focus];

    // Ввод своего цвета.
    if let Some(field) = &mut state.hex {
        match key.code {
            KeyCode::Esc => state.hex = None,
            KeyCode::Enter => {
                let text = field.as_str().trim().to_owned();
                state.hex = None;
                match (focus_row, parse_hex(&text)) {
                    (Row::Color(role), Some(color)) => edit(app, |skin| role.set(skin, color)),
                    _ => app.set_status("Цвет пишется как #rrggbb, например #ff8c1a"),
                }
            }
            _ => {
                field.handle_key(key);
            }
        }
        return;
    }

    match crate::ui::keymap::command_key(key) {
        Some(KeyCode::Esc | KeyCode::Char('t' | 'T' | 'q' | 'Q')) => close(app),
        Some(KeyCode::Up | KeyCode::Char('k' | 'K')) => move_focus(app, -1),
        Some(KeyCode::Down | KeyCode::Char('j' | 'J') | KeyCode::Tab) => move_focus(app, 1),
        Some(KeyCode::Left) => change(app, focus_row, -1),
        Some(KeyCode::Right) => change(app, focus_row, 1),
        Some(KeyCode::Enter | KeyCode::Char(' ')) => activate(app, focus_row),
        Some(KeyCode::Char('s' | 'S')) => save_custom(app, true),
        _ => {}
    }
}

fn parse_hex(text: &str) -> Option<Color> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(Color::Rgb(
        (value >> 16) as u8,
        (value >> 8) as u8,
        value as u8,
    ))
}

/// Клик по строке: выбор и смена значения (правая кнопка — назад).
pub fn click(app: &mut App, index: usize, back: bool) {
    let rows = rows();
    let Some(&row) = rows.get(index) else {
        return;
    };
    if !row.selectable() {
        return;
    }
    if let Some(state) = &mut app.customize {
        state.focus = index;
        state.hex = None;
    }
    match row {
        Row::Color(_) | Row::Glyph(_) | Row::View(_) | Row::Preset => {
            change(app, row, if back { -1 } else { 1 });
        }
        other => activate(app, other),
    }
}

/// Вставка цвета из буфера обмена в поле `#rrggbb`.
pub fn paste(app: &mut App, text: &str) {
    if let Some(field) = app.customize.as_mut().and_then(|state| state.hex.as_mut()) {
        field.insert(text.trim());
    }
}

pub fn scroll(app: &mut App, step: isize) {
    move_focus(app, step);
}

pub fn draw(frame: &mut Frame, app: &mut App, area: Rect) {
    let rows = rows();
    let width = 46.min(area.width);
    let panel = Rect::new(
        area.right().saturating_sub(width),
        area.y,
        width,
        area.height,
    );
    frame.render_widget(Clear, panel);
    let skin = theme::current();
    let base = Style::new()
        .fg(skin.text)
        .bg(skin.background.unwrap_or(Color::Reset));
    let block = Block::new()
        .borders(Borders::LEFT)
        .border_style(Style::new().fg(skin.accent))
        .style(base)
        .title(Span::styled(
            " Кастомизация ",
            Style::new().fg(skin.accent).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(panel);
    frame.render_widget(block, panel);
    if inner.height < 4 {
        return;
    }

    let hint_height = 2u16;
    let list = Rect {
        height: inner.height.saturating_sub(hint_height),
        ..inner
    };
    let visible = usize::from(list.height);
    let Some(state) = &mut app.customize else {
        return;
    };
    state.scroll = state
        .scroll
        .min(state.focus)
        .max((state.focus + 1).saturating_sub(visible));
    let (focus, scroll) = (state.focus, state.scroll);
    let editing = state.hex.as_ref().map(|f| f.as_str().to_owned());

    let label_width = 24usize;
    for (offset, (index, row)) in rows
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible)
        .enumerate()
    {
        let y = list.y + offset as u16;
        let rect = Rect::new(list.x, y, list.width, 1);
        let focused = index == focus;
        let marker = if focused { "› " } else { "  " };
        let label_style = if focused {
            Style::new().fg(skin.accent).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(skin.text)
        };
        let line = match *row {
            Row::Section(title) => Line::from(Span::styled(
                format!(" {title}"),
                Style::new().fg(skin.muted).add_modifier(Modifier::BOLD),
            )),
            Row::Preset => value_line(
                marker,
                "Скин",
                label_width,
                label_style,
                vec![Span::styled(
                    format!("‹ {} ›", skin.name),
                    Style::new().fg(skin.accent),
                )],
            ),
            Row::Color(role) => {
                let color = role.get(&skin);
                let mut value = vec![Span::styled("██", Style::new().fg(color)), Span::raw(" ")];
                if focused && let Some(text) = &editing {
                    value.push(Span::styled(
                        format!("{text}▌"),
                        Style::new().fg(skin.warning),
                    ));
                } else {
                    value.push(Span::styled(color_name(color), Style::new().fg(skin.muted)));
                }
                value_line(marker, role.label(), label_width, label_style, value)
            }
            Row::Glyph(glyph) => {
                let mut copy = skin.clone();
                let g = glyph.slot(&mut copy).clone();
                value_line(
                    marker,
                    glyph.label(),
                    label_width,
                    label_style,
                    vec![Span::styled(
                        format!("‹ {} ›", g.repeat(3)),
                        Style::new().fg(skin.accent),
                    )],
                )
            }
            Row::View(option) => value_line(
                marker,
                option.label(),
                label_width,
                label_style,
                vec![Span::styled(
                    format!("‹ {} ›", option.value(app)),
                    Style::new().fg(skin.muted),
                )],
            ),
            Row::Save => Line::from(Span::styled(
                format!("{marker}[ Сохранить как «{CUSTOM_NAME}» ]"),
                label_style,
            )),
            Row::Reset => Line::from(Span::styled(
                format!("{marker}[ Сбросить к цветам терминала ]"),
                label_style,
            )),
            Row::Close => Line::from(Span::styled(format!("{marker}[ Закрыть ]"), label_style)),
        };
        let mut paragraph = Paragraph::new(line);
        if focused {
            paragraph = paragraph.style(Style::new().bg(skin.selection));
        }
        frame.render_widget(paragraph, rect);
        if row.selectable() {
            app.hitboxes
                .register(rect, panel, HitAction::Customize(index), HitLayer::Modal);
        }
    }

    let hint = if editing.is_some() {
        "Enter — применить · Esc — отмена"
    } else {
        "↑↓ выбор · ←→ значение · Enter — свой #цвет\nS — сохранить · Esc/T — закрыть"
    };
    frame.render_widget(
        Paragraph::new(hint).style(Style::new().fg(skin.dim)),
        Rect::new(
            inner.x,
            inner.bottom().saturating_sub(hint_height),
            inner.width,
            hint_height,
        ),
    );
    app.hitboxes
        .register(panel, panel, HitAction::CustomizePanel, HitLayer::Modal);
}

fn value_line<'a>(
    marker: &'a str,
    label: &'a str,
    width: usize,
    style: Style,
    value: Vec<Span<'a>>,
) -> Line<'a> {
    use unicode_width::UnicodeWidthStr;
    let pad = width.saturating_sub(label.width());
    let mut spans = vec![Span::styled(
        format!("{marker}{label}{}", " ".repeat(pad)),
        style,
    )];
    spans.extend(value);
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn arrows_walk_rows_and_change_colors_live() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        theme::apply("Терминал");
        open(&mut app);
        assert_eq!(rows()[app.customize.as_ref().unwrap().focus], Row::Preset);
        handle_key(&mut app, key(KeyCode::Down));
        assert_eq!(
            rows()[app.customize.as_ref().unwrap().focus],
            Row::Color(Role::Background),
            "заголовки разделов пропускаются"
        );
        handle_key(&mut app, key(KeyCode::Right));
        assert_eq!(theme::background(), Some(Color::Black));
        assert_eq!(theme::current_name(), CUSTOM_NAME);
        assert!(app.customize.as_ref().unwrap().dirty);
    }

    #[test]
    fn a_typed_hex_color_is_applied_and_bad_input_is_ignored() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        theme::apply("Терминал");
        open(&mut app);
        let accent = rows()
            .iter()
            .position(|r| *r == Row::Color(Role::Accent))
            .unwrap();
        app.customize.as_mut().unwrap().focus = accent;
        handle_key(&mut app, key(KeyCode::Enter));
        app.customize
            .as_mut()
            .unwrap()
            .hex
            .as_mut()
            .unwrap()
            .set("#ff8c1a");
        handle_key(&mut app, key(KeyCode::Enter));
        assert_eq!(theme::accent(), Color::Rgb(0xff, 0x8c, 0x1a));

        handle_key(&mut app, key(KeyCode::Enter));
        app.customize
            .as_mut()
            .unwrap()
            .hex
            .as_mut()
            .unwrap()
            .set("оранжевый");
        handle_key(&mut app, key(KeyCode::Enter));
        assert_eq!(theme::accent(), Color::Rgb(0xff, 0x8c, 0x1a));
    }

    #[test]
    fn glyphs_cycle_through_their_choices() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        theme::apply("Терминал");
        open(&mut app);
        change(&mut app, Row::Glyph(Glyph::Knob), 1);
        assert_eq!(theme::knob(), "◆");
        change(&mut app, Row::Glyph(Glyph::Knob), -1);
        assert_eq!(theme::knob(), "●");
    }

    #[test]
    fn the_panel_renders_every_row_kind() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        open(&mut app);
        let backend = ratatui::backend::TestBackend::new(120, 60);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                app.hitboxes.begin_frame(area, true);
                draw(frame, &mut app, area);
            })
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        for needle in [
            "Кастомизация",
            "Фон окна",
            "Ползунок",
            "Визуализатор",
            "Сохранить",
        ] {
            assert!(text.contains(needle), "нет «{needle}»");
        }
    }
}
