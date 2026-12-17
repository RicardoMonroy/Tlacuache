//! Key bindings and action definitions
//!
//! Every action has default keys (docs/UI_SPEC.md §6) that the `[keys]`
//! section of config.toml can replace. Letters without Ctrl/Alt are never
//! bound: typing them filters the current listing.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use crate::config::{KeySpec, KeysConfig};

/// Actions that can be bound to keys
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    // Navigation
    GoUp,
    HistoryBack,
    HistoryForward,
    Search,

    // Marks
    MarkDown,
    MarkUp,
    SelectAll,
    InvertSelection,

    // File operations
    CopyToPanel,
    MoveToPanel,
    CopyFiles,
    CutFiles,
    PasteFiles,
    Rename,
    NewDirectory,
    NewFile,
    Trash,
    Delete,
    Undo,

    // Tabs
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,

    // Panels and views
    ToggleDualPane,
    ToggleTerminal,
    LeaveTerminal,
    ToggleSidebar,
    SidebarNarrower,
    SidebarWider,
    TogglePreview,
    ToggleHidden,
    ViewColumns,
    ViewList,
    ViewIcons,

    // Focus
    SwitchPanel,
    FocusLeftPanel,
    FocusRightPanel,
    FocusSidebar,
    FocusPathBar,

    // Misc
    Refresh,
    OpenExternalTerminal,
    Help,
    Quit,
}

