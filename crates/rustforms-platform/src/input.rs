//! Клавиши и сочетания, общие для обоих фреймворков.

#[cfg(not(target_os = "freeos"))]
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

#[cfg(not(target_os = "freeos"))]
pub fn modifiers(state: ModifiersState) -> Modifiers {
    let command = if cfg!(target_os = "macos") {
        state.super_key()
    } else {
        // Ctrl+Alt — это AltGr, им набирают символы.
        state.control_key() && !state.alt_key()
    };
    Modifiers { shift: state.shift_key(), command }
}

#[cfg(not(target_os = "freeos"))]
/// `KeyA` → `A`, `Digit1` → `1`; остальные имена как есть (`Enter`, `ArrowUp`, `F5`).
pub fn key_name(code: KeyCode) -> String {
    let name = format!("{code:?}");
    name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit")).unwrap_or(&name).to_owned()
}

#[cfg(not(target_os = "freeos"))]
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

/// FossAi: клавиша из события окна стола. `code` — символ с учётом раскладки или
/// `WIN_KEY_NAMED + n`, `mods` — маска `WIN_MOD_*`, `latin` — буква клавиши в раскладке US
/// (по ней узнаются сочетания и в русской раскладке). Ответ — клавиша контролов и имя в духе
/// winit (`A`, `F3`, `Enter`, `ArrowDown`) для `KeyDown` и `InputGestureText`.
#[cfg(target_os = "freeos")]
pub fn fossai_key(code: u32, mods: i32, latin: u32) -> (Option<Key>, String) {
    use crate::fossai::{WIN_KEY_NAMED, WIN_MOD_ALT, WIN_MOD_CTRL};
    let command = mods & WIN_MOD_CTRL != 0 && mods & WIN_MOD_ALT == 0;
    if code >= WIN_KEY_NAMED {
        let (key, name) = match code - WIN_KEY_NAMED {
            1 => (Some(Key::Left), "ArrowLeft"),
            2 => (Some(Key::Right), "ArrowRight"),
            3 => (Some(Key::Up), "ArrowUp"),
            4 => (Some(Key::Down), "ArrowDown"),
            5 => (Some(Key::Home), "Home"),
            6 => (Some(Key::End), "End"),
            7 => (None, "PageUp"),
            8 => (None, "PageDown"),
            9 => (Some(Key::Delete), "Delete"),
            10 => (None, "ContextMenu"),
            11 => (None, "Insert"),
            n @ 12..=23 => return (None, format!("F{}", n - 11)),
            24 => (None, "ShiftLeft"),
            25 => (None, "ControlLeft"),
            26 => (None, "AltLeft"),
            _ => (None, ""),
        };
        return (key, name.to_owned());
    }
    let latin = char::from_u32(latin).filter(char::is_ascii_graphic).map(|c| c.to_ascii_uppercase());
    match code {
        8 if latin.is_none() || !command => return (Some(Key::Backspace), "Backspace".into()),
        9 => return (Some(Key::Tab), "Tab".into()),
        10 | 13 => return (Some(Key::Enter), "Enter".into()),
        27 => return (Some(Key::Escape), "Escape".into()),
        32 => return (Some(Key::Space), "Space".into()),
        127 => return (Some(Key::Delete), "Delete".into()),
        _ => {}
    }
    let name = latin.map(String::from).unwrap_or_default();
    let key = match latin {
        Some('A') if command => Some(Key::SelectAll),
        Some('C') if command => Some(Key::Copy),
        Some('X') if command => Some(Key::Cut),
        Some('V') if command => Some(Key::Paste),
        _ => None,
    };
    (key, name)
}

/// FossAi: модификаторы из маски `WIN_MOD_*`.
#[cfg(target_os = "freeos")]
pub fn fossai_modifiers(mods: i32) -> Modifiers {
    use crate::fossai::{WIN_MOD_ALT, WIN_MOD_CTRL, WIN_MOD_SHIFT};
    Modifiers { shift: mods & WIN_MOD_SHIFT != 0, command: mods & WIN_MOD_CTRL != 0 && mods & WIN_MOD_ALT == 0 }
}
