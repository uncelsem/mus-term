//! Скины интерфейса.
//!
//! Скин «Терминал» (по умолчанию) берёт 16 цветов палитры терминала, поэтому
//! mus-term выглядит родным в любой теме. Остальные скины задают свои цвета, фон
//! и символы полос. Свои скины кладутся JSON-файлами в папку `skins` рядом с
//! настройками; клавиша `T` переключает скины по кругу. Цвета обложек и
//! визуализатора по-прежнему берутся из картинки трека.

use ratatui::style::Color;
use serde::Deserialize;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Цвета и символы одного скина.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    pub name: String,
    /// Фон всего окна; `None` — фон терминала.
    pub background: Option<Color>,
    /// Основной текст.
    pub text: Color,
    /// Второстепенный текст: исполнитель, подсказки, время.
    pub muted: Color,
    /// Приглушённый текст: плейсхолдеры, дальние строки текста песни.
    pub dim: Color,
    /// Разделители и пустая часть полос.
    pub line: Color,
    /// Фон выбранной строки или наведённого пункта.
    pub selection: Color,
    /// Фон заглушки обложки, пока картинка грузится.
    pub placeholder: Color,
    /// Главный акцент: играющий трек, полосы, курсор поиска.
    pub accent: Color,
    /// Второй акцент: выбранный пункт настроек.
    pub accent_alt: Color,
    /// Предупреждения и наведённые пункты.
    pub warning: Color,
    /// Сохранённый трек (сердечко).
    pub heart: Color,
    /// Акцент YouTube Music.
    pub accent_ytm: Color,
    /// Акцент SoundCloud.
    pub accent_sc: Color,
    /// Заполненная часть полосы прогресса и громкости.
    pub bar_fill: String,
    /// Пустая часть полосы.
    pub bar_empty: String,
    /// Ползунок на полосе.
    pub knob: String,
    /// Горизонтальный разделитель.
    pub rule: String,
    /// Свои значки; пустая строка — значок по умолчанию (зависит от набора значков).
    pub icons: [String; Icon::COUNT],
    /// Раскладка окна.
    pub layout: SkinLayout,
}

/// Значки, которые скин может заменить.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Previous,
    Next,
    ShuffleOff,
    ShuffleOn,
    RepeatOff,
    RepeatAll,
    RepeatOne,
    HeartOn,
    HeartOff,
    Cursor,
    Playing,
}

impl Icon {
    pub const COUNT: usize = 13;
    pub const ALL: [Icon; Icon::COUNT] = [
        Icon::Play,
        Icon::Pause,
        Icon::Previous,
        Icon::Next,
        Icon::ShuffleOff,
        Icon::ShuffleOn,
        Icon::RepeatOff,
        Icon::RepeatAll,
        Icon::RepeatOne,
        Icon::HeartOn,
        Icon::HeartOff,
        Icon::Cursor,
        Icon::Playing,
    ];

    /// Имя в файле скина.
    pub fn key(self) -> &'static str {
        match self {
            Icon::Play => "play",
            Icon::Pause => "pause",
            Icon::Previous => "previous",
            Icon::Next => "next",
            Icon::ShuffleOff => "shuffle_off",
            Icon::ShuffleOn => "shuffle_on",
            Icon::RepeatOff => "repeat_off",
            Icon::RepeatAll => "repeat_all",
            Icon::RepeatOne => "repeat_one",
            Icon::HeartOn => "heart_on",
            Icon::HeartOff => "heart_off",
            Icon::Cursor => "cursor",
            Icon::Playing => "playing",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Icon::Play => "Играть",
            Icon::Pause => "Пауза",
            Icon::Previous => "Предыдущий",
            Icon::Next => "Следующий",
            Icon::ShuffleOff => "Перемешивание: выкл",
            Icon::ShuffleOn => "Перемешивание: вкл",
            Icon::RepeatOff => "Повтор: выкл",
            Icon::RepeatAll => "Повтор: все",
            Icon::RepeatOne => "Повтор: один",
            Icon::HeartOn => "Сердечко: сохранено",
            Icon::HeartOff => "Сердечко: пусто",
            Icon::Cursor => "Курсор в списке",
            Icon::Playing => "Играющий трек",
        }
    }

    /// Сколько ячеек может занимать значок: стоящие перед строкой — одну.
    pub fn max_cells(self) -> usize {
        match self {
            Icon::HeartOn | Icon::HeartOff | Icon::Cursor | Icon::Playing => 1,
            _ => 3,
        }
    }

    fn index(self) -> usize {
        Icon::ALL.iter().position(|i| *i == self).unwrap_or(0)
    }
}

