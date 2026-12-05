//! Меню кастомизации (`T`): скин, каждый цвет, символ и значок интерфейса,
//! раскладка окна, вид плеера и клавиши.
//!
//! Панель стоит у правого края, поэтому плеер за ней виден целиком и каждое
//! изменение сразу видно вживую. Свои правки сохраняются скином «Свой» в папку
//! `skins` и запоминаются в настройках.

use crate::app::App;
use crate::ui::hitboxes::{HitAction, HitLayer};
use crate::ui::keybinds::{self, Action};
use crate::ui::text_input::TextField;
use crate::ui::theme::{
    self, Icon, PLAYER_WIDTH_RANGE, Panel, Skin, WALLPAPER_DIM_MAX, WallpaperFit, WindowFrame,
};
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

/// Готовые варианты значков; пустая строка — значок по умолчанию.
fn icon_choices(icon: Icon) -> &'static [&'static str] {
    match icon {
        Icon::Play => &["", "▶", "►", "▷", ">", "♪"],
        Icon::Pause => &["", "||", "❚❚", "▮▮", "‖", "="],
        Icon::Previous => &["", "|◀", "◀◀", "<<", "|<", "«", "⇤"],
        Icon::Next => &["", "▶|", "▶▶", ">>", ">|", "»", "⇥"],
        Icon::ShuffleOff => &["", "⇉", "→", "--", "·", "~"],
        Icon::ShuffleOn => &["", "⤨", "⇄", "✕", "X", "≈"],
        Icon::RepeatOff => &["", "↻", "-", "·", "○"],
        Icon::RepeatAll => &["", "↻", "⟳", "R", "∞", "●"],
        Icon::RepeatOne => &["", "①", "1", "¹", "⟲"],
        Icon::HeartOn => &["", "♥", "★", "●", "*", "✓", "♪"],
        Icon::HeartOff => &["", "♡", "☆", "○", "o", "·", "-"],
        Icon::Cursor => &["", ">", "›", "»", "▸", "→", "*", "●"],
        Icon::Playing => &["", "▶", "♪", "♫", "►", "*", "●", "~"],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutOption {
    Frame,
    PlayerWidth,
    PlayerSide,
    Margin,
    Tabs,
    Footer,
    Divider,
}

impl LayoutOption {
    const ALL: [LayoutOption; 7] = [
        LayoutOption::Frame,
        LayoutOption::PlayerWidth,
        LayoutOption::PlayerSide,
        LayoutOption::Margin,
        LayoutOption::Tabs,
        LayoutOption::Footer,
        LayoutOption::Divider,
    ];

    fn label(self) -> &'static str {
        match self {
            LayoutOption::Frame => "Рамка окна",
            LayoutOption::PlayerWidth => "Ширина плеера",
            LayoutOption::PlayerSide => "Плеер",
            LayoutOption::Margin => "Поля по бокам",
            LayoutOption::Tabs => "Вкладки сверху",
            LayoutOption::Footer => "Подсказки снизу",
            LayoutOption::Divider => "Разделитель колонок",
        }
    }

    fn value(self, layout: &theme::SkinLayout) -> String {
        let on = |v: bool| if v { "вкл" } else { "выкл" }.to_owned();
        match self {
            LayoutOption::Frame => layout.frame.label().into(),
            LayoutOption::PlayerWidth => format!("{}%", layout.player_width),
            LayoutOption::PlayerSide => if layout.player_right {
                "справа"
            } else {
                "слева"
            }
            .into(),
            LayoutOption::Margin => layout.margin.to_string(),
            LayoutOption::Tabs => on(layout.show_tabs),
            LayoutOption::Footer => on(layout.show_footer),
            LayoutOption::Divider if layout.divider.trim().is_empty() => "нет".into(),
            LayoutOption::Divider => layout.divider.repeat(3),
        }
    }

    fn change(self, layout: &mut theme::SkinLayout, step: isize) {
        let cycle =
            |len: usize, index: usize| (index as isize + step).rem_euclid(len as isize) as usize;
        match self {
            LayoutOption::Frame => {
                let all = WindowFrame::ALL;
                let index = all.iter().position(|f| *f == layout.frame).unwrap_or(0);
                layout.frame = all[cycle(all.len(), index)];
            }
            LayoutOption::PlayerWidth => {
                let next = layout.player_width as isize + 5 * step;
                layout.player_width =
                    next.clamp(PLAYER_WIDTH_RANGE.0 as isize, PLAYER_WIDTH_RANGE.1 as isize) as u16;
            }
            LayoutOption::PlayerSide => layout.player_right = !layout.player_right,
            LayoutOption::Margin => {
                layout.margin =
                    (layout.margin as isize + step).clamp(0, theme::MARGIN_MAX as isize) as u16;
            }
            LayoutOption::Tabs => layout.show_tabs = !layout.show_tabs,
            LayoutOption::Footer => layout.show_footer = !layout.show_footer,
            LayoutOption::Divider => {
                const CHOICES: [&str; 7] = ["│", "┃", "║", "┆", "|", "░", " "];
                let index = CHOICES
                    .iter()
                    .position(|c| *c == layout.divider)
                    .unwrap_or(0);
                layout.divider = CHOICES[cycle(CHOICES.len(), index)].into();
            }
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

/// Цвет, который можно не задавать: тогда он берётся у окна или у обложки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Optional {
    Panel(Panel, PanelRole),
    /// Визуализатор: 0 — низ, 1 — верх, 2 — пики.
    Visualizer(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelRole {
    Background,
    Text,
    Accent,
}

impl PanelRole {
    const ALL: [PanelRole; 3] = [PanelRole::Background, PanelRole::Text, PanelRole::Accent];
}

impl Optional {
    fn all() -> Vec<Optional> {
        Panel::ALL
            .into_iter()
            .flat_map(|panel| PanelRole::ALL.map(|role| Optional::Panel(panel, role)))
            .collect()
    }

    fn label(self) -> &'static str {
        use Panel::*;
        use PanelRole::*;
        match self {
            Optional::Panel(Player, Background) => "Плеер: фон",
            Optional::Panel(Player, Text) => "Плеер: текст",
            Optional::Panel(Player, Accent) => "Плеер: акцент",
            Optional::Panel(List, Background) => "Список: фон",
            Optional::Panel(List, Text) => "Список: текст",
            Optional::Panel(List, Accent) => "Список: акцент",
            Optional::Panel(Tabs, Background) => "Вкладки: фон",
            Optional::Panel(Tabs, Text) => "Вкладки: текст",
            Optional::Panel(Tabs, Accent) => "Вкладки: акцент",
            Optional::Panel(Footer, Background) => "Подсказки: фон",
            Optional::Panel(Footer, Text) => "Подсказки: текст",
            Optional::Panel(Footer, Accent) => "Подсказки: акцент",
            Optional::Visualizer(0) => "Визуализатор: низ",
            Optional::Visualizer(1) => "Визуализатор: верх",
            Optional::Visualizer(_) => "Визуализатор: пики",
        }
    }

    /// Что показывается, пока цвет не задан.
    fn unset(self) -> &'static str {
        match self {
            Optional::Panel(..) => "как у окна",
            Optional::Visualizer(_) => "от обложки",
        }
    }

    fn get(self, skin: &Skin) -> Option<Color> {
        match self {
            Optional::Panel(panel, role) => {
                let colors = skin.look.panels[panel.index()];
                match role {
                    PanelRole::Background => colors.background,
                    PanelRole::Text => colors.text,
                    PanelRole::Accent => colors.accent,
                }
            }
            Optional::Visualizer(index) => skin.look.visualizer[index.min(2)],
        }
    }

    fn set(self, skin: &mut Skin, color: Option<Color>) {
        match self {
            Optional::Panel(panel, role) => {
                let colors = &mut skin.look.panels[panel.index()];
                match role {
                    PanelRole::Background => colors.background = color,
                    PanelRole::Text => colors.text = color,
                    PanelRole::Accent => colors.accent = color,
                }
            }
            Optional::Visualizer(index) => skin.look.visualizer[index.min(2)] = color,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Section(&'static str),
    Preset,
    Color(Role),
    Wallpaper,
    WallpaperDim,
    WallpaperFit,
    Optional(Optional),
    ImportSkin,
    SkinsFolder,
    Glyph(Glyph),
    Icon(Icon),
    Layout(LayoutOption),
    View(ViewOption),
    Key(Action),
    ResetKeys,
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
    let mut rows = vec![
        Row::Section("Скин"),
        Row::Preset,
        Row::ImportSkin,
        Row::Section("Цвета"),
    ];
    rows.extend(Role::ALL.map(Row::Color));
    rows.push(Row::Section("Картинка-фон"));
    rows.extend([Row::Wallpaper, Row::WallpaperDim, Row::WallpaperFit]);
    rows.push(Row::Section("Цвета панелей"));
    rows.extend(Optional::all().into_iter().map(Row::Optional));
    rows.push(Row::Section("Визуализатор"));
    rows.extend((0..3).map(|i| Row::Optional(Optional::Visualizer(i))));
    rows.push(Row::Section("Символы"));
    rows.extend(Glyph::ALL.map(Row::Glyph));
    rows.push(Row::Section("Значки"));
    rows.extend(Icon::ALL.map(Row::Icon));
    rows.push(Row::Section("Раскладка"));
    rows.extend(LayoutOption::ALL.map(Row::Layout));
    rows.push(Row::Section("Вид"));
    rows.extend(ViewOption::ALL.map(Row::View));
    rows.push(Row::Section("Клавиши"));
    rows.extend(Action::ALL.map(Row::Key));
    rows.push(Row::ResetKeys);
    rows.push(Row::Section(""));
    rows.extend([Row::Save, Row::SkinsFolder, Row::Reset, Row::Close]);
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
    /// Ввод цвета `#rrggbb` или своего значка для выбранной строки.
    hex: Option<TextField>,
    /// Ждём клавишу для выбранного действия.
    capture: bool,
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
        Row::Icon(icon) => {
            let choices = icon_choices(icon);
            let current = theme::icon(icon).unwrap_or_default();
            let index = choices.iter().position(|c| *c == current);
            let next = match index {
                Some(i) => (i as isize + step).rem_euclid(choices.len() as isize) as usize,
                None => 0,
            };
            edit(app, |skin| {
                skin.icons[icon_index(icon)] = choices[next].to_owned()
            });
        }
        Row::Layout(option) => {
            edit(app, |skin| option.change(&mut skin.layout, step));
            app.hitboxes.invalidate();
        }
        Row::View(option) => option.cycle(app),
        Row::WallpaperDim => edit(app, |skin| {
            let next = skin.look.wallpaper_dim as isize + 10 * step;
            skin.look.wallpaper_dim = next.clamp(0, WALLPAPER_DIM_MAX as isize) as u8;
        }),
        Row::WallpaperFit => edit(app, |skin| {
            let all = WallpaperFit::ALL;
            let index = all
                .iter()
                .position(|f| *f == skin.look.wallpaper_fit)
                .unwrap_or(0);
            skin.look.wallpaper_fit =
                all[(index as isize + step).rem_euclid(all.len() as isize) as usize];
        }),
        Row::Optional(slot) => {
            // Первый вариант — «не задан»: цвет окна или обложки.
            let mut choices: Vec<Option<Color>> = vec![None];
            choices.extend(
                palette()
                    .into_iter()
                    .filter(|c| *c != Color::Reset)
                    .map(Some),
            );
            let current = slot.get(&theme::current());
            let index = choices.iter().position(|c| *c == current);
            let next = match index {
                Some(i) => (i as isize + step).rem_euclid(choices.len() as isize) as usize,
                None => 0,
            };
            edit(app, |skin| slot.set(skin, choices[next]));
        }
        Row::Section(_)
        | Row::Key(_)
        | Row::ResetKeys
        | Row::Save
        | Row::Reset
        | Row::Close
        | Row::Wallpaper
        | Row::ImportSkin
        | Row::SkinsFolder => {}
    }
}

fn icon_index(icon: Icon) -> usize {
    Icon::ALL.iter().position(|i| *i == icon).unwrap_or(0)
}

fn set_key(app: &mut App, action: Action, code: KeyCode) {
    if keybinds::reserved(code) {
        app.set_status("Esc, Enter, стрелки ↑↓ и Backspace заняты меню и списками");
        return;
    }
    keybinds::assign(&mut app.config.keys, action, code);
    keybinds::apply(&app.config.keys);
    app.persist_config();
    app.set_status(format!(
        "{} — клавиша {}",
        action.label(),
        keybinds::key_name(code)
    ));
}

fn reset_keys(app: &mut App) {
    app.config.keys.clear();
    keybinds::apply(&app.config.keys);
    app.persist_config();
    app.set_status("Клавиши сброшены");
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
        Row::Icon(icon) => {
            let mut field = TextField::default();
            field.set(&theme::icon(icon).unwrap_or_default());
            if let Some(state) = &mut app.customize {
                state.hex = Some(field);
            }
        }
        Row::Optional(slot) => {
            let mut field = TextField::default();
            match slot.get(&theme::current()) {
                Some(color @ Color::Rgb(..)) => field.set(&color_name(color)),
                _ => field.set("#"),
            }
            if let Some(state) = &mut app.customize {
                state.hex = Some(field);
            }
        }
        Row::Wallpaper => {
            let mut field = TextField::default();
            field.set(&theme::current().look.wallpaper);
            if let Some(state) = &mut app.customize {
                state.hex = Some(field);
            }
        }
        Row::ImportSkin => {
            if let Some(state) = &mut app.customize {
                state.hex = Some(TextField::default());
            }
        }
        Row::SkinsFolder => {
            let dir = theme::skins_dir();
            let _ = std::fs::create_dir_all(&dir);
            app.set_status(format!(
                "Свои скины: {} — файлы .json и скины Winamp .wsz оттуда появятся в списке",
                dir.display()
            ));
        }
        Row::Key(_) => {
            if let Some(state) = &mut app.customize {
                state.capture = true;
            }
        }
        Row::ResetKeys => reset_keys(app),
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

    // Ожидание новой клавиши для действия.
    if state.capture {
        if key.kind == crossterm::event::KeyEventKind::Release {
            return;
        }
        state.capture = false;
        if key.code == KeyCode::Esc {
            return;
        }
        if let (Row::Key(action), Some(code)) = (focus_row, crate::ui::keymap::command_key(key)) {
            set_key(app, action, code);
        }
        return;
    }

    // Ввод своего цвета или значка.
    if let Some(field) = &mut state.hex {
        match key.code {
            KeyCode::Esc => state.hex = None,
            KeyCode::Enter => {
                let text = field.as_str().to_owned();
                state.hex = None;
                match focus_row {
                    Row::Color(role) => match parse_hex(text.trim()) {
                        Some(color) => edit(app, |skin| role.set(skin, color)),
                        None => app.set_status("Цвет пишется как #rrggbb, например #ff8c1a"),
                    },
                    Row::Icon(icon) if text.is_empty() || theme::valid_icon(icon, &text) => {
                        edit(app, |skin| skin.icons[icon_index(icon)] = text);
                    }
                    Row::Icon(icon) => app.set_status(format!(
                        "Значок должен занимать не больше {} ячеек",
                        icon.max_cells()
                    )),
                    Row::Optional(slot) if text.trim().trim_start_matches('#').is_empty() => {
                        edit(app, |skin| slot.set(skin, None));
                    }
                    Row::Optional(slot) => match parse_hex(text.trim()) {
                        Some(color) => edit(app, |skin| slot.set(skin, Some(color))),
                        None => app.set_status("Цвет пишется как #rrggbb, например #ff8c1a"),
                    },
                    Row::Wallpaper => set_wallpaper(app, text.trim()),
                    Row::ImportSkin => import_skin(app, text.trim()),
                    _ => {}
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
        Some(KeyCode::Backspace | KeyCode::Delete) => match focus_row {
            Row::Key(action) => set_key(app, action, action.default_key()),
            Row::Icon(icon) => edit(app, |skin| skin.icons[icon_index(icon)].clear()),
            Row::Optional(slot) => edit(app, |skin| slot.set(skin, None)),
            Row::Wallpaper => edit(app, |skin| skin.look.wallpaper.clear()),
            _ => {}
        },
        Some(KeyCode::Char('s' | 'S')) => save_custom(app, true),
        _ => {}
    }
}

/// Путь из поля ввода: без кавычек (их добавляет перетаскивание файла) и с `~`.
fn typed_path(raw: &str) -> std::path::PathBuf {
    let raw = raw.trim().trim_matches('"').trim_matches('\'');
    let raw = raw.strip_prefix("file://").unwrap_or(raw);
    match raw.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME")
            .map(|home| std::path::PathBuf::from(home).join(rest))
            .unwrap_or_else(|| raw.into()),
        None => raw.into(),
    }
}

/// Загружает свой скин: Winamp `.wsz` или файл `.json` копируется в папку скинов
/// (там он останется в списке) и сразу включается.
fn import_skin(app: &mut App, raw: &str) {
    let source = typed_path(raw);
    let extension = source
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if extension != "wsz" && extension != "json" && extension != "zip" {
        app.set_status("Нужен файл скина Winamp .wsz (или скин mus-term .json)");
        return;
    }
    let dir = theme::skins_dir();
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // .zip со скином Winamp — тот же .wsz.
    let name = match name
        .strip_suffix(".zip")
        .or_else(|| name.strip_suffix(".ZIP"))
    {
        Some(stem) => format!("{stem}.wsz"),
        None => name,
    };
    let target = dir.join(&name);
    if let Err(err) = std::fs::create_dir_all(&dir).and_then(|()| {
        if source != target {
            std::fs::copy(&source, &target)?;
        }
        Ok(())
    }) {
        app.set_status(format!("Не удалось открыть {}: {err}", source.display()));
        return;
    }
    let skin = if name.to_lowercase().ends_with(".wsz") {
        crate::ui::winamp_skin::import(&target)
    } else {
        std::fs::read_to_string(&target)
            .ok()
            .and_then(|raw| theme::parse_skin(&raw, name.trim_end_matches(".json")))
    };
    let Some(skin) = skin else {
        let _ = std::fs::remove_file(&target);
        app.set_status("В файле нет скина: нужны pledit.txt, viscolor.txt или main.bmp");
        return;
    };
    let applied = theme::apply(&skin.name);
    app.config.skin = applied.clone();
    app.persist_config();
    if let Some(state) = &mut app.customize {
        state.dirty = false;
    }
    app.graphics.invalidate();
    app.set_status(format!("Скин «{applied}» загружен и включён"));
}

/// Картинка-фон по пути из меню. Картинка копируется в папку скинов, чтобы скин
/// можно было передать другому человеку вместе с ней.
fn set_wallpaper(app: &mut App, raw: &str) {
    if raw.trim().is_empty() {
        edit(app, |skin| skin.look.wallpaper.clear());
        return;
    }
    let expanded = typed_path(raw);
    let dir = theme::skins_dir();
    let source = if expanded.is_absolute() {
        expanded
    } else {
        dir.join(&expanded)
    };
    if !crate::ui::wallpaper::readable(&source) {
        app.set_status(format!(
            "Не удалось открыть картинку {} (подходят PNG, JPEG, WebP, BMP)",
            source.display()
        ));
        return;
    }
    let stored = if source.starts_with(&dir) {
        source
            .strip_prefix(&dir)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "wallpaper.png".into());
        let target = dir.join("images").join(&name);
        let copied = std::fs::create_dir_all(dir.join("images"))
            .and_then(|()| std::fs::copy(&source, &target));
        match copied {
            Ok(_) => format!("images/{name}"),
            // Не скопировалось — ссылаемся на картинку там, где она лежит.
            Err(_) => source.to_string_lossy().into_owned(),
        }
    };
    edit(app, |skin| skin.look.wallpaper = stored);
    app.set_status("Картинка-фон установлена · затемнение и заполнение — ниже");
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
        state.capture = false;
    }
    match row {
        Row::Color(_)
        | Row::Glyph(_)
        | Row::Icon(_)
        | Row::Layout(_)
        | Row::View(_)
        | Row::WallpaperDim
        | Row::WallpaperFit
        | Row::Optional(_)
        | Row::Preset => {
            change(app, row, if back { -1 } else { 1 });
        }
        other => activate(app, other),
    }
}

/// Вставка цвета из буфера обмена в поле `#rrggbb`.
pub fn paste(app: &mut App, text: &str) {
    if let Some(field) = app.customize.as_mut().and_then(|state| state.hex.as_mut()) {
        field.insert(text.trim());
        return;
    }
    // Файл, перетащенный в окно на строке загрузки скина или картинки, применяется сразу.
    let focused = app.customize.as_ref().map(|state| rows()[state.focus]);
    match focused {
        Some(Row::ImportSkin) => import_skin(app, text),
        Some(Row::Wallpaper) => set_wallpaper(app, text),
        _ => {}
    }
}

/// Путь, вставленный или перетащенный в окно плеера: скин Winamp загружается сразу.
pub fn is_skin_file(text: &str) -> bool {
    let path = typed_path(text);
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wsz"))
        && path.is_file()
}

pub fn import_dropped(app: &mut App, text: &str) {
    import_skin(app, text);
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
    let capturing = state.capture;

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
            Row::Icon(icon) => {
                let value = if focused && let Some(text) = &editing {
                    Span::styled(format!("{text}▌"), Style::new().fg(skin.warning))
                } else {
                    let current = &skin.icons[icon_index(icon)];
                    let shown = if current.is_empty() {
                        "авто".to_owned()
                    } else {
                        current.clone()
                    };
                    Span::styled(format!("‹ {shown} ›"), Style::new().fg(skin.accent))
                };
                value_line(marker, icon.label(), label_width, label_style, vec![value])
            }
            Row::Layout(option) => value_line(
                marker,
                option.label(),
                label_width,
                label_style,
                vec![Span::styled(
                    format!("‹ {} ›", option.value(&skin.layout)),
                    Style::new().fg(skin.muted),
                )],
            ),
            Row::Key(action) => {
                let value = if focused && capturing {
                    Span::styled("нажми клавишу…", Style::new().fg(skin.warning))
                } else {
                    let code = keybinds::key_for(&app.config.keys, action);
                    let style = if code == action.default_key() {
                        Style::new().fg(skin.muted)
                    } else {
                        Style::new().fg(skin.accent)
                    };
                    Span::styled(format!("[ {} ]", keybinds::key_name(code)), style)
                };
                value_line(
                    marker,
                    action.label(),
                    label_width,
                    label_style,
                    vec![value],
                )
            }
            Row::ResetKeys => Line::from(Span::styled(
                format!("{marker}[ Вернуть клавиши по умолчанию ]"),
                label_style,
            )),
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
            Row::Wallpaper => {
                let value = if focused && let Some(text) = &editing {
                    Span::styled(format!("{text}▌"), Style::new().fg(skin.warning))
                } else if skin.look.wallpaper.is_empty() {
                    Span::styled("нет · Enter — путь", Style::new().fg(skin.muted))
                } else {
                    let name = std::path::Path::new(&skin.look.wallpaper)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    Span::styled(name, Style::new().fg(skin.accent))
                };
                value_line(marker, "Картинка", label_width, label_style, vec![value])
            }
            Row::WallpaperDim => value_line(
                marker,
                "Затемнение",
                label_width,
                label_style,
                vec![Span::styled(
                    format!("‹ {}% ›", skin.look.wallpaper_dim),
                    Style::new().fg(skin.muted),
                )],
            ),
            Row::WallpaperFit => value_line(
                marker,
                "Заполнение",
                label_width,
                label_style,
                vec![Span::styled(
                    format!("‹ {} ›", skin.look.wallpaper_fit.label()),
                    Style::new().fg(skin.muted),
                )],
            ),
            Row::Optional(slot) => {
                let color = slot.get(&skin);
                let mut value = Vec::new();
                if focused && let Some(text) = &editing {
                    value.push(Span::styled(
                        format!("{text}▌"),
                        Style::new().fg(skin.warning),
                    ));
                } else if let Some(color) = color {
                    value.push(Span::styled("██", Style::new().fg(color)));
                    value.push(Span::raw(" "));
                    value.push(Span::styled(color_name(color), Style::new().fg(skin.muted)));
                } else {
                    value.push(Span::styled(slot.unset(), Style::new().fg(skin.dim)));
                }
                value_line(marker, slot.label(), label_width, label_style, value)
            }
            Row::ImportSkin => {
                let value = if focused && let Some(text) = &editing {
                    Span::styled(format!("{text}▌"), Style::new().fg(skin.warning))
                } else {
                    Span::styled("Enter — путь к .wsz", Style::new().fg(skin.muted))
                };
                value_line(
                    marker,
                    "Загрузить скин Winamp",
                    label_width,
                    label_style,
                    vec![value],
                )
            }
            Row::SkinsFolder => Line::from(Span::styled(
                format!("{marker}[ Где лежат свои скины ]"),
                label_style,
            )),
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

    let hint = if capturing {
        "Нажми новую клавишу · Esc — отмена"
    } else if editing.is_some() {
        "Enter — применить · Esc — отмена"
    } else {
        match rows[focus] {
            Row::Key(_) => {
                "Enter — назначить · Del — по умолчанию\nS — сохранить · Esc/T — закрыть"
            }
            Row::Icon(_) => {
                "←→ значок · Enter — свой · Del — авто\nS — сохранить · Esc/T — закрыть"
            }
            Row::ImportSkin => {
                "Enter — вставь путь или перетащи файл .wsz\nв окно · Esc/T — закрыть"
            }
            Row::Wallpaper => {
                "Enter — путь к картинке · Del — убрать\nS — сохранить · Esc/T — закрыть"
            }
            Row::Optional(_) => {
                "←→ цвет · Enter — свой #цвет · Del — сброс\nS — сохранить · Esc/T — закрыть"
            }
            _ => "↑↓ выбор · ←→ значение · Enter — свой #цвет\nS — сохранить · Esc/T — закрыть",
        }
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
            Row::ImportSkin
        );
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
    fn icons_layout_and_keys_are_editable() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        theme::apply("Терминал");
        open(&mut app);
        change(&mut app, Row::Icon(Icon::Cursor), 1);
        assert_eq!(theme::row_prefix(false, true), "> ");
        change(&mut app, Row::Icon(Icon::Cursor), 1);
        assert_eq!(theme::row_prefix(false, true), "› ");

        change(&mut app, Row::Layout(LayoutOption::PlayerWidth), 1);
        assert_eq!(theme::layout().player_width, 45);
        change(&mut app, Row::Layout(LayoutOption::Frame), 1);
        assert_eq!(theme::layout().frame, WindowFrame::Plain);

        // Своя клавиша: Enter на строке действия, затем сама клавиша.
        let index = rows()
            .iter()
            .position(|r| *r == Row::Key(Action::PlayPause))
            .unwrap();
        app.customize.as_mut().unwrap().focus = index;
        handle_key(&mut app, key(KeyCode::Enter));
        assert!(app.customize.as_ref().unwrap().capture);
        handle_key(&mut app, key(KeyCode::Char('k')));
        assert_eq!(
            app.config.keys.get("play_pause").map(String::as_str),
            Some("k")
        );
        assert_eq!(keybinds::remap(KeyCode::Char('k')), KeyCode::Char(' '));
        handle_key(&mut app, key(KeyCode::Delete));
        assert!(app.config.keys.is_empty());
        keybinds::apply(&app.config.keys);
    }

    #[test]
    fn every_icon_choice_is_valid() {
        for icon in Icon::ALL {
            for choice in icon_choices(icon).iter().filter(|c| !c.is_empty()) {
                assert!(theme::valid_icon(icon, choice), "{icon:?}: {choice}");
            }
        }
    }

    #[test]
    fn the_panel_renders_every_row_kind() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        open(&mut app);
        let backend = ratatui::backend::TestBackend::new(120, rows().len() as u16 + 4);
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
            "Курсор в списке",
            "Рамка окна",
            "Пауза / играть",
            "Сохранить",
        ] {
            assert!(text.contains(needle), "нет «{needle}»");
        }
    }
}
