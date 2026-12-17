//! Переназначение клавиш из меню кастомизации (`T`).
//!
//! Настройка хранит только изменённые действия: `"keys": {"play_pause": "k"}`.
//! Нажатая своя клавиша подменяется клавишей по умолчанию, поэтому обработчик
//! команд остаётся прежним. Клавиша, занятая другим действием, меняется с ним
//! местами: ни одно действие не теряет клавишу.

use crossterm::event::KeyCode;
use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PlayPause,
    Next,
    Previous,
    SeekForward,
    SeekBack,
    VolumeUp,
    VolumeDown,
    Shuffle,
    Repeat,
    View,
    Cover,
    Palette,
    Visualizer,
    Search,
    Like,
    TrackRadio,
    Favorite,
    Crossfade,
    Sort,
    Settings,
    Help,
    Customize,
    Quit,
}

impl Action {
    pub const ALL: [Action; 23] = [
        Action::PlayPause,
        Action::Next,
        Action::Previous,
        Action::SeekForward,
        Action::SeekBack,
        Action::VolumeUp,
        Action::VolumeDown,
        Action::Shuffle,
        Action::Repeat,
        Action::View,
        Action::Cover,
        Action::Palette,
        Action::Visualizer,
        Action::Search,
        Action::Like,
        Action::TrackRadio,
        Action::Favorite,
        Action::Crossfade,
        Action::Sort,
        Action::Settings,
        Action::Help,
        Action::Customize,
        Action::Quit,
    ];

    /// Имя в настройках.
    pub fn id(self) -> &'static str {
        match self {
            Action::PlayPause => "play_pause",
            Action::Next => "next",
            Action::Previous => "previous",
            Action::SeekForward => "seek_forward",
            Action::SeekBack => "seek_back",
            Action::VolumeUp => "volume_up",
            Action::VolumeDown => "volume_down",
            Action::Shuffle => "shuffle",
            Action::Repeat => "repeat",
            Action::View => "view",
            Action::Cover => "cover",
            Action::Palette => "palette",
            Action::Visualizer => "visualizer",
            Action::Search => "search",
            Action::Like => "like",
            Action::TrackRadio => "track_radio",
            Action::Favorite => "favorite",
            Action::Crossfade => "crossfade",
            Action::Sort => "sort",
            Action::Settings => "settings",
            Action::Help => "help",
            Action::Customize => "customize",
            Action::Quit => "quit",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::PlayPause => "Пауза / играть",
            Action::Next => "Следующий трек",
            Action::Previous => "Предыдущий трек",
            Action::SeekForward => "Вперёд 10 с",
            Action::SeekBack => "Назад 10 с",
            Action::VolumeUp => "Громче",
            Action::VolumeDown => "Тише",
            Action::Shuffle => "Перемешивание",
            Action::Repeat => "Повтор",
            Action::View => "Вид плеера",
            Action::Cover => "Обложка",
            Action::Palette => "Символы обложки",
            Action::Visualizer => "Визуализатор",
            Action::Search => "Поиск",
            Action::Like => "Сердечко",
            Action::TrackRadio => "Радио по треку",
            Action::Favorite => "Станция в избранное",
            Action::Crossfade => "Плавный переход",
            Action::Sort => "Сортировка",
            Action::Settings => "Настройки",
            Action::Help => "Справка",
            Action::Customize => "Кастомизация",
            Action::Quit => "Выход",
        }
    }

    pub fn default_key(self) -> KeyCode {
        KeyCode::Char(match self {
            Action::PlayPause => ' ',
            Action::Next => 'n',
            Action::Previous => 'p',
            Action::SeekForward => return KeyCode::Right,
            Action::SeekBack => return KeyCode::Left,
            Action::VolumeUp => '+',
            Action::VolumeDown => '-',
            Action::Shuffle => 'z',
            Action::Repeat => 'r',
            Action::View => return KeyCode::Tab,
            Action::Cover => 'v',
            Action::Palette => 'g',
            Action::Visualizer => 'e',
            Action::Search => '/',
            Action::Like => 'l',
            Action::TrackRadio => 'w',
            Action::Favorite => 'b',
            Action::Crossfade => 'x',
            Action::Sort => 's',
            Action::Settings => 'o',
            Action::Help => '?',
            Action::Customize => 't',
            Action::Quit => 'q',
        })
    }
}

/// Имя клавиши для настроек и подписей.
pub fn key_name(code: KeyCode) -> String {
    match code {
        KeyCode::Char(' ') => "space".into(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Tab => "tab".into(),
        KeyCode::Enter => "enter".into(),
        KeyCode::Backspace => "backspace".into(),
        KeyCode::Left => "←".into(),
        KeyCode::Right => "→".into(),
        KeyCode::Up => "↑".into(),
        KeyCode::Down => "↓".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::PageUp => "pageup".into(),
        KeyCode::PageDown => "pagedown".into(),
        KeyCode::Insert => "insert".into(),
        KeyCode::Delete => "delete".into(),
        KeyCode::F(n) => format!("f{n}"),
        _ => "?".into(),
    }
}

pub fn parse_key(raw: &str) -> Option<KeyCode> {
    let lower = raw.trim().to_lowercase();
    Some(match lower.as_str() {
        "space" => KeyCode::Char(' '),
        "tab" => KeyCode::Tab,
        "enter" => KeyCode::Enter,
        "backspace" => KeyCode::Backspace,
        "←" | "left" => KeyCode::Left,
        "→" | "right" => KeyCode::Right,
        "↑" | "up" => KeyCode::Up,
        "↓" | "down" => KeyCode::Down,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "insert" => KeyCode::Insert,
        "delete" => KeyCode::Delete,
        _ => {
            if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
                && (1..=12).contains(&n)
            {
                return Some(KeyCode::F(n));
            }
            let mut chars = raw.trim().chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if !c.is_control() => KeyCode::Char(c),
                _ => return None,
            }
        }
    })
}