/// Рамка вокруг всего окна.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowFrame {
    None,
    Plain,
    Rounded,
    Double,
    Thick,
}

impl WindowFrame {
    pub const ALL: [WindowFrame; 5] = [
        WindowFrame::None,
        WindowFrame::Plain,
        WindowFrame::Rounded,
        WindowFrame::Double,
        WindowFrame::Thick,
    ];

    pub fn key(self) -> &'static str {
        match self {
            WindowFrame::None => "none",
            WindowFrame::Plain => "plain",
            WindowFrame::Rounded => "rounded",
            WindowFrame::Double => "double",
            WindowFrame::Thick => "thick",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WindowFrame::None => "нет",
            WindowFrame::Plain => "тонкая",
            WindowFrame::Rounded => "скруглённая",
            WindowFrame::Double => "двойная",
            WindowFrame::Thick => "толстая",
        }
    }

    pub fn border_type(self) -> Option<ratatui::widgets::BorderType> {
        use ratatui::widgets::BorderType;
        match self {
            WindowFrame::None => None,
            WindowFrame::Plain => Some(BorderType::Plain),
            WindowFrame::Rounded => Some(BorderType::Rounded),
            WindowFrame::Double => Some(BorderType::Double),
            WindowFrame::Thick => Some(BorderType::Thick),
        }
    }
}

/// Раскладка окна: что показывать и где.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkinLayout {
    pub frame: WindowFrame,
    /// Ширина колонки плеера в процентах.
    pub player_width: u16,
    /// Плеер справа, список слева.
    pub player_right: bool,
    /// Поля слева и справа в ячейках.
    pub margin: u16,
    /// Строка вкладок сверху.
    pub show_tabs: bool,
    /// Строка подсказок снизу.
    pub show_footer: bool,
    /// Символ вертикального разделителя; пробел — без разделителя.
    pub divider: String,
}

impl Default for SkinLayout {
    fn default() -> Self {
        Self {
            frame: WindowFrame::None,
            player_width: 40,
            player_right: false,
            margin: 2,
            show_tabs: true,
            show_footer: true,
            divider: "│".into(),
        }
    }
}

pub const PLAYER_WIDTH_RANGE: (u16, u16) = (25, 70);
pub const MARGIN_MAX: u16 = 6;

impl Skin {
    /// Цвета палитры терминала: тема терминала сама решает, как они выглядят.
    pub fn terminal() -> Self {
        Self {
            name: "Терминал".into(),
            background: None,
            text: Color::Reset,
            muted: Color::Gray,
            dim: Color::DarkGray,
            line: Color::DarkGray,
            selection: Color::DarkGray,
            placeholder: Color::Black,
            accent: Color::Cyan,
            accent_alt: Color::LightBlue,
            warning: Color::Yellow,
            heart: Color::Red,
            accent_ytm: Color::Magenta,
            accent_sc: Color::Yellow,
            bar_fill: "━".into(),
            bar_empty: "─".into(),
            knob: "●".into(),
            rule: "─".into(),
            icons: Default::default(),
            layout: SkinLayout::default(),
        }
    }

    fn colored(name: &str, colors: [u32; 12], glyphs: [&str; 4]) -> Self {
        let rgb = |v: u32| Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
        let [
            bg,
            text,
            muted,
            dim,
            line,
            selection,
            accent,
            alt,
            warning,
            heart,
            ytm,
            sc,
        ] = colors.map(rgb);
        Self {
            name: name.into(),
            background: Some(bg),
            text,
            muted,
            dim,
            line,
            selection,
            placeholder: selection,
            accent,
            accent_alt: alt,
            warning,
            heart,
            accent_ytm: ytm,
            accent_sc: sc,
            bar_fill: glyphs[0].into(),
            bar_empty: glyphs[1].into(),
            knob: glyphs[2].into(),
            rule: glyphs[3].into(),
            icons: Default::default(),
            layout: SkinLayout::default(),
        }
    }
}

