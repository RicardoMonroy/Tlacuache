//! Conversion from crossterm key events to the core's `Key`

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tlacuache_tui_core::keymap::{Key, KeyName};

/// The `Key` for a crossterm event, or `None` for keys the keymap can't bind
/// (media keys, bare modifiers…)
pub fn key_from_event(event: &KeyEvent) -> Option<Key> {
    let mut shift = event.modifiers.contains(KeyModifiers::SHIFT);
    let name = match event.code {
        KeyCode::Char(c) => KeyName::Char(c),
        KeyCode::F(n) => KeyName::F(n),
        KeyCode::Up => KeyName::Up,
        KeyCode::Down => KeyName::Down,
        KeyCode::Left => KeyName::Left,
        KeyCode::Right => KeyName::Right,
        KeyCode::Enter => KeyName::Enter,
        KeyCode::Esc => KeyName::Escape,
        KeyCode::Backspace => KeyName::Backspace,
        KeyCode::Tab => KeyName::Tab,
        KeyCode::BackTab => {
            shift = true;
            KeyName::Tab
        }
        KeyCode::Delete => KeyName::Delete,
        KeyCode::Insert => KeyName::Insert,
        KeyCode::Home => KeyName::Home,
        KeyCode::End => KeyName::End,
        KeyCode::PageUp => KeyName::PageUp,
        KeyCode::PageDown => KeyName::PageDown,
        _ => return None,
    };
    Some(Key::new(
        name,
        event.modifiers.contains(KeyModifiers::CONTROL),
        event.modifiers.contains(KeyModifiers::ALT),
        shift,
    ))
}

/// A character typed without Ctrl/Alt (goes to the quick filter)
pub fn typed_char(event: &KeyEvent) -> Option<char> {
    match event.code {
        KeyCode::Char(c) if (event.modifiers - KeyModifiers::SHIFT).is_empty() => Some(c),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn parsed(s: &str) -> Option<Key> {
        Some(Key::parse(s).unwrap())
    }

    #[test]
    fn converts_plain_and_modified_keys() {
        assert_eq!(
            key_from_event(&ev(KeyCode::F(5), KeyModifiers::NONE)),
            parsed("F5")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::Delete, KeyModifiers::NONE)),
            parsed("Supr")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::Delete, KeyModifiers::SHIFT)),
            parsed("Shift+Supr")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::Char('h'), KeyModifiers::CONTROL)),
            parsed("Ctrl+H")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::Char('.'), KeyModifiers::ALT)),
            parsed("Alt+.")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::PageDown, KeyModifiers::CONTROL)),
            parsed("Ctrl+AvPág")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::Left, KeyModifiers::ALT)),
            parsed("Alt+←")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::Down, KeyModifiers::SHIFT)),
            parsed("Shift+↓")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::Char(' '), KeyModifiers::NONE)),
            parsed("Espacio")
        );
        assert_eq!(
            key_from_event(&ev(KeyCode::BackTab, KeyModifiers::SHIFT)),
            parsed("Shift+Tab")
        );
        assert_eq!(key_from_event(&ev(KeyCode::Null, KeyModifiers::NONE)), None);
    }

    #[test]
    fn shift_is_normalized_for_characters() {
        // Terminals report Shift+n as 'N' (with or without SHIFT)
        let upper = key_from_event(&ev(KeyCode::Char('N'), KeyModifiers::SHIFT));
        assert_eq!(
            upper,
            key_from_event(&ev(KeyCode::Char('N'), KeyModifiers::NONE))
        );
        assert_eq!(upper, parsed("Shift+N"));
        assert_eq!(
            key_from_event(&ev(
                KeyCode::Char('N'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            )),
            parsed("Ctrl+Shift+N")
        );
        // '?' already includes Shift
        assert_eq!(
            key_from_event(&ev(KeyCode::Char('?'), KeyModifiers::SHIFT)),
            parsed("?")
        );
    }

    #[test]
    fn typed_chars_ignore_shift_only() {
        assert_eq!(
            typed_char(&ev(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some('a')
        );
        assert_eq!(
            typed_char(&ev(KeyCode::Char('A'), KeyModifiers::SHIFT)),
            Some('A')
        );
        assert_eq!(
            typed_char(&ev(KeyCode::Char('a'), KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(typed_char(&ev(KeyCode::Char('.'), KeyModifiers::ALT)), None);
        assert_eq!(typed_char(&ev(KeyCode::F(2), KeyModifiers::NONE)), None);
    }
}