impl Action {
    /// Get all actions as a slice
    pub fn all() -> &'static [Action] {
        use Action::*;
        &[
            GoUp,
            HistoryBack,
            HistoryForward,
            Search,
            MarkDown,
            MarkUp,
            SelectAll,
            InvertSelection,
            CopyToPanel,
            MoveToPanel,
            CopyFiles,
            CutFiles,
            PasteFiles,
            Rename,
            NewDirectory,
            NewFile,
            Trash,
            Delete,
            Undo,
            NewTab,
            CloseTab,
            NextTab,
            PrevTab,
            ToggleDualPane,
            ToggleTerminal,
            LeaveTerminal,
            ToggleSidebar,
            SidebarNarrower,
            SidebarWider,
            TogglePreview,
            ToggleHidden,
            ViewColumns,
            ViewList,
            ViewIcons,
            SwitchPanel,
            FocusLeftPanel,
            FocusRightPanel,
            FocusSidebar,
            FocusPathBar,
            Refresh,
            OpenExternalTerminal,
            Help,
            Quit,
        ]
    }

    /// Name used in the `[keys]` section of config.toml
    pub fn name(&self) -> &'static str {
        use Action::*;
        match self {
            GoUp => "go_up",
            HistoryBack => "history_back",
            HistoryForward => "history_forward",
            Search => "search",
            MarkDown => "mark_down",
            MarkUp => "mark_up",
            SelectAll => "select_all",
            InvertSelection => "invert_selection",
            CopyToPanel => "copy_to_panel",
            MoveToPanel => "move_to_panel",
            CopyFiles => "copy_files",
            CutFiles => "cut_files",
            PasteFiles => "paste_files",
            Rename => "rename",
            NewDirectory => "new_directory",
            NewFile => "new_file",
            Trash => "trash",
            Delete => "delete",
            Undo => "undo",
            NewTab => "new_tab",
            CloseTab => "close_tab",
            NextTab => "next_tab",
            PrevTab => "prev_tab",
            ToggleDualPane => "toggle_dual_pane",
            ToggleTerminal => "toggle_terminal",
            LeaveTerminal => "leave_terminal",
            ToggleSidebar => "toggle_sidebar",
            SidebarNarrower => "sidebar_narrower",
            SidebarWider => "sidebar_wider",
            TogglePreview => "toggle_preview",
            ToggleHidden => "toggle_hidden",
            ViewColumns => "view_columns",
            ViewList => "view_list",
            ViewIcons => "view_icons",
            SwitchPanel => "switch_panel",
            FocusLeftPanel => "focus_left_panel",
            FocusRightPanel => "focus_right_panel",
            FocusSidebar => "focus_sidebar",
            FocusPathBar => "focus_path_bar",
            Refresh => "refresh",
            OpenExternalTerminal => "open_external_terminal",
            Help => "help",
            Quit => "quit",
        }
    }

    /// Default keys for this action (docs/UI_SPEC.md §6)
    pub fn default_keys(&self) -> Vec<Key> {
        use Action::*;
        let k = Key::plain;
        let ctrl = |c| Key::ctrl(KeyName::Char(c));
        let alt = |name| Key::alt(name);
        match self {
            GoUp => vec![k(KeyName::Backspace), alt(KeyName::Up)],
            HistoryBack => vec![alt(KeyName::Left)],
            HistoryForward => vec![alt(KeyName::Right)],
            Search => vec![ctrl('f')],
            MarkDown => vec![k(KeyName::Insert), Key::shift(KeyName::Down)],
            MarkUp => vec![Key::shift(KeyName::Up)],
            SelectAll => vec![ctrl('a')],
            // Alt+I as well: most terminals send Ctrl+I as Tab
            InvertSelection => vec![ctrl('i'), alt(KeyName::Char('i'))],
            CopyToPanel => vec![k(KeyName::F(5))],
            MoveToPanel => vec![k(KeyName::F(6))],
            CopyFiles => vec![ctrl('c')],
            CutFiles => vec![ctrl('x')],
            PasteFiles => vec![ctrl('v')],
            Rename => vec![k(KeyName::F(2))],
            NewDirectory => vec![k(KeyName::F(7))],
            NewFile => vec![Key::new(KeyName::Char('n'), true, true, false)],
            Trash => vec![k(KeyName::Delete)],
            Delete => vec![Key::shift(KeyName::Delete)],
            Undo => vec![ctrl('z')],
            NewTab => vec![ctrl('t')],
            CloseTab => vec![ctrl('w')],
            NextTab => vec![Key::ctrl(KeyName::PageDown)],
            PrevTab => vec![Key::ctrl(KeyName::PageUp)],
            ToggleDualPane => vec![k(KeyName::F(3))],
            ToggleTerminal => vec![k(KeyName::F(4))],
            LeaveTerminal => vec![Key::new(KeyName::Tab, true, false, true)],
            ToggleSidebar => vec![k(KeyName::F(9))],
            SidebarNarrower => vec![Key::new(KeyName::Left, false, true, true)],
            SidebarWider => vec![Key::new(KeyName::Right, false, true, true)],
            TogglePreview => vec![k(KeyName::Space)],
            ToggleHidden => vec![ctrl('h'), alt(KeyName::Char('.'))],
            // Alt+digit as well: most terminals can't send Ctrl+1/2/3
            ViewColumns => vec![ctrl('1'), alt(KeyName::Char('1'))],
            ViewList => vec![ctrl('2'), alt(KeyName::Char('2'))],
            ViewIcons => vec![ctrl('3'), alt(KeyName::Char('3'))],
            SwitchPanel => vec![k(KeyName::Tab)],
            FocusLeftPanel => vec![alt(KeyName::Char('l'))],
            FocusRightPanel => vec![alt(KeyName::Char('r'))],
            FocusSidebar => vec![alt(KeyName::Char('d'))],
            FocusPathBar => vec![ctrl('l'), alt(KeyName::Char('p'))],
            Refresh => vec![ctrl('r')],
            OpenExternalTerminal => vec![Key::new(KeyName::Char('t'), true, true, false)],
            Help => vec![k(KeyName::F(1))],
            Quit => vec![ctrl('q')],
        }
    }

    /// Short description in Spanish, for the help screen
    pub fn description(&self) -> &'static str {
        use Action::*;
        match self {
            GoUp => "Subir a la carpeta superior",
            HistoryBack => "Atrás en el historial",
            HistoryForward => "Adelante en el historial",
            Search => "Buscar desde la carpeta actual",
            MarkDown => "Marcar y bajar",
            MarkUp => "Marcar y subir",
            SelectAll => "Marcar todo / desmarcar",
            InvertSelection => "Invertir marcas",
            CopyToPanel => "Copiar al otro panel",
            MoveToPanel => "Mover al otro panel",
            CopyFiles => "Copiar al portapapeles",
            CutFiles => "Cortar al portapapeles",
            PasteFiles => "Pegar del portapapeles aquí",
            Rename => "Renombrar",
            NewDirectory => "Nueva carpeta",
            NewFile => "Nuevo archivo vacío",
            Trash => "Enviar a la papelera",
            Delete => "Borrar permanentemente",
            Undo => "Deshacer la última operación",
            NewTab => "Nueva pestaña",
            CloseTab => "Cerrar pestaña",
            NextTab => "Pestaña siguiente",
            PrevTab => "Pestaña anterior",
            ToggleDualPane => "Uno / dos paneles",
            ToggleTerminal => "Mostrar / ocultar terminal",
            LeaveTerminal => "Salir de la terminal",
            ToggleSidebar => "Mostrar / ocultar barra lateral",
            SidebarNarrower => "Barra lateral más angosta",
            SidebarWider => "Barra lateral más ancha",
            TogglePreview => "Mostrar / ocultar vista previa",
            ToggleHidden => "Mostrar / ocultar archivos ocultos",
            ViewColumns => "Vista de columnas",
            ViewList => "Vista de detalles",
            ViewIcons => "Vista de íconos",
            SwitchPanel => "Cambiar de panel",
            FocusLeftPanel => "Ir al panel izquierdo",
            FocusRightPanel => "Ir al panel derecho",
            FocusSidebar => "Ir a la barra lateral (Lugares)",
            FocusPathBar => "Editar la ruta",
            Refresh => "Recargar la carpeta",
            OpenExternalTerminal => "Abrir terminal externa aquí",
            Help => "Esta ayuda",
            Quit => "Salir",
        }
    }

    /// Group heading for the help screen
    pub fn group(&self) -> &'static str {
        use Action::*;
        match self {
            GoUp | HistoryBack | HistoryForward | Search | FocusPathBar => "Navegación",
            MarkDown | MarkUp | SelectAll | InvertSelection => "Selección",
            CopyToPanel | MoveToPanel | CopyFiles | CutFiles | PasteFiles | Rename
            | NewDirectory | NewFile | Trash | Delete | Undo => "Archivos",
            NewTab | CloseTab | NextTab | PrevTab => "Pestañas",
            SwitchPanel | FocusLeftPanel | FocusRightPanel | FocusSidebar => "Foco",
            ToggleDualPane | ToggleTerminal | LeaveTerminal | ToggleSidebar | SidebarNarrower
            | SidebarWider | TogglePreview | ToggleHidden | ViewColumns | ViewList | ViewIcons => {
                "Paneles y vistas"
            }
            Refresh | OpenExternalTerminal | Help | Quit => "General",
        }
    }

    /// Actions on the file list of the active panel; with the sidebar
    /// focused their keys go to the sidebar instead
    pub fn is_panel_only(&self) -> bool {
        use Action::*;
        matches!(
            self,
            GoUp | HistoryBack | HistoryForward | MarkDown | MarkUp | TogglePreview
        )
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Action {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Action::all()
            .iter()
            .find(|a| a.name().eq_ignore_ascii_case(s.trim()))
            .copied()
            .ok_or_else(|| format!("acción desconocida «{}»", s))
    }
}

