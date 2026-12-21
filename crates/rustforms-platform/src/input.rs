//! Клавиши и сочетания, общие для обоих фреймворков.

use winit::keyboard::{KeyCode, ModifiersState};

/// Клавиши, на которые реагируют контролы. Набор текста приходит отдельно.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Escape,
    Home,
    End,
    Backspace,
    Delete,
    Enter,
    Space,
    Tab,
    SelectAll,
    Copy,
    Cut,
    Paste,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    /// Ctrl, а на macOS — Cmd.
    pub command: bool,
}

pub fn modifiers(state: ModifiersState) -> Modifiers {
    let command = if cfg!(target_os = "macos") {
        state.super_key()
    } else {
        // Ctrl+Alt — это AltGr, им набирают символы.
        state.control_key() && !state.alt_key()
    };
    Modifiers { shift: state.shift_key(), command }
}

/// `KeyA` → `A`, `Digit1` → `1`; остальные имена как есть (`Enter`, `ArrowUp`, `F5`).
pub fn key_name(code: KeyCode) -> String {
    let name = format!("{code:?}");
    name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit")).unwrap_or(&name).to_owned()
}

/// Сочетания определяются по физической клавише, чтобы работать в русской раскладке.
pub fn map_key(code: KeyCode, mods: Modifiers) -> Option<Key> {
    Some(match code {
        KeyCode::ArrowLeft => Key::Left,
        KeyCode::ArrowRight => Key::Right,
        KeyCode::ArrowUp => Key::Up,
        KeyCode::ArrowDown => Key::Down,
        KeyCode::Escape => Key::Escape,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Enter | KeyCode::NumpadEnter => Key::Enter,
        KeyCode::Space => Key::Space,
        KeyCode::Tab => Key::Tab,
        KeyCode::KeyA if mods.command => Key::SelectAll,
        KeyCode::KeyC if mods.command => Key::Copy,
        KeyCode::KeyX if mods.command => Key::Cut,
        KeyCode::KeyV if mods.command => Key::Paste,
        _ => return None,
    })
}