/// Встроенные скины. Порядок цветов: фон, текст, второстепенный, приглушённый,
/// линии, выделение, акцент, второй акцент, предупреждение, сердце, YouTube, SoundCloud.
pub fn builtin() -> Vec<Skin> {
    vec![
        Skin::terminal(),
        Skin::colored(
            "Классика",
            [
                0x22232a, 0xd8d8d8, 0xa0a0a8, 0x6c6c76, 0x45454f, 0x363644, 0x3ee03e, 0xa6e8a6,
                0xe8d23a, 0xff4a4a, 0x3ee03e, 0xe8d23a,
            ],
            ["█", "░", "▐", "─"],
        ),
        Skin::colored(
            "Оранж",
            [
                0x1b2130, 0xe6e9ef, 0x9aa3b5, 0x5d6577, 0x394154, 0x2b3447, 0xff8c1a, 0xffc285,
                0xffd166, 0xff5c5c, 0xff8c1a, 0xffc285,
            ],
            ["━", "─", "◆", "─"],
        ),
        Skin::colored(
            "Неон",
            [
                0x0d0221, 0xf0e6ff, 0xb8a6d9, 0x6b5b95, 0x3b2e5a, 0x2a1b4d, 0xff2a6d, 0x05d9e8,
                0xf9f871, 0xff2a6d, 0x05d9e8, 0xf9f871,
            ],
            ["═", "─", "◉", "═"],
        ),
        Skin::colored(
            "Бумага",
            [
                0xf4efe6, 0x2b2b2b, 0x6b6459, 0xa39c90, 0xd4ccbd, 0xe3dacb, 0xb5482f, 0x2f6db5,
                0x9a6b00, 0xc0392b, 0xb5482f, 0x9a6b00,
            ],
            ["▬", "┄", "●", "─"],
        ),
        Skin {
            name: "Моно".into(),
            background: None,
            text: Color::Reset,
            muted: Color::Gray,
            dim: Color::DarkGray,
            line: Color::DarkGray,
            selection: Color::DarkGray,
            placeholder: Color::Black,
            accent: Color::White,
            accent_alt: Color::Gray,
            warning: Color::White,
            heart: Color::White,
            accent_ytm: Color::White,
            accent_sc: Color::White,
            bar_fill: "=".into(),
            bar_empty: "-".into(),
            knob: "O".into(),
            rule: "-".into(),
            icons: Default::default(),
            layout: SkinLayout::default(),
        },
    ]
}