/// A key without modifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyName {
    /// Printable character; letters are always lowercase (Shift is a modifier)
    Char(char),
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
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Space,
}

/// A key with its modifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub name: KeyName,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Key {
    /// Build a key, normalizing it so that equal key presses compare equal:
    /// uppercase letters become Shift + lowercase, ' ' becomes Space, and
    /// Shift is dropped from other characters (it is already in the char)
    pub fn new(name: KeyName, ctrl: bool, alt: bool, shift: bool) -> Self {
        let (name, shift) = match name {
            KeyName::Char(' ') => (KeyName::Space, shift),
            KeyName::Char(c) if c.is_uppercase() => {
                (KeyName::Char(c.to_lowercase().next().unwrap_or(c)), true)
            }
            KeyName::Char(c) if c.is_alphabetic() => (KeyName::Char(c), shift),
            KeyName::Char(c) => (KeyName::Char(c), false),
            other => (other, shift),
        };
        Self {
            name,
            ctrl,
            alt,
            shift,
        }
    }

    pub fn plain(name: KeyName) -> Self {
        Self::new(name, false, false, false)
    }

    pub fn ctrl(name: KeyName) -> Self {
        Self::new(name, true, false, false)
    }

    pub fn alt(name: KeyName) -> Self {
        Self::new(name, false, true, false)
    }

    pub fn shift(name: KeyName) -> Self {
        Self::new(name, false, false, true)
    }

    /// Letters and digits without Ctrl/Alt are typed into the quick filter,
    /// so they can't be bound to actions
    pub fn is_typing_key(&self) -> bool {
        matches!(self.name, KeyName::Char(c) if c.is_alphanumeric()) && !self.ctrl && !self.alt
    }

    /// Parse "Ctrl+Shift+N", "Alt+.", "F5", "Supr", "Ctrl+RePág"…
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        if s.is_empty() {
            return Err("tecla vacía".to_string());
        }
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        let mut rest = s;
        // "+" itself is a valid key ("Ctrl++"), so only split on a "+" that
        // has something after it
        while let Some(pos) = rest.find('+').filter(|&p| p + 1 < rest.len()) {
            match rest[..pos].trim().to_lowercase().as_str() {
                "ctrl" | "control" | "c" => ctrl = true,
                "alt" | "meta" | "m" => alt = true,
                "shift" | "mayús" | "mayus" | "s" => shift = true,
                _ => return Err(format!("tecla no válida «{}»", s)),
            }
            rest = &rest[pos + 1..];
        }
        let name = match parse_key_name(rest.trim()) {
            // "Ctrl+H" means h: Shift has to be written out
            Some(KeyName::Char(c)) => KeyName::Char(c.to_lowercase().next().unwrap_or(c)),
            Some(name) => name,
            None => return Err(format!("tecla no válida «{}»", s)),
        };
        Ok(Key::new(name, ctrl, alt, shift))
    }
}

