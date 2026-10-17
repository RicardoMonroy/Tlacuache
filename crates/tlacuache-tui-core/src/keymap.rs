//! Key bindings and action definitions

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

/// All possible actions in the application
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    // Navigation
    Up,
    Down,
    Left,
    Right,
    Enter,
    Back,
    Home,
    End,
    PageUp,
    PageDown,

    // Directory navigation
    GoUp,
    GoHome,
    GoRoot,
    GoTrash,
    HistoryBack,
    HistoryForward,

    // Selection
    Select,
    SelectAll,
    DeselectAll,
    InvertSelection,
    SelectRange,

    // File operations
    Copy,
    Cut,
    Paste,
    Delete,
    Trash,
    Rename,
    NewFile,
    NewDirectory,
    NewTab,
    CloseTab,

    // View modes
    ToggleView,
    ViewColumns,
    ViewList,
    ViewIcons,
    ToggleHidden,
    TogglePreview,
    ToggleSidebar,
    ToggleTerminal,

    // Panel focus
    FocusLeftPanel,
    FocusRightPanel,
    FocusSidebar,
    FocusPathBar,
    FocusPreview,
    FocusTerminal,

    // Search & filter
    Search,
    Filter,
    ClearFilter,

    // Terminal
    ToggleTerminalMode,
    LeaveTerminal,

    // Operations
    Undo,
    OperationsPanel,

    // Misc
    Refresh,
    Help,
    Config,
    Quit,
}