/// Скин из JSON-файла: всё, что не указано, берётся из скина «Терминал».
///
/// ```json
/// {
///   "name": "Мой скин",
///   "colors": { "background": "#101018", "text": "#e0e0e0", "accent": "#ffb000" },
///   "glyphs": { "bar_fill": "━", "bar_empty": "─", "knob": "●", "rule": "─" }
/// }
/// ```
///
/// Цвет — `#rrggbb`, имя ANSI-цвета (`cyan`, `lightblue`, `darkgray`…), номер
/// 0–255 или `reset` (цвет терминала).
#[derive(Deserialize, Default)]
#[serde(default)]
struct SkinFile {
    name: Option<String>,
    colors: SkinColors,
    glyphs: SkinGlyphs,
    icons: std::collections::BTreeMap<String, String>,
    layout: LayoutFile,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct LayoutFile {
    frame: Option<String>,
    player_width: Option<u16>,
    player_side: Option<String>,
    margin: Option<u16>,
    tabs: Option<bool>,
    footer: Option<bool>,
    divider: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SkinColors {
    background: Option<String>,
    text: Option<String>,
    muted: Option<String>,
    dim: Option<String>,
    line: Option<String>,
    selection: Option<String>,
    placeholder: Option<String>,
    accent: Option<String>,
    accent_alt: Option<String>,
    warning: Option<String>,
    heart: Option<String>,
    accent_ytm: Option<String>,
    accent_sc: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SkinGlyphs {
    bar_fill: Option<String>,
    bar_empty: Option<String>,
    knob: Option<String>,
    rule: Option<String>,
}

fn parse_color(raw: &str) -> Option<Color> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("reset") || raw.eq_ignore_ascii_case("default") {
        return Some(Color::Reset);
    }
    Color::from_str(raw).ok()
}

/// Один видимый символ: длинные строки ломали бы ширину полос.
fn one_glyph(raw: Option<String>, fallback: &str) -> String {
    use unicode_width::UnicodeWidthStr;
    raw.filter(|g| g.chars().count() == 1 && g.width() == 1)
        .unwrap_or_else(|| fallback.to_owned())
}

pub fn parse_skin(json: &str, fallback_name: &str) -> Option<Skin> {
    let file: SkinFile = serde_json::from_str(json).ok()?;
    let mut skin = Skin::terminal();
    skin.name = file
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| fallback_name.to_owned());
    let c = file.colors;
    let set = |slot: &mut Color, raw: Option<String>| {
        if let Some(color) = raw.as_deref().and_then(parse_color) {
            *slot = color;
        }
    };
    if let Some(bg) = c.background.as_deref().and_then(parse_color) {
        skin.background = (bg != Color::Reset).then_some(bg);
    }
    set(&mut skin.text, c.text);
    set(&mut skin.muted, c.muted);
    set(&mut skin.dim, c.dim);
    set(&mut skin.line, c.line);
    set(&mut skin.selection, c.selection);
    skin.placeholder = skin.selection;
    set(&mut skin.placeholder, c.placeholder);
    set(&mut skin.accent, c.accent);
    // Не указанные акценты повторяют главный, чтобы скин из одного цвета выглядел цельно.
    skin.accent_alt = skin.accent;
    skin.accent_ytm = skin.accent;
    skin.accent_sc = skin.accent;
    set(&mut skin.accent_alt, c.accent_alt);
    set(&mut skin.warning, c.warning);
    set(&mut skin.heart, c.heart);
    set(&mut skin.accent_ytm, c.accent_ytm);
    set(&mut skin.accent_sc, c.accent_sc);
    let g = file.glyphs;
    skin.bar_fill = one_glyph(g.bar_fill, &skin.bar_fill);
    skin.bar_empty = one_glyph(g.bar_empty, &skin.bar_empty);
    skin.knob = one_glyph(g.knob, &skin.knob);
    skin.rule = one_glyph(g.rule, &skin.rule);
    for icon in Icon::ALL {
        if let Some(raw) = file.icons.get(icon.key())
            && valid_icon(icon, raw)
        {
            skin.icons[icon.index()] = raw.clone();
        }
    }
    let l = file.layout;
    let layout = &mut skin.layout;
    if let Some(frame) = l
        .frame
        .and_then(|f| WindowFrame::ALL.into_iter().find(|w| w.key() == f.trim()))
    {
        layout.frame = frame;
    }
    if let Some(width) = l.player_width {
        layout.player_width = width.clamp(PLAYER_WIDTH_RANGE.0, PLAYER_WIDTH_RANGE.1);
    }
    if let Some(side) = l.player_side {
        layout.player_right = side.trim().eq_ignore_ascii_case("right");
    }
    if let Some(margin) = l.margin {
        layout.margin = margin.min(MARGIN_MAX);
    }
    layout.show_tabs = l.tabs.unwrap_or(layout.show_tabs);
    layout.show_footer = l.footer.unwrap_or(layout.show_footer);
    layout.divider = one_glyph(l.divider, &layout.divider);
    Some(skin)
}

/// Значок: непустой, без управляющих символов и не шире своего места.
pub fn valid_icon(icon: Icon, raw: &str) -> bool {
    use unicode_width::UnicodeWidthStr;
    let width = raw.width();
    !raw.is_empty() && !raw.chars().any(char::is_control) && width >= 1 && width <= icon.max_cells()
}

/// Цвет для файла скина: `#rrggbb`, номер 0–255 или имя цвета терминала.
fn color_text(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Indexed(i) => i.to_string(),
        Color::Reset => "reset".into(),
        other => other.to_string().to_lowercase(),
    }
}

/// Скин в формате файла из папки `skins`.
pub fn to_json(skin: &Skin) -> String {
    let colors = serde_json::json!({
        "background": skin.background.map_or_else(|| "reset".into(), color_text),
        "text": color_text(skin.text),
        "muted": color_text(skin.muted),
        "dim": color_text(skin.dim),
        "line": color_text(skin.line),
        "selection": color_text(skin.selection),
        "placeholder": color_text(skin.placeholder),
        "accent": color_text(skin.accent),
        "accent_alt": color_text(skin.accent_alt),
        "warning": color_text(skin.warning),
        "heart": color_text(skin.heart),
        "accent_ytm": color_text(skin.accent_ytm),
        "accent_sc": color_text(skin.accent_sc),
    });
    let glyphs = serde_json::json!({
        "bar_fill": skin.bar_fill,
        "bar_empty": skin.bar_empty,
        "knob": skin.knob,
        "rule": skin.rule,
    });
    let icons: serde_json::Map<String, serde_json::Value> = Icon::ALL
        .into_iter()
        .filter(|icon| !skin.icons[icon.index()].is_empty())
        .map(|icon| (icon.key().into(), skin.icons[icon.index()].clone().into()))
        .collect();
    let l = &skin.layout;
    let layout = serde_json::json!({
        "frame": l.frame.key(),
        "player_width": l.player_width,
        "player_side": if l.player_right { "right" } else { "left" },
        "margin": l.margin,
        "tabs": l.show_tabs,
        "footer": l.show_footer,
        "divider": l.divider,
    });
    serde_json::to_string_pretty(&serde_json::json!({
        "name": skin.name,
        "colors": colors,
        "glyphs": glyphs,
        "icons": icons,
        "layout": layout,
    }))
    .unwrap_or_default()
}