/// Name of a key without modifiers, in English or Spanish
fn parse_key_name(s: &str) -> Option<KeyName> {
    let mut chars = s.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(match c {
            '↑' => KeyName::Up,
            '↓' => KeyName::Down,
            '←' => KeyName::Left,
            '→' => KeyName::Right,
            c => KeyName::Char(c),
        });
    }
    let lower = s.to_lowercase();
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return (1..=24).contains(&n).then_some(KeyName::F(n));
    }
    Some(match lower.as_str() {
        "up" | "arriba" => KeyName::Up,
        "down" | "abajo" => KeyName::Down,
        "left" | "izquierda" => KeyName::Left,
        "right" | "derecha" => KeyName::Right,
        "enter" | "return" | "intro" => KeyName::Enter,
        "esc" | "escape" => KeyName::Escape,
        "backspace" | "retroceso" => KeyName::Backspace,
        "tab" => KeyName::Tab,
        "delete" | "del" | "supr" | "suprimir" => KeyName::Delete,
        "insert" | "ins" | "insertar" => KeyName::Insert,
        "home" | "inicio" => KeyName::Home,
        "end" | "fin" => KeyName::End,
        "pageup" | "pgup" | "repág" | "repag" => KeyName::PageUp,
        "pagedown" | "pgdn" | "avpág" | "avpag" => KeyName::PageDown,
        "space" | "espacio" => KeyName::Space,
        _ => return None,
    })
}

impl fmt::Display for KeyName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyName::Char(c) => write!(f, "{}", c.to_uppercase()),
            KeyName::F(n) => write!(f, "F{}", n),
            KeyName::Up => f.write_str("↑"),
            KeyName::Down => f.write_str("↓"),
            KeyName::Left => f.write_str("←"),
            KeyName::Right => f.write_str("→"),
            KeyName::Enter => f.write_str("Enter"),
            KeyName::Escape => f.write_str("Esc"),
            KeyName::Backspace => f.write_str("Backspace"),
            KeyName::Tab => f.write_str("Tab"),
            KeyName::Delete => f.write_str("Supr"),
            KeyName::Insert => f.write_str("Ins"),
            KeyName::Home => f.write_str("Inicio"),
            KeyName::End => f.write_str("Fin"),
            KeyName::PageUp => f.write_str("RePág"),
            KeyName::PageDown => f.write_str("AvPág"),
            KeyName::Space => f.write_str("Espacio"),
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        write!(f, "{}", self.name)
    }
}

impl FromStr for Key {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Key::parse(s)
    }
}

/// Key map: which keys trigger each action
#[derive(Debug, Clone, Default)]
pub struct KeyMap {
    bindings: HashMap<Action, Vec<Key>>,
    by_key: HashMap<Key, Action>,
}

