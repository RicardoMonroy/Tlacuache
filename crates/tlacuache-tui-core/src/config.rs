use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use toml;

/// Configuration for general application behavior
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub show_hidden: bool,
    pub dual_pane: bool,
    pub confirm_trash: bool,
    pub default_view: ViewMode,
    pub show_thumbnails: bool,
    /// Initial sidebar width in columns (Alt+Shift+←/→ changes it)
    pub sidebar_width: u16,
    /// Use the mouse (click, double click, wheel, drag the sidebar border).
    /// While it is on, the terminal can't select text with the mouse.
    pub mouse: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    Columns,
    List,
    Icons,
}

/// Preview configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PreviewConfig {
    pub position: PreviewPosition,
    pub max_text_bytes: usize,
    pub max_preview_width: usize,
    pub max_preview_height: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PreviewPosition {
    Bottom,
    Right,
}

/// Terminal configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub shell: String,
    pub font: String,
    pub font_size: u16,
    pub sync_panel_to_terminal: bool,
    pub sync_terminal_to_panel: bool,
    pub bell_style: BellStyle,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BellStyle {
    None,
    Visual,
    Audible,
}

/// Theme configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub name: String,
    pub follow_system: bool,
    pub light: String,
    pub dark: String,
}

/// Favorite group configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoriteGroup {
    pub group: String,
    pub paths: Vec<String>,
}

/// Keys for one action: `"Ctrl+N"` or `["Ctrl+H", "Alt+."]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeySpec {
    One(String),
    Many(Vec<String>),
}

/// Key bindings configuration: action name (snake_case) → keys.
/// Applied by `KeyMap::from_config`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct KeysConfig {
    #[serde(flatten)]
    pub bindings: HashMap<String, KeySpec>,
}

/// Complete application configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default)]
    pub general: GeneralConfig,
    #[serde(default)]
    pub preview: PreviewConfig,
    #[serde(default)]
    pub terminal: TerminalConfig,
    #[serde(default)]
    pub theme: ThemeConfig,
    #[serde(default)]
    pub favorites: Vec<FavoriteGroup>,
    #[serde(default)]
    pub keys: KeysConfig,
}

impl Config {
    /// Load configuration from the standard config file location
    pub fn load() -> Result<Self> {
        Self::load_from(&Self::config_path()?)
    }

    /// Load configuration from `path`; a missing file gives the defaults.
    /// Missing keys and sections take their default values.
    pub fn load_from(path: &Path) -> Result<Self> {
        let content = match std::fs::read_to_string(path) {
            Ok(content) => content,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => return Err(anyhow::anyhow!("No se pudo leer {}: {}", path.display(), e)),
        };
        toml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("Error en {}: {}", path.display(), e.message()))
    }

    /// Get the default configuration directory
    pub fn config_dir() -> Result<PathBuf> {
        let base = dirs::config_dir()
            .ok_or_else(|| anyhow::anyhow!("Could not determine config directory"))?;
        Ok(base.join("tlacuache-tui"))
    }

    /// Get the default configuration file path
    pub fn config_path() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("config.toml"))
    }

    /// Get the default session file path
    pub fn session_path() -> Result<PathBuf> {
        let base = dirs::state_dir()
            .ok_or_else(|| anyhow::anyhow!("Could not determine state directory"))?;
        Ok(base.join("tlacuache-tui").join("session.toml"))
    }

    /// Save configuration to the standard config file location
    pub fn save(&self) -> Result<()> {
        let config_path = Self::config_path()?;
        std::fs::create_dir_all(config_path.parent().unwrap())?;
        let content = toml::to_string_pretty(self)?;
        std::fs::write(config_path, content)?;
        Ok(())
    }

    /// Get the effective theme name based on system preference
    pub fn effective_theme(&self) -> &str {
        if self.theme.follow_system {
            // In a real implementation, we'd check the system theme
            // For now, default to dark theme
            &self.theme.dark
        } else {
            &self.theme.name
        }
    }
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            show_hidden: false,
            dual_pane: true,
            confirm_trash: false,
            default_view: ViewMode::Columns,
            show_thumbnails: true,
            sidebar_width: 22,
            mouse: true,
        }
    }
}

impl Default for PreviewConfig {
    fn default() -> Self {
        Self {
            position: PreviewPosition::Bottom,
            max_text_bytes: 1_048_576,
            max_preview_width: 0,
            max_preview_height: 0,
        }
    }
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            shell: String::new(),
            font: String::new(),
            font_size: 11,
            sync_panel_to_terminal: true,
            sync_terminal_to_panel: true,
            bell_style: BellStyle::None,
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            name: "nord".to_string(),
            follow_system: false,
            light: "claro".to_string(),
            dark: "nord".to_string(),
        }
    }
}