/// Сохраняет скин в папку `skins`; возвращает путь к файлу.
pub fn save(skin: &Skin) -> std::io::Result<PathBuf> {
    let dir = skins_dir();
    std::fs::create_dir_all(&dir)?;
    let stem: String = skin
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("{stem}.json"));
    crate::config::atomic_write(&path, to_json(skin).as_bytes())?;
    Ok(path)
}

/// Текущий скин целиком.
pub fn current() -> Skin {
    with(Skin::clone)
}

/// Папка своих скинов.
pub fn skins_dir() -> PathBuf {
    crate::config::app_data_dir().join("skins")
}

fn user_skins(dir: &Path) -> Vec<Skin> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|path| {
            let stem = path.file_stem()?.to_string_lossy().into_owned();
            let raw = std::fs::read_to_string(path).ok()?;
            parse_skin(&raw, &stem)
        })
        .collect()
}

/// Все скины: встроенные, затем свои из папки `skins`.
pub fn available() -> Vec<Skin> {
    let mut skins = builtin();
    for skin in user_skins(&skins_dir()) {
        if !skins.iter().any(|s| s.name == skin.name) {
            skins.push(skin);
        }
    }
    skins
}

thread_local! {
    static CURRENT: RefCell<Skin> = RefCell::new(Skin::terminal());
}

/// Включает скин по имени; неизвестное имя — скин «Терминал». Возвращает имя.
pub fn apply(name: &str) -> String {
    let skin = available()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(Skin::terminal);
    let name = skin.name.clone();
    set(skin);
    name
}

pub fn set(skin: Skin) {
    CURRENT.with(|current| *current.borrow_mut() = skin);
}

fn with<T>(read: impl FnOnce(&Skin) -> T) -> T {
    CURRENT.with(|current| read(&current.borrow()))
}