impl KeyMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_defaults() -> Self {
        let mut map = Self::new();
        for action in Action::all() {
            map.bind(*action, action.default_keys());
        }
        map
    }

    /// Defaults plus the overrides of the `[keys]` section. Invalid entries
    /// are skipped and described in the returned warnings.
    pub fn from_config(keys: &KeysConfig) -> (Self, Vec<String>) {
        let mut map = Self::with_defaults();
        let mut warnings = Vec::new();
        let mut entries: Vec<_> = keys.bindings.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        let mut claimed: HashMap<Key, Action> = HashMap::new();

        for (name, spec) in entries {
            let action = match Action::from_str(name) {
                Ok(action) => action,
                Err(e) => {
                    warnings.push(format!("[keys] {}", e));
                    continue;
                }
            };
            let texts = match spec {
                KeySpec::One(s) if s.trim().is_empty() => Vec::new(),
                KeySpec::One(s) => vec![s.as_str()],
                KeySpec::Many(v) => v.iter().map(String::as_str).collect(),
            };
            let unbind = texts.is_empty();
            let mut new_keys = Vec::new();
            for text in texts {
                match Key::parse(text) {
                    Err(e) => warnings.push(format!("[keys] {}: {}", action, e)),
                    Ok(key) if key.is_typing_key() => warnings.push(format!(
                        "[keys] {}: «{}» sin Ctrl/Alt se usa para filtrar; usa un modificador",
                        action,
                        text.trim()
                    )),
                    Ok(key) => {
                        if let Some(other) = claimed.insert(key, action) {
                            warnings.push(format!(
                                "[keys] {} está asignada a {} y a {}; se usa {}",
                                key, other, action, action
                            ));
                        }
                        if !new_keys.contains(&key) {
                            new_keys.push(key);
                        }
                    }
                }
            }
            // Keep the defaults if nothing in the entry could be used
            if new_keys.is_empty() && !unbind {
                continue;
            }
            map.bind(action, new_keys);
        }
        (map, warnings)
    }

    /// Bind `action` to `keys`, replacing its previous keys; the keys are
    /// taken away from any other action that had them
    pub fn bind(&mut self, action: Action, keys: Vec<Key>) {
        for key in &keys {
            if let Some(other) = self.by_key.insert(*key, action)
                && other != action
                && let Some(other_keys) = self.bindings.get_mut(&other)
            {
                other_keys.retain(|k| k != key);
            }
        }
        if let Some(old) = self.bindings.insert(action, keys) {
            for key in old {
                if self.by_key.get(&key) == Some(&action) && !self.bindings[&action].contains(&key)
                {
                    self.by_key.remove(&key);
                }
            }
        }
    }

    /// Keys bound to `action` (empty if none)
    pub fn keys(&self, action: Action) -> &[Key] {
        self.bindings.get(&action).map(Vec::as_slice).unwrap_or(&[])
    }

    /// First key bound to `action`, for hints
    pub fn first_key(&self, action: Action) -> Option<Key> {
        self.keys(action).first().copied()
    }

    /// Action triggered by `key`
    pub fn action_for(&self, key: &Key) -> Option<Action> {
        self.by_key.get(key).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys_config(entries: &[(&str, KeySpec)]) -> KeysConfig {
        KeysConfig {
            bindings: entries
                .iter()
                .map(|(n, s)| (n.to_string(), s.clone()))
                .collect(),
        }
    }

    fn one(s: &str) -> KeySpec {
        KeySpec::One(s.to_string())
    }

    #[test]
    fn test_key_parse() {
        assert_eq!(Key::parse("Enter").unwrap(), Key::plain(KeyName::Enter));
        assert_eq!(Key::parse("Esc").unwrap(), Key::plain(KeyName::Escape));
        assert_eq!(Key::parse("Ctrl+c").unwrap(), Key::ctrl(KeyName::Char('c')));
        assert_eq!(Key::parse("ctrl+C").unwrap(), Key::ctrl(KeyName::Char('c')));
        assert_eq!(Key::parse("Alt+.").unwrap(), Key::alt(KeyName::Char('.')));
        assert_eq!(Key::parse("Ctrl++").unwrap(), Key::ctrl(KeyName::Char('+')));
        assert_eq!(
            Key::parse("Shift+Space").unwrap(),
            Key::shift(KeyName::Space)
        );
        assert_eq!(
            Key::parse("Ctrl+Shift+N").unwrap(),
            Key::new(KeyName::Char('n'), true, false, true)
        );
        assert_eq!(
            Key::parse("Ctrl+PageDown").unwrap(),
            Key::ctrl(KeyName::PageDown)
        );
        assert_eq!(
            Key::parse("Ctrl+AvPág").unwrap(),
            Key::ctrl(KeyName::PageDown)
        );
        assert_eq!(Key::parse("Supr").unwrap(), Key::plain(KeyName::Delete));
        assert_eq!(Key::parse("Alt+↑").unwrap(), Key::alt(KeyName::Up));
        assert_eq!(Key::parse("F12").unwrap(), Key::plain(KeyName::F(12)));
        assert_eq!(Key::parse("N").unwrap(), Key::plain(KeyName::Char('n')));
        assert_eq!(
            Key::parse("Shift+n").unwrap(),
            Key::shift(KeyName::Char('n'))
        );
        assert!(Key::parse("").is_err());
        assert!(Key::parse("F99").is_err());
        assert!(Key::parse("Hyper+X").is_err());
        assert!(Key::parse("Ctrl+Nada").is_err());
    }

    #[test]
    fn test_key_display_round_trips() {
        assert_eq!(Key::ctrl(KeyName::Char('h')).to_string(), "Ctrl+H");
        assert_eq!(Key::alt(KeyName::Left).to_string(), "Alt+←");
        assert_eq!(Key::plain(KeyName::Delete).to_string(), "Supr");
        for action in Action::all() {
            for key in action.default_keys() {
                assert_eq!(Key::parse(&key.to_string()).unwrap(), key, "{}", key);
            }
        }
    }

    #[test]
    fn test_defaults_follow_spec() {
        let km = KeyMap::with_defaults();
        let action = |s: &str| km.action_for(&Key::parse(s).unwrap());
        assert_eq!(action("F2"), Some(Action::Rename));
        assert_eq!(action("F3"), Some(Action::ToggleDualPane));
        assert_eq!(action("F5"), Some(Action::CopyToPanel));
        assert_eq!(action("F6"), Some(Action::MoveToPanel));
        assert_eq!(action("F7"), Some(Action::NewDirectory));
        assert_eq!(action("Ctrl+Alt+N"), Some(Action::NewFile));
        assert_eq!(action("Supr"), Some(Action::Trash));
        assert_eq!(action("F9"), Some(Action::ToggleSidebar));
        assert_eq!(action("Ctrl+H"), Some(Action::ToggleHidden));
        assert_eq!(action("Alt+."), Some(Action::ToggleHidden));
        assert_eq!(action("Alt+P"), Some(Action::FocusPathBar));
        assert_eq!(action("Ctrl+RePág"), Some(Action::PrevTab));
        assert_eq!(action("Shift+↓"), Some(Action::MarkDown));
        assert_eq!(action("Ctrl+Q"), Some(Action::Quit));
        assert_eq!(action("F1"), Some(Action::Help));
        assert_eq!(action("Ctrl+Shift+Tab"), Some(Action::LeaveTerminal));
        assert_eq!(Action::LeaveTerminal.description(), "Salir de la terminal");
        assert_eq!(
            Action::LeaveTerminal.group(),
            Action::ToggleTerminal.group()
        );
        assert_eq!(action("Alt+Shift+→"), Some(Action::SidebarWider));
    }

    #[test]
    fn test_no_default_key_is_a_bare_letter() {
        let mut seen = HashMap::new();
        for action in Action::all() {
            for key in action.default_keys() {
                assert!(!key.is_typing_key(), "{} usa {}", action, key);
                assert_eq!(seen.insert(key, *action), None, "{} repetida", key);
            }
        }
    }

    #[test]
    fn test_action_names_are_snake_case() {
        assert_eq!(Action::ToggleTerminal.to_string(), "toggle_terminal");
        assert_eq!(Action::from_str("new_tab").unwrap(), Action::NewTab);
        assert_eq!(Action::from_str("new_file").unwrap(), Action::NewFile);
        assert!(Action::from_str("NewTab").is_err());
        for action in Action::all() {
            assert_eq!(Action::from_str(action.name()).unwrap(), *action);
            // Same name serde uses
            let json = serde_json::to_string(action).unwrap();
            assert_eq!(json, format!("\"{}\"", action.name()));
        }
    }

    #[test]
    fn test_override_replaces_defaults() {
        let (km, warnings) = KeyMap::from_config(&keys_config(&[("new_tab", one("Ctrl+N"))]));
        assert!(warnings.is_empty(), "{:?}", warnings);
        assert_eq!(
            km.action_for(&Key::parse("Ctrl+N").unwrap()),
            Some(Action::NewTab)
        );
        assert_eq!(km.action_for(&Key::parse("Ctrl+T").unwrap()), None);
        assert_eq!(
            km.first_key(Action::NewTab),
            Some(Key::parse("Ctrl+N").unwrap())
        );
    }

    #[test]
    fn test_search_defaults() {
        let km = KeyMap::with_defaults();
        assert_eq!(
            km.action_for(&Key::parse("Ctrl+F").unwrap()),
            Some(Action::Search)
        );
        assert_eq!(Action::from_str("search").unwrap(), Action::Search);
        assert_eq!(Action::Search.group(), "Navegación");
    }

    #[test]
    fn test_new_file_override() {
        let (km, warnings) = KeyMap::from_config(&keys_config(&[("new_file", one("Ctrl+Alt+F"))]));
        assert!(warnings.is_empty(), "{:?}", warnings);
        assert_eq!(
            km.action_for(&Key::parse("Ctrl+Alt+F").unwrap()),
            Some(Action::NewFile)
        );
        assert_eq!(km.action_for(&Key::parse("Ctrl+Alt+N").unwrap()), None);
        assert_eq!(Action::NewFile.description(), "Nuevo archivo vacío");
        assert_eq!(Action::NewFile.group(), "Archivos");
        assert!(Action::all().contains(&Action::NewFile));
    }

    #[test]
    fn test_override_with_several_keys_and_stealing() {
        let (km, warnings) = KeyMap::from_config(&keys_config(&[(
            "toggle_terminal",
            KeySpec::Many(vec!["F4".into(), "Ctrl+H".into()]),
        )]));
        assert!(warnings.is_empty(), "{:?}", warnings);
        assert_eq!(
            km.action_for(&Key::parse("Ctrl+H").unwrap()),
            Some(Action::ToggleTerminal)
        );
        // toggle_hidden keeps its other default
        assert_eq!(
            km.keys(Action::ToggleHidden),
            &[Key::parse("Alt+.").unwrap()]
        );
    }

    #[test]
    fn test_empty_override_unbinds() {
        let (km, warnings) = KeyMap::from_config(&keys_config(&[("refresh", one(""))]));
        assert!(warnings.is_empty());
        assert!(km.keys(Action::Refresh).is_empty());
        assert_eq!(km.action_for(&Key::parse("Ctrl+R").unwrap()), None);
    }

    #[test]
    fn test_invalid_entries_warn_and_keep_defaults() {
        let (km, warnings) = KeyMap::from_config(&keys_config(&[
            ("no_existe", one("Ctrl+X")),
            ("rename", one("Ctrl+Nada")),
            ("quit", one("q")),
            (
                "close_tab",
                KeySpec::Many(vec!["x".into(), "Ctrl+K".into()]),
            ),
        ]));
        assert_eq!(warnings.len(), 4, "{:?}", warnings);
        assert!(warnings.iter().any(|w| w.contains("no_existe")));
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("rename") && w.contains("Ctrl+Nada"))
        );
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("quit") && w.contains("filtrar"))
        );
        assert_eq!(
            km.first_key(Action::Rename),
            Some(Key::plain(KeyName::F(2)))
        );
        assert_eq!(
            km.first_key(Action::Quit),
            Some(Key::ctrl(KeyName::Char('q')))
        );
        assert_eq!(km.keys(Action::CloseTab), &[Key::parse("Ctrl+K").unwrap()]);
        assert_eq!(km.action_for(&Key::plain(KeyName::Char('q'))), None);
    }

    #[test]
    fn test_two_overrides_on_same_key_warn() {
        let (km, warnings) = KeyMap::from_config(&keys_config(&[
            ("new_tab", one("Ctrl+N")),
            ("refresh", one("Ctrl+N")),
        ]));
        assert_eq!(warnings.len(), 1, "{:?}", warnings);
        assert_eq!(
            km.action_for(&Key::parse("Ctrl+N").unwrap()),
            Some(Action::Refresh)
        );
        assert!(km.keys(Action::NewTab).is_empty());
    }
}
