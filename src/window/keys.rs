//! Перевод событий окна в события терминала: интерфейс плеера обрабатывает их как обычно.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MediaKeyCode};
use winit::event::{ElementState, KeyEvent as WinitKey};
use winit::keyboard::{Key, ModifiersState, NamedKey};

pub fn modifiers(state: ModifiersState) -> KeyModifiers {
    let mut out = KeyModifiers::NONE;
    if state.shift_key() {
        out |= KeyModifiers::SHIFT;
    }
    if state.control_key() {
        out |= KeyModifiers::CONTROL;
    }
    if state.alt_key() {
        out |= KeyModifiers::ALT;
    }
    if state.super_key() {
        out |= KeyModifiers::SUPER;
    }
    out
}

pub fn key(event: &WinitKey, state: ModifiersState) -> Option<KeyEvent> {
    if event.state != ElementState::Pressed {
        return None;
    }
    let mut mods = modifiers(state);
    let code = match &event.logical_key {
        Key::Named(named) => named_key(*named, &mut mods)?,
        Key::Character(text) => {
            let mut chars = text.chars();
            let first = chars.next()?;
            // AltGr в Windows приходит как Ctrl+Alt: символ уже набран, модификаторы лишние.
            if cfg!(windows) && state.control_key() && state.alt_key() {
                mods.remove(KeyModifiers::CONTROL | KeyModifiers::ALT);
            }
            KeyCode::Char(first)
        }
        _ => return None,
    };
    let kind = if event.repeat {
        KeyEventKind::Repeat
    } else {
        KeyEventKind::Press
    };
    Some(KeyEvent::new_with_kind(code, mods, kind))
}

fn named_key(named: NamedKey, mods: &mut KeyModifiers) -> Option<KeyCode> {
    Some(match named {
        NamedKey::Enter => KeyCode::Enter,
        NamedKey::Escape => KeyCode::Esc,
        NamedKey::Backspace => KeyCode::Backspace,
        NamedKey::Tab if mods.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
        NamedKey::Tab => KeyCode::Tab,
        NamedKey::Space => KeyCode::Char(' '),
        NamedKey::ArrowUp => KeyCode::Up,
        NamedKey::ArrowDown => KeyCode::Down,
        NamedKey::ArrowLeft => KeyCode::Left,
        NamedKey::ArrowRight => KeyCode::Right,
        NamedKey::Home => KeyCode::Home,
        NamedKey::End => KeyCode::End,
        NamedKey::PageUp => KeyCode::PageUp,
        NamedKey::PageDown => KeyCode::PageDown,
        NamedKey::Delete => KeyCode::Delete,
        NamedKey::Insert => KeyCode::Insert,
        NamedKey::F1 => KeyCode::F(1),
        NamedKey::F2 => KeyCode::F(2),
        NamedKey::F3 => KeyCode::F(3),
        NamedKey::F4 => KeyCode::F(4),
        NamedKey::F5 => KeyCode::F(5),
        NamedKey::F6 => KeyCode::F(6),
        NamedKey::F7 => KeyCode::F(7),
        NamedKey::F8 => KeyCode::F(8),
        NamedKey::F9 => KeyCode::F(9),
        NamedKey::F10 => KeyCode::F(10),
        NamedKey::F12 => KeyCode::F(12),
        NamedKey::MediaPlayPause => KeyCode::Media(MediaKeyCode::PlayPause),
        NamedKey::MediaPlay => KeyCode::Media(MediaKeyCode::Play),
        NamedKey::MediaPause => KeyCode::Media(MediaKeyCode::Pause),
        NamedKey::MediaStop => KeyCode::Media(MediaKeyCode::Stop),
        NamedKey::MediaTrackNext => KeyCode::Media(MediaKeyCode::TrackNext),
        NamedKey::MediaTrackPrevious => KeyCode::Media(MediaKeyCode::TrackPrevious),
        NamedKey::AudioVolumeUp => KeyCode::Media(MediaKeyCode::RaiseVolume),
        NamedKey::AudioVolumeDown => KeyCode::Media(MediaKeyCode::LowerVolume),
        NamedKey::AudioVolumeMute => KeyCode::Media(MediaKeyCode::MuteVolume),
        _ => return None,
    })
}