impl Action {
    /// Get all actions as a slice
    pub fn all() -> &'static [Action] {
        use Action::*;
        &[
            Up, Down, Left, Right, Enter, Back, Home, End, PageUp, PageDown,
            GoUp, GoHome, GoRoot, GoTrash, HistoryBack, HistoryForward,
            Select, SelectAll, DeselectAll, InvertSelection, SelectRange,
            Copy, Cut, Paste, Delete, Trash, Rename, NewFile, NewDirectory, NewTab, CloseTab,
            ToggleView, ViewColumns, ViewList, ViewIcons, ToggleHidden, TogglePreview, ToggleSidebar, ToggleTerminal,
            FocusLeftPanel, FocusRightPanel, FocusSidebar, FocusPathBar, FocusPreview, FocusTerminal,
            Search, Filter, ClearFilter,
            ToggleTerminalMode, LeaveTerminal,
            Undo, OperationsPanel,
            Refresh, Help, Config, Quit,
        ]
    }

    /// Get the default key binding for this action
    pub fn default_binding(&self) -> KeyBinding {
        use Action::*;
        match self {
            Up => KeyBinding::new(Key::Up),
            Down => KeyBinding::new(Key::Down),
            Left => KeyBinding::new(Key::Left),
            Right => KeyBinding::new(Key::Right),
            Enter => KeyBinding::new(Key::Enter),
            Back => KeyBinding::new(Key::Backspace),
            Home => KeyBinding::new(Key::Home),
            End => KeyBinding::new(Key::End),
            PageUp => KeyBinding::new(Key::PageUp),
            PageDown => KeyBinding::new(Key::PageDown),
            GoUp => KeyBinding::new(Key::Char('h')),
            GoHome => KeyBinding::new(Key::Char('H')),
            GoRoot => KeyBinding::new(Key::Char('/')),
            GoTrash => KeyBinding::new(Key::Char('t')),
            HistoryBack => KeyBinding::new(Key::Alt('h')),
            HistoryForward => KeyBinding::new(Key::Alt('l')),
            Select => KeyBinding::new(Key::Char(' ')),
            SelectAll => KeyBinding::new(Key::Ctrl('a')),
            DeselectAll => KeyBinding::new(Key::Escape),
            InvertSelection => KeyBinding::new(Key::Char('*')),
            SelectRange => KeyBinding::new(Key::Shift(' ')),
            Copy => KeyBinding::new(Key::Ctrl('c')),
            Cut => KeyBinding::new(Key::Ctrl('x')),
            Paste => KeyBinding::new(Key::Ctrl('v')),
            Delete => KeyBinding::new(Key::Delete),
            Trash => KeyBinding::new(Key::Char('d')),
            Rename => KeyBinding::new(Key::F(2)),
            NewFile => KeyBinding::new(Key::Char('n')),
            NewDirectory => KeyBinding::new(Key::Shift('n')),
            NewTab => KeyBinding::new(Key::Ctrl('t')),
            CloseTab => KeyBinding::new(Key::Ctrl('w')),
            ToggleView => KeyBinding::new(Key::Char('v')),
            ViewColumns => KeyBinding::new(Key::F(5)),
            ViewList => KeyBinding::new(Key::F(6)),
            ViewIcons => KeyBinding::new(Key::F(7)),
            ToggleHidden => KeyBinding::new(Key::Char('.')),
            TogglePreview => KeyBinding::new(Key::Char('p')),
            ToggleSidebar => KeyBinding::new(Key::Char('s')),
            ToggleTerminal => KeyBinding::new(Key::F(4)),
            FocusLeftPanel => KeyBinding::new(Key::Alt('l')),
            FocusRightPanel => KeyBinding::new(Key::Alt('r')),
            FocusSidebar => KeyBinding::new(Key::Alt('d')),
            FocusPathBar => KeyBinding::new(Key::Char(':')),
            FocusPreview => KeyBinding::new(Key::Alt('p')),
            FocusTerminal => KeyBinding::new(Key::Alt('t')),
            Search => KeyBinding::new(Key::Char('/')),
            Filter => KeyBinding::new(Key::Ctrl('f')),
            ClearFilter => KeyBinding::new(Key::Escape),
            ToggleTerminalMode => KeyBinding::new(Key::F(4)),
            LeaveTerminal => KeyBinding::new(Key::Ctrl(',')),
            Undo => KeyBinding::new(Key::Ctrl('z')),
            OperationsPanel => KeyBinding::new(Key::F(9)),
            Refresh => KeyBinding::new(Key::F(5)),
            Help => KeyBinding::new(Key::F(1)),
            Config => KeyBinding::new(Key::Ctrl(',')),
            Quit => KeyBinding::new(Key::Ctrl('q')),
        }
    }

    /// Get a human-readable description
    pub fn description(&self) -> &'static str {
        use Action::*;
        match self {
            Up => "Move selection up",
            Down => "Move selection down",
            Left => "Move selection left (columns view)",
            Right => "Move selection right (columns view)",
            Enter => "Open file / enter directory",
            Back => "Go to parent directory",
            Home => "Go to first item",
            End => "Go to last item",
            PageUp => "Page up",
            PageDown => "Page down",
            GoUp => "Go to parent directory",
            GoHome => "Go to home directory",
            GoRoot => "Go to root directory",
            GoTrash => "Go to trash",
            HistoryBack => "Go back in history",
            HistoryForward => "Go forward in history",
            Select => "Toggle selection",
            SelectAll => "Select all items",
            DeselectAll => "Clear selection",
            InvertSelection => "Invert selection",
            SelectRange => "Select range (shift+click)",
            Copy => "Copy selected files",
            Cut => "Cut selected files",
            Paste => "Paste files",
            Delete => "Delete permanently",
            Trash => "Move to trash",
            Rename => "Rename selected file",
            NewFile => "Create new file",
            NewDirectory => "Create new directory",
            NewTab => "New tab",
            CloseTab => "Close current tab",
            ToggleView => "Cycle view mode",
            ViewColumns => "Columns view",
            ViewList => "List view",
            ViewIcons => "Icons view",
            ToggleHidden => "Toggle hidden files",
            TogglePreview => "Toggle preview panel",
            ToggleSidebar => "Toggle sidebar",
            ToggleTerminal => "Toggle terminal panel",
            FocusLeftPanel => "Focus left panel",
            FocusRightPanel => "Focus right panel",
            FocusSidebar => "Focus sidebar",
            FocusPathBar => "Focus path bar",
            FocusPreview => "Focus preview",
            FocusTerminal => "Focus terminal",
            Search => "Search",
            Filter => "Filter files",
            ClearFilter => "Clear filter",
            ToggleTerminalMode => "Toggle terminal mode",
            LeaveTerminal => "Leave terminal mode",
            Undo => "Undo last operation",
            OperationsPanel => "Show operations panel",
            Refresh => "Refresh directory",
            Help => "Show help",
            Config => "Open config",
            Quit => "Quit application",
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self).map(|_| ())
    }
}