/// Клавиши, которые нельзя занять: ими управляется само меню и списки.
pub fn reserved(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::Esc | KeyCode::Enter | KeyCode::Up | KeyCode::Down | KeyCode::Backspace
    )
}

/// Клавиша действия с учётом настроек.
pub fn key_for(keys: &BTreeMap<String, String>, action: Action) -> KeyCode {
    keys.get(action.id())
        .and_then(|raw| parse_key(raw))
        .filter(|code| !reserved(*code))
        .unwrap_or_else(|| action.default_key())
}

/// Ставит действию клавишу; действие, у которого она была, получает прежнюю.
pub fn assign(keys: &mut BTreeMap<String, String>, action: Action, code: KeyCode) {
    let old = key_for(keys, action);
    if let Some(other) = Action::ALL
        .into_iter()
        .find(|a| *a != action && key_for(keys, *a) == code)
    {
        store(keys, other, old);
    }
    store(keys, action, code);
}

fn store(keys: &mut BTreeMap<String, String>, action: Action, code: KeyCode) {
    if code == action.default_key() {
        keys.remove(action.id());
    } else {
        keys.insert(action.id().into(), key_name(code));
    }
}

thread_local! {
    /// Своя клавиша → клавиша по умолчанию того же действия.
    static REMAP: RefCell<Vec<(KeyCode, KeyCode)>> = const { RefCell::new(Vec::new()) };
}

/// Включает раскладку из настроек.
pub fn apply(keys: &BTreeMap<String, String>) {
    let table = Action::ALL
        .into_iter()
        .filter_map(|action| {
            let key = key_for(keys, action);
            (key != action.default_key()).then_some((key, action.default_key()))
        })
        .collect();
    REMAP.with(|remap| *remap.borrow_mut() = table);
}

/// Клавиша, которую увидит обработчик команд.
pub fn remap(code: KeyCode) -> KeyCode {
    REMAP.with(|remap| {
        let table = remap.borrow();
        if let Some((_, to)) = table.iter().find(|(from, _)| *from == code) {
            return *to;
        }
        // Заглавная буква работает как строчная, если её не заняли отдельно.
        if let KeyCode::Char(c) = code
            && c.is_uppercase()
        {
            let lower = KeyCode::Char(c.to_lowercase().next().unwrap_or(c));
            if let Some((_, to)) = table.iter().find(|(from, _)| *from == lower) {
                return match to {
                    KeyCode::Char(t) if t.is_alphabetic() => {
                        KeyCode::Char(t.to_uppercase().next().unwrap_or(*t))
                    }
                    other => *other,
                };
            }
        }
        code
    })
}

/// Подпись клавиши действия для подсказок внизу.
pub fn label(action: Action) -> String {
    let default = action.default_key();
    let current = REMAP.with(|remap| {
        remap
            .borrow()
            .iter()
            .find(|(_, to)| *to == default)
            .map(|(from, _)| *from)
    });
    key_name(current.unwrap_or(default))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rebound_key_runs_its_action_and_a_taken_key_swaps() {
        let mut keys = BTreeMap::new();
        assign(&mut keys, Action::PlayPause, KeyCode::Char('k'));
        apply(&keys);
        assert_eq!(remap(KeyCode::Char('k')), KeyCode::Char(' '));
        assert_eq!(label(Action::PlayPause), "k");
        assert_eq!(keys.get("play_pause").map(String::as_str), Some("k"));

        // «n» занята «Следующим треком»: тот получает прежнюю клавишу паузы («k»).
        assign(&mut keys, Action::PlayPause, KeyCode::Char('n'));
        apply(&keys);
        assert_eq!(remap(KeyCode::Char('n')), KeyCode::Char(' '));
        assert_eq!(remap(KeyCode::Char('k')), KeyCode::Char('n'));
        assert_eq!(remap(KeyCode::Char('K')), KeyCode::Char('N'));
        assert_eq!(key_for(&keys, Action::Next), KeyCode::Char('k'));

        // Возврат к клавише по умолчанию убирает запись.
        assign(&mut keys, Action::PlayPause, KeyCode::Char(' '));
        assign(&mut keys, Action::Next, KeyCode::Char('n'));
        assert!(keys.is_empty(), "{keys:?}");
        apply(&keys);
        assert_eq!(remap(KeyCode::Char('n')), KeyCode::Char('n'));
    }

    #[test]
    fn key_names_round_trip_and_reserved_keys_are_ignored() {
        for code in [
            KeyCode::Char(' '),
            KeyCode::Char('ж'),
            KeyCode::Tab,
            KeyCode::Left,
            KeyCode::F(7),
            KeyCode::Delete,
        ] {
            assert_eq!(parse_key(&key_name(code)), Some(code));
        }
        assert_eq!(parse_key("ab"), None);
        let mut keys = BTreeMap::new();
        keys.insert("quit".into(), "enter".into());
        assert_eq!(key_for(&keys, Action::Quit), KeyCode::Char('q'));
    }
}