pub fn current_name() -> String {
    with(|s| s.name.clone())
}
pub fn background() -> Option<Color> {
    with(|s| s.background)
}
pub fn text() -> Color {
    with(|s| s.text)
}
pub fn muted() -> Color {
    with(|s| s.muted)
}
pub fn dim() -> Color {
    with(|s| s.dim)
}
pub fn line() -> Color {
    with(|s| s.line)
}
pub fn selection() -> Color {
    with(|s| s.selection)
}
pub fn placeholder() -> Color {
    with(|s| s.placeholder)
}
pub fn accent() -> Color {
    with(|s| s.accent)
}
pub fn accent_alt() -> Color {
    with(|s| s.accent_alt)
}
pub fn warning() -> Color {
    with(|s| s.warning)
}
pub fn heart() -> Color {
    with(|s| s.heart)
}
pub fn accent_ytm() -> Color {
    with(|s| s.accent_ytm)
}
pub fn accent_sc() -> Color {
    with(|s| s.accent_sc)
}
/// Полоса из `filled` заполненных символов.
pub fn bar_fill(count: usize) -> String {
    with(|s| plain_or(&s.bar_fill, "=").repeat(count))
}
pub fn bar_empty(count: usize) -> String {
    with(|s| plain_or(&s.bar_empty, "-").repeat(count))
}
pub fn knob() -> String {
    with(|s| plain_or(&s.knob, "O"))
}
pub fn rule(count: usize) -> String {
    with(|s| plain_or(&s.rule, "-").repeat(count))
}
/// Свой значок скина, если он задан.
pub fn icon(icon: Icon) -> Option<String> {
    with(|s| Some(s.icons[icon.index()].clone()).filter(|i| !i.is_empty()))
}
/// Значок или `fallback`.
pub fn icon_or(icon_kind: Icon, fallback: &str) -> String {
    icon(icon_kind).unwrap_or_else(|| fallback.to_owned())
}
thread_local! {
    static ASCII: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    static PLAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Только ASCII в полосах и разделителях: текстовая консоль Linux без X.
pub fn set_plain_glyphs(plain: bool) {
    PLAIN.with(|flag| flag.set(plain));
}

/// Символ скина или ASCII-замена, если терминал умеет только ASCII.
fn plain_or(glyph: &str, fallback: &str) -> String {
    if PLAIN.with(std::cell::Cell::get) && !glyph.is_ascii() {
        fallback.to_owned()
    } else {
        glyph.to_owned()
    }
}

/// Разделитель колонок с учётом ASCII-терминала.
pub fn divider() -> String {
    with(|s| plain_or(&s.layout.divider, "|"))
}

/// Простые значки (старая консоль Windows не рисует ▶ и подобные символы).
pub fn set_ascii(ascii: bool) {
    ASCII.with(|flag| flag.set(ascii));
}

/// Метка перед строкой списка: играющий трек, курсор или пусто (две ячейки).
pub fn row_prefix(playing: bool, selected: bool) -> String {
    let ascii = ASCII.with(std::cell::Cell::get);
    if playing {
        format!("{} ", icon_or(Icon::Playing, if ascii { "*" } else { "▶" }))
    } else if selected {
        format!("{} ", icon_or(Icon::Cursor, ">"))
    } else {
        "  ".into()
    }
}
pub fn layout() -> SkinLayout {
    with(|s| s.layout.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skin_file_overrides_only_what_it_names() {
        let skin = parse_skin(
            r##"{"colors": {"background": "#101018", "accent": "lightgreen", "heart": "196"},
                "glyphs": {"knob": "◆", "bar_fill": "too long"}}"##,
            "файл",
        )
        .unwrap();
        assert_eq!(skin.name, "файл");
        assert_eq!(skin.background, Some(Color::Rgb(0x10, 0x10, 0x18)));
        assert_eq!(skin.accent, Color::LightGreen);
        assert_eq!(
            skin.accent_sc,
            Color::LightGreen,
            "акценты повторяют главный"
        );
        assert_eq!(skin.heart, Color::Indexed(196));
        assert_eq!(skin.knob, "◆");
        assert_eq!(skin.bar_fill, "━", "строка длиннее символа отброшена");
        assert_eq!(skin.text, Color::Reset);
    }

    #[test]
    fn icons_and_layout_round_trip_and_bad_values_are_dropped() {
        let mut skin = Skin::terminal();
        skin.name = "x".into();
        skin.icons[Icon::Play.index()] = "▷".into();
        skin.icons[Icon::Cursor.index()] = "»".into();
        skin.layout = SkinLayout {
            frame: WindowFrame::Double,
            player_width: 55,
            player_right: true,
            margin: 0,
            show_tabs: false,
            show_footer: false,
            divider: "┃".into(),
        };
        assert_eq!(parse_skin(&to_json(&skin), "x").unwrap(), skin);

        let bad = parse_skin(
            r#"{"icons": {"cursor": "->", "play": "", "next": "abcd", "pause": "⏸"},
                "layout": {"player_width": 99, "margin": 40, "frame": "wavy"}}"#,
            "y",
        )
        .unwrap();
        assert_eq!(bad.icons[Icon::Cursor.index()], "", "курсор — одна ячейка");
        assert_eq!(bad.icons[Icon::Play.index()], "");
        assert_eq!(bad.icons[Icon::Next.index()], "", "не шире трёх ячеек");
        assert_eq!(bad.icons[Icon::Pause.index()], "⏸");
        assert_eq!(bad.layout.player_width, PLAYER_WIDTH_RANGE.1);
        assert_eq!(bad.layout.margin, MARGIN_MAX);
        assert_eq!(bad.layout.frame, WindowFrame::None);
    }

    #[test]
    fn every_builtin_skin_survives_a_save_and_load() {
        for skin in builtin() {
            let back = parse_skin(&to_json(&skin), "x").unwrap();
            assert_eq!(back, skin, "{}", skin.name);
        }
    }

    #[test]
    fn broken_json_is_skipped_and_builtins_have_unique_names() {
        assert!(parse_skin("{oops", "x").is_none());
        let names: Vec<_> = builtin().into_iter().map(|s| s.name).collect();
        let mut unique = names.clone();
        unique.dedup();
        assert_eq!(names, unique);
    }

    #[test]
    fn apply_switches_colors_and_unknown_names_fall_back() {
        assert_eq!(apply("Неон"), "Неон");
        assert_eq!(accent(), Color::Rgb(0xff, 0x2a, 0x6d));
        assert!(background().is_some());
        assert_eq!(apply("нет такого"), "Терминал");
        assert_eq!(accent(), Color::Cyan);
        assert_eq!(background(), None);
    }
}
