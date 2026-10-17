use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use toml;

use crate::keymap::{Action, KeyBinding};

/// Configuration for general application behavior
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralConfig {
    #[serde(default = "default_true")]
    pub show_hidden: bool,
    #[serde(default = "default_true")]
    pub dual_pane: bool,
    #[serde(default)]
    pub confirm_trash: bool,
    #[serde(default = "default_view")]
    pub default_view: ViewMode,
    #[serde(default = "default_true")]
    pub show_thumbnails: bool,
}

fn default_true() -> bool {
    true
}

fn default_view() -> ViewMode {
    ViewMode::Columns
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
pub struct PreviewConfig {
    #[serde(default = "default_preview_position")]
    pub position: PreviewPosition,
    #[serde(default = "default_max_text_bytes")]
    pub max_text_bytes: usize,
    #[serde(default)]
    pub max_preview_width: usize,
    #[serde(default)]
    pub max_preview_height: usize,
}

fn default_preview_position() -> PreviewPosition {
    PreviewPosition::Bottom
}

fn default_max_text_bytes() -> usize {
    1_048_576 // 1 MiB
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PreviewPosition {
    Bottom,
    Right,
}

/// Terminal configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalConfig {
    #[serde(default)]
    pub shell: String,
    #[serde(default)]
    pub font: String,
    #[serde(default = "default_font_size")]
    pub font_size: u16,
    #[serde(default = "default_true")]
    pub sync_panel_to_terminal: bool,
    #[serde(default = "default_true")]
    pub sync_terminal_to_panel: bool,
    #[serde(default = "default_bell_style")]
    pub bell_style: BellStyle,
}

fn default_font_size() -> u16 {
    11
}

fn default_bell_style() -> BellStyle {
    BellStyle::None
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
pub struct ThemeConfig {
    #[serde(default = "default_theme_name")]
    pub name: String,
    #[serde(default)]
    pub follow_system: bool,
    #[serde(default = "default_light_theme")]
    pub light: String,
    #[serde(default = "default_dark_theme")]
    pub dark: String,
}

fn default_theme_name() -> String {
    "nord".to_string()
}

fn default_light_theme() -> String {
    "claro".to_string()
}

fn default_dark_theme() -> String {
    "nord".to_string()
}

/// Favorite group configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoriteGroup {
    pub group: String,
    pub paths: Vec<String>,
}

/// Key bindings configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct KeysConfig {
    #[serde(flatten)]
    pub bindings: HashMap<String, String>,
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
        let config_path = Self::config_path()?;
        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            let mut config: Config = toml::from_str(&content)?;
            config.merge_with_defaults();
            Ok(config)
        } else {
            let mut config = Config::default();
            config.merge_with_defaults();
            Ok(config)
        }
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

    /// Merge with default values for any missing fields
    fn merge_with_defaults(&mut self) {
        let defaults = Config::default();
        // General
        if self.general.show_hidden == defaults.general.show_hidden
            && self.general.dual_pane == defaults.general.dual_pane
            && self.general.confirm_trash == defaults.general.confirm_trash
            && self.general.default_view == defaults.general.default_view
            && self.general.show_thumbnails == defaults.general.show_thumbnails
        {
            // All defaults, nothing to merge
        }
        // Preview
        let _ = self.preview.position == defaults.preview.position
            && self.preview.max_text_bytes == defaults.preview.max_text_bytes
            && self.preview.max_preview_width == defaults.preview.max_preview_width
            && self.preview.max_preview_height == defaults.preview.max_preview_height;
        // Terminal
        let _ = self.terminal.shell == defaults.terminal.shell
            && self.terminal.font == defaults.terminal.font
            && self.terminal.font_size == defaults.terminal.font_size
            && self.terminal.sync_panel_to_terminal == defaults.terminal.sync_panel_to_terminal
            && self.terminal.sync_terminal_to_panel == defaults.terminal.sync_terminal_to_panel
            && self.terminal.bell_style == defaults.terminal.bell_style;
        // Theme
        let _ = self.theme.name == defaults.theme.name
            && self.theme.follow_system == defaults.theme.follow_system
            && self.theme.light == defaults.theme.light
            && self.theme.dark == defaults.theme.dark;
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

    /// Get key binding for an action
    pub fn key_binding(&self, action: &Action) -> Option<KeyBinding> {
        self.keys
            .bindings
            .get(&action.to_string())
            .and_then(|s| KeyBinding::parse(s).ok())
    }

    /// Set a key binding for an action
    pub fn set_key_binding(&mut self, action: Action, binding: KeyBinding) {
        self.keys
            .bindings
            .insert(action.to_string(), binding.to_string());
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
# Override default key bindings (see UI_SPEC.md for all actions)
# toggle_terminal = "F4"
# leave_terminal = "Ctrl+Shift+Tab"
# new_tab = "Ctrl+T"
# close_tab = "Ctrl+W"
# focus_left_panel = "Alt+L"
# focus_right_panel = "Alt+R"
# focus_sidebar = "Alt+D"
# ... etc.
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
    }

    #[test]
    fn test_config_path() {
        let path = Config::config_path().unwrap();
        assert!(path.to_string_lossy().contains("tlacuache-tui"));
        assert!(path.to_string_lossy().ends_with("config.toml"));
    }
}