impl FromStr for Action {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        for action in Action::all() {
            if action.to_string().eq_ignore_ascii_case(s) {
                return Ok(*action);
            }
        }
        Err(format!("Unknown action: {}", s))
    }
}

/// Key representation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Alt(char),
    Shift(char),
    F(u8),
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    Backspace,
    Tab,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Space,
    Insert,
}

impl Key {
    /// Parse a key from string representation
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        if s.is_empty() {
            return Err("Empty key".to_string());
        }

        // Function keys
        if s.starts_with("F") && s.len() > 1 {
            if let Ok(num) = s[1..].parse::<u8>() {
                if num >= 1 && num <= 24 {
                    return Ok(Key::F(num));
                }
            }
        }

        // Special keys
        match s.to_lowercase().as_str() {
            "up" => return Ok(Key::Up),
            "down" => return Ok(Key::Down),
            "left" => return Ok(Key::Left),
            "right" => return Ok(Key::Right),
            "enter" | "return" => return Ok(Key::Enter),
            "escape" | "esc" => return Ok(Key::Escape),
            "backspace" | "back" => return Ok(Key::Backspace),
            "tab" => return Ok(Key::Tab),
            "delete" | "del" => return Ok(Key::Delete),
            "home" => return Ok(Key::Home),
            "end" => return Ok(Key::End),
            "pageup" | "pgup" => return Ok(Key::PageUp),
            "pagedown" | "pgdn" => return Ok(Key::PageDown),
            "space" => return Ok(Key::Space),
            "insert" | "ins" => return Ok(Key::Insert),
            _ => {}
        }

        // Modifier + key combinations
        if let Some(c) = strip_modifier(s, &["Ctrl+", "ctrl+", "C-"]) {
            return Ok(Key::Ctrl(c));
        }

        if let Some(c) = strip_modifier(s, &["Alt+", "alt+", "M-", "Meta+"]) {
            return Ok(Key::Alt(c));
        }

        if let Some(c) = strip_modifier(s, &["Shift+", "shift+", "S-"]) {
            return Ok(Key::Shift(c));
        }

        // Single character
        if s.len() == 1 {
            return Ok(Key::Char(s.chars().next().unwrap()));
        }

        Err(format!("Invalid key format: {}", s))
    }
}

/// Strip a modifier prefix and return the single character that follows it
/// ("Space" is accepted as ' ')
fn strip_modifier(s: &str, prefixes: &[&str]) -> Option<char> {
    let rest = prefixes.iter().find_map(|p| s.strip_prefix(p))?;
    if rest.eq_ignore_ascii_case("space") {
        return Some(' ');
    }
    let mut chars = rest.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Char(c) => write!(f, "{}", c),
            Key::Ctrl(c) => write!(f, "Ctrl+{}", c.to_uppercase()),
            Key::Alt(c) => write!(f, "Alt+{}", c.to_uppercase()),
            Key::Shift(c) => write!(f, "Shift+{}", c.to_uppercase()),
            Key::F(n) => write!(f, "F{}", n),
            Key::Up => write!(f, "Up"),
            Key::Down => write!(f, "Down"),
            Key::Left => write!(f, "Left"),
            Key::Right => write!(f, "Right"),
            Key::Enter => write!(f, "Enter"),
            Key::Escape => write!(f, "Esc"),
            Key::Backspace => write!(f, "Backspace"),
            Key::Tab => write!(f, "Tab"),
            Key::Delete => write!(f, "Delete"),
            Key::Home => write!(f, "Home"),
            Key::End => write!(f, "End"),
            Key::PageUp => write!(f, "PgUp"),
            Key::PageDown => write!(f, "PgDn"),
            Key::Space => write!(f, "Space"),
            Key::Insert => write!(f, "Insert"),
        }
    }
}

impl FromStr for Key {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Key::parse(s)
    }
}

/// A key binding (can be a chord of keys)
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyBinding {
    pub keys: Vec<Key>,
}

impl KeyBinding {
    pub fn new(key: Key) -> Self {
        Self { keys: vec![key] }
    }

