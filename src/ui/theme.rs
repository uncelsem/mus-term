//! Цвета интерфейса берутся из 16-цветной палитры терминала пользователя.
//!
//! Роли ссылаются на ANSI-цвета, а не на RGB: тема терминала (Catppuccin, Gruvbox,
//! Nord, светлая или тёмная) сама решает, как они выглядят. Цвета обложек и
//! визуализатора по-прежнему берутся из картинки трека.

use ratatui::style::Color;

/// Основной текст: цвет переднего плана терминала.
pub const TEXT: Color = Color::Reset;
/// Второстепенный текст: исполнитель, подсказки, время.
pub const MUTED: Color = Color::Gray;
/// Приглушённый текст: плейсхолдеры, дальние строки текста песни.
pub const DIM: Color = Color::DarkGray;
/// Разделители и пустая часть полос прогресса.
pub const LINE: Color = Color::DarkGray;
/// Фон выбранной строки или наведённого пункта.
pub const SELECTION: Color = Color::DarkGray;
/// Фон заглушки обложки, пока картинка грузится.
pub const PLACEHOLDER: Color = Color::Black;
/// Акцент YouTube Music: кнопки, выбранная карточка.
pub const ACCENT_YTM: Color = Color::Magenta;
/// Акцент SoundCloud: выбранная и играющая карточка.
pub const ACCENT_SC: Color = Color::Yellow;
/// Сохранённый трек (сердечко).
pub const HEART: Color = Color::Red;