/// Expand a leading `~` to the home directory
pub fn expand_home(path: &str) -> PathBuf {
    match (path, dirs::home_dir()) {
        ("~", Some(home)) => home,
        (p, Some(home)) if p.starts_with("~/") => home.join(&p[2..]),
        (p, _) => PathBuf::from(p),
    }
}

/// Default configuration template as TOML string
pub const DEFAULT_CONFIG_TOML: &str = r#"
# Tlacuache TUI Configuration
# All settings are optional - defaults are shown as comments

[general]
# Show hidden files (starting with .)
# show_hidden = false

# Enable dual pane mode by default
# dual_pane = true

# Confirm before moving files to trash
# confirm_trash = false

# Default view mode: "columns", "list", or "icons"
# default_view = "columns"

# Show thumbnails in icon view (requires terminal support)
# show_thumbnails = true

# Initial sidebar width in columns (Alt+Shift+←/→ changes it while running)
# sidebar_width = 22

# Use the mouse: click to select, double click to open, wheel to scroll,
# drag the sidebar border to resize it. Turn it off to select text with
# the mouse in the terminal (many terminals also allow Shift+drag)
# mouse = true

[preview]
# Preview panel position: "bottom" or "right"
# position = "bottom"

# Maximum bytes to read for text previews (default: 1MiB)
# max_text_bytes = 1048576

# Maximum preview width in characters (0 = use available space)
# max_preview_width = 0

# Maximum preview height in lines (0 = use available space)
# max_preview_height = 0

[terminal]
# Shell to use (empty = $SHELL)
# shell = ""

# Font name (empty = use theme's monospace font suggestion)
# font = ""

# Font size (informational, not used in TUI)
# font_size = 11

# Sync panel directory to terminal (via OSC 7)
# sync_panel_to_terminal = true

# Sync terminal directory to panel (via OSC 7)
# sync_terminal_to_panel = true

# Bell style: "none", "visual", or "audible"
# bell_style = "none"

[theme]
# Theme name (must match a theme file)
# name = "nord"

# Follow system light/dark preference
# follow_system = false

# Theme to use in light mode
# light = "claro"

# Theme to use in dark mode
# dark = "nord"

# Favorite groups (can have multiple)
# [[favorites]]
# group = "Projects"
# paths = ["~/dev", "~/Documents/projects"]
#
# [[favorites]]
# group = "Work"
# paths = ["~/work", "/mnt/shared"]