    pub fn chord(keys: Vec<Key>) -> Self {
        Self { keys }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        let parts: Vec<&str> = s.split('>').map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        if parts.is_empty() {
            return Err("Empty binding".to_string());
        }

        let keys = parts
            .iter()
            .map(|p| Key::parse(p))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self { keys })
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn first(&self) -> Option<Key> {
        self.keys.first().copied()
    }
}

impl fmt::Display for KeyBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.keys.len() == 1 {
            write!(f, "{}", self.keys[0])
        } else {
            for (i, key) in self.keys.iter().enumerate() {
                if i > 0 {
                    write!(f, " > ")?;
                }
                write!(f, "{}", key)?;
            }
            Ok(())
        }
    }
}

impl FromStr for KeyBinding {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        KeyBinding::parse(s)
    }
}

/// Key map: maps actions to key bindings
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KeyMap {
    bindings: HashMap<Action, KeyBinding>,
}

impl KeyMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_defaults() -> Self {
        let mut map = Self::new();
        for action in Action::all() {
            map.bindings.insert(*action, action.default_binding());
        }
        map
    }

    pub fn get(&self, action: &Action) -> Option<&KeyBinding> {
        self.bindings.get(action)
    }

    pub fn insert(&mut self, action: Action, binding: KeyBinding) {
        self.bindings.insert(action, binding);
    }

    pub fn remove(&mut self, action: &Action) -> Option<KeyBinding> {
        self.bindings.remove(action)
    }

    pub fn clear(&mut self) {
        self.bindings.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Action, &KeyBinding)> {
        self.bindings.iter()
    }

    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    /// Merge with another keymap (other takes precedence)
    pub fn merge(&mut self, other: KeyMap) {
        for (action, binding) in other.bindings {
            self.bindings.insert(action, binding);
        }
    }

    /// Find action by key binding (for reverse lookup)
    pub fn find_action(&self, key: &Key) -> Option<&Action> {
        self.bindings
            .iter()
            .find(|(_, b)| b.keys.first() == Some(key))
            .map(|(a, _)| a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_parse() {
        assert_eq!(Key::parse("Enter").unwrap(), Key::Enter);
        assert_eq!(Key::parse("Esc").unwrap(), Key::Escape);
        assert_eq!(Key::parse("Ctrl+c").unwrap(), Key::Ctrl('c'));
        assert_eq!(Key::parse("Alt+h").unwrap(), Key::Alt('h'));
        assert_eq!(Key::parse("Shift+Space").unwrap(), Key::Shift(' '));
        assert_eq!(Key::parse("F1").unwrap(), Key::F(1));
        assert_eq!(Key::parse("F12").unwrap(), Key::F(12));
        assert_eq!(Key::parse("a").unwrap(), Key::Char('a'));
        assert!(Key::parse("").is_err());
    }

    #[test]
    fn test_key_display() {
        assert_eq!(Key::Enter.to_string(), "Enter");
        assert_eq!(Key::Ctrl('c').to_string(), "Ctrl+C");
        assert_eq!(Key::Alt('h').to_string(), "Alt+H");
        assert_eq!(Key::F(1).to_string(), "F1");
    }

    #[test]
    fn test_keybinding_parse() {
        let kb = KeyBinding::parse("Ctrl+c").unwrap();
        assert_eq!(kb.keys.len(), 1);
        assert_eq!(kb.keys[0], Key::Ctrl('c'));

        let kb = KeyBinding::parse("Ctrl+x > Ctrl+c").unwrap();
        assert_eq!(kb.keys.len(), 2);
        assert_eq!(kb.keys[0], Key::Ctrl('x'));
        assert_eq!(kb.keys[1], Key::Ctrl('c'));
    }

    #[test]
    fn test_keymap_defaults() {
        let km = KeyMap::with_defaults();
        assert!(!km.is_empty());
        assert_eq!(km.get(&Action::Copy).unwrap().first(), Some(Key::Ctrl('c')));
        assert_eq!(km.get(&Action::Quit).unwrap().first(), Some(Key::Ctrl('q')));
    }

    #[test]
    fn test_action_from_str() {
        assert_eq!(Action::from_str("copy").unwrap(), Action::Copy);
        assert_eq!(Action::from_str("COPY").unwrap(), Action::Copy);
        assert_eq!(Action::from_str("quit").unwrap(), Action::Quit);
        assert!(Action::from_str("invalid").is_err());
    }
}