[keys]
# Replace the default keys of an action: one key or a list of keys.
# An empty string ("") leaves the action without keys. Letters and digits
# without Ctrl/Alt can't be used: typing them filters the listing.
# Arrows, Enter, Esc, Home/End and PgUp/PgDn move inside the list and are fixed.
# rename = "F2"
# toggle_dual_pane = "F3"
# toggle_terminal = "F4"
# leave_terminal = "Ctrl+Shift+Tab"
# copy_to_panel = "F5"
# move_to_panel = "F6"
# copy_files = "Ctrl+C"
# cut_files = "Ctrl+X"
# paste_files = "Ctrl+V"
# new_directory = "F7"
# new_file = "Ctrl+Alt+N"
# trash = "Supr"
# delete = "Shift+Supr"
# undo = "Ctrl+Z"
# toggle_sidebar = "F9"
# sidebar_narrower = "Alt+Shift+←"
# sidebar_wider = "Alt+Shift+→"
# toggle_preview = "Espacio"
# toggle_hidden = ["Ctrl+H", "Alt+."]
# focus_path_bar = ["Ctrl+L", "Alt+P"]
# switch_panel = "Tab"
# focus_sidebar = "Alt+D"
# focus_left_panel = "Alt+L"
# focus_right_panel = "Alt+R"
# go_up = ["Backspace", "Alt+↑"]
# history_back = "Alt+←"
# history_forward = "Alt+→"
# search = "Ctrl+F"
# new_tab = "Ctrl+T"
# close_tab = "Ctrl+W"
# next_tab = "Ctrl+AvPág"
# prev_tab = "Ctrl+RePág"
# mark_down = ["Ins", "Shift+↓"]
# mark_up = "Shift+↑"
# select_all = "Ctrl+A"
# invert_selection = ["Ctrl+I", "Alt+I"]
# view_columns = ["Ctrl+1", "Alt+1"]
# view_list = ["Ctrl+2", "Alt+2"]
# view_icons = ["Ctrl+3", "Alt+3"]
# refresh = "Ctrl+R"
# open_external_terminal = "Ctrl+Alt+T"
# help = "F1"
# quit = "Ctrl+Q"
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert!(!config.general.show_hidden);
        assert!(config.general.dual_pane);
        assert_eq!(config.general.default_view, ViewMode::Columns);
        assert_eq!(config.preview.position, PreviewPosition::Bottom);
        assert_eq!(config.terminal.bell_style, BellStyle::None);
        assert_eq!(config.theme.name, "nord");
    }

    #[test]
    fn test_config_serialization() {
        let config = Config::default();
        let toml_str = toml::to_string_pretty(&config).unwrap();
        let parsed: Config = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.general.show_hidden, parsed.general.show_hidden);
        assert_eq!(config.general.dual_pane, parsed.general.dual_pane);
    }

    #[test]
    fn test_partial_config() {
        let partial = r#"
[general]
show_hidden = true
dual_pane = false
"#;
        let config: Config = toml::from_str(partial).unwrap();
        assert!(config.general.show_hidden);
        assert!(!config.general.dual_pane);
        // Other fields should have defaults
        assert!(!config.general.confirm_trash);
        assert_eq!(config.general.default_view, ViewMode::Columns);
        assert!(config.general.mouse);
    }

    #[test]
    fn test_partial_section_keeps_documented_defaults() {
        // Only dual_pane in [general]: show_hidden must stay false (it used to become true)
        let config: Config =
            toml::from_str("[general]\ndual_pane = false\n[preview]\nposition = \"right\"")
                .unwrap();
        assert!(!config.general.show_hidden);
        assert!(!config.general.dual_pane);
        assert_eq!(config.preview.position, PreviewPosition::Right);
        assert_eq!(config.preview.max_text_bytes, 1_048_576);
        assert_eq!(config.theme.name, "nord");
    }

    #[test]
    fn test_default_template_parses_to_defaults() {
        let config: Config = toml::from_str(DEFAULT_CONFIG_TOML).unwrap();
        assert!(!config.general.show_hidden);
        assert!(config.general.dual_pane);
    }

    #[test]
    fn test_template_keys_are_the_defaults() {
        use crate::keymap::{Action, KeyMap};
        // Uncomment the "# action = keys" lines of the [keys] section
        let keys_section = &DEFAULT_CONFIG_TOML[DEFAULT_CONFIG_TOML.find("[keys]").unwrap()..];
        let uncommented: String = keys_section
            .lines()
            .map(|l| {
                l.strip_prefix("# ")
                    .filter(|r| r.contains(" = "))
                    .unwrap_or(l)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let config: Config = toml::from_str(&uncommented).unwrap();
        assert_eq!(config.keys.bindings.len(), Action::all().len());
        let (keymap, warnings) = KeyMap::from_config(&config.keys);
        assert!(warnings.is_empty(), "{:?}", warnings);
        for action in Action::all() {
            assert_eq!(
                keymap.keys(*action),
                action.default_keys().as_slice(),
                "{}",
                action
            );
        }
    }

    #[test]
    fn test_load_from_missing_invalid_and_favorites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(Config::load_from(&path).unwrap().general.dual_pane);

        std::fs::write(&path, "[general]\nshow_hidden = \"si\"\n").unwrap();
        let err = Config::load_from(&path).unwrap_err().to_string();
        assert!(err.contains("config.toml"), "{}", err);

        std::fs::write(
            &path,
            "[[favorites]]\ngroup = \"Dev\"\npaths = [\"~/dev\", \"/srv\"]\n",
        )
        .unwrap();
        let config = Config::load_from(&path).unwrap();
        assert_eq!(config.favorites[0].paths, ["~/dev", "/srv"]);
    }

    #[test]
    fn test_expand_home() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(expand_home("~"), home);
        assert_eq!(expand_home("~/dev"), home.join("dev"));
        assert_eq!(expand_home("/srv"), PathBuf::from("/srv"));
        assert_eq!(expand_home("~otro"), PathBuf::from("~otro"));
    }

    #[test]
    fn test_config_path() {
        let path = Config::config_path().unwrap();
        assert!(path.to_string_lossy().contains("tlacuache-tui"));
        assert!(path.to_string_lossy().ends_with("config.toml"));
    }
}
