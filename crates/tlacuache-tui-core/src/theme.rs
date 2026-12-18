//! Color themes loaded from TOML (format in docs/THEMES.md)
//!
//! Every theme is merged over the bundled `nord` theme, so a user theme may
//! define only the keys it wants to change.

use crate::age::{Age, AgeBucket};
use serde::{Deserialize, Deserializer};
use std::path::{Path, PathBuf};
use toml::{Table, Value};

/// Themes bundled with the app: (name, TOML source)
pub const BUILTIN_THEMES: &[(&str, &str)] = &[
    ("nord", include_str!("../resources/themes/nord.toml")),
    ("consola", include_str!("../resources/themes/consola.toml")),
    ("claro", include_str!("../resources/themes/claro.toml")),
];

const BASE_THEME: &str = "nord";

/// A theme color, independent of the UI library
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeColor {
    /// The terminal's own default color
    Reset,
    /// One of the 16 ANSI colors (0-15), follows the terminal palette
    Ansi(u8),
    Rgb(u8, u8, u8),
}

impl ThemeColor {
    /// Parse `#RRGGBB` or a color name (`red`, `lightblue`, `dark_gray`, `reset`...)
    pub fn parse(text: &str) -> Option<Self> {
        if let Some(hex) = text.strip_prefix('#') {
            if hex.len() != 6 || !hex.is_ascii() {
                return None;
            }
            let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
            return Some(ThemeColor::Rgb(channel(0)?, channel(2)?, channel(4)?));
        }
        let name: String = text
            .chars()
            .filter(|c| !matches!(c, '_' | '-' | ' '))
            .collect::<String>()
            .to_lowercase()
            .replace("bright", "light");
        let index = match name.as_str() {
            "reset" | "default" => return Some(ThemeColor::Reset),
            "black" => 0,
            "red" => 1,
            "green" => 2,
            "yellow" => 3,
            "blue" => 4,
            "magenta" => 5,
            "cyan" => 6,
            "gray" | "grey" | "silver" => 7,
            "darkgray" | "darkgrey" => 8,
            "lightred" => 9,
            "lightgreen" => 10,
            "lightyellow" => 11,
            "lightblue" => 12,
            "lightmagenta" => 13,
            "lightcyan" => 14,
            "white" => 15,
            _ => return None,
        };
        Some(ThemeColor::Ansi(index))
    }
}

impl<'de> Deserialize<'de> for ThemeColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        ThemeColor::parse(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("color no válido: «{}»", text)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct ColorPair {
    pub background: ThemeColor,
    pub foreground: ThemeColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct SidebarColors {
    pub background: ThemeColor,
    pub foreground: ThemeColor,
    pub background_inactive: ThemeColor,
    pub foreground_inactive: ThemeColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct DialogBorder {
    pub color: ThemeColor,
}

/// Dialog colors (`dialog.button` from the GUI format is accepted and ignored)
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct DialogColors {
    pub background: ThemeColor,
    pub foreground: ThemeColor,
    pub border: DialogBorder,
}

/// Semantic colors of the `[colors]` table (other keys there are only variables)
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct SemanticColors {
    pub success: ThemeColor,
    pub warning: ThemeColor,
    pub error: ThemeColor,
}

/// Colors of file list entries (TUI extension of the GUI format)
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct FileColors {
    pub directory: ThemeColor,
    pub symlink: ThemeColor,
    pub marked: ThemeColor,
}

/// Relative age colors: now, <1min, <1h, <1d, <1w, <1month, <1year, >=1year
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct AgeColors {
    pub now: ThemeColor,
    pub minute: ThemeColor,
    pub hour: ThemeColor,
    pub day: ThemeColor,
    pub week: ThemeColor,
    pub month: ThemeColor,
    pub year: ThemeColor,
    pub old: ThemeColor,
}

/// Optional border colors, derived from `foreground_inactive` / `accent`
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct BorderColors {
    pub normal: Option<ThemeColor>,
    pub focus: Option<ThemeColor>,
}

/// A fully resolved theme
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Theme {
    pub name: String,
    pub label: String,
    pub background: ThemeColor,
    pub foreground: ThemeColor,
    pub foreground_inactive: ThemeColor,
    pub accent: ThemeColor,
    pub accent_inactive: ThemeColor,
    pub colors: SemanticColors,
    pub selection: ColorPair,
    pub focus: ColorPair,
    pub header: ColorPair,
    pub sidebar: SidebarColors,
    pub status_bar: ColorPair,
    pub dialog: DialogColors,
    pub files: FileColors,
    pub age: AgeColors,
    #[serde(default)]
    pub border: BorderColors,
}

impl Default for Theme {
    fn default() -> Self {
        Theme::from_toml(builtin(BASE_THEME).unwrap()).expect("bundled nord theme is valid")
    }
}

impl Theme {
    /// Parse a theme, taking missing keys from the base theme
    pub fn from_toml(source: &str) -> Result<Self, String> {
        let mut merged: Table =
            toml::from_str(builtin(BASE_THEME).unwrap()).map_err(|e| e.to_string())?;
        let theme: Table = toml::from_str(source).map_err(|e| e.message().to_string())?;
        merge(&mut merged, theme);
        let variables = merged
            .get("colors")
            .and_then(Value::as_table)
            .cloned()
            .unwrap_or_default();
        let mut merged = Value::Table(merged);
        substitute(&mut merged, &variables);
        Theme::deserialize(merged).map_err(|e| e.message().to_string())
    }

    /// Load theme `name`: first `<user_dir>/<name>.toml`, then a bundled theme.
    /// An unknown name or an invalid file gives nord plus a warning.
    pub fn load_from(name: &str, user_dir: Option<&Path>) -> (Theme, Option<String>) {
        let user_file = user_dir
            .map(|dir| dir.join(format!("{}.toml", name)))
            .filter(|p| p.is_file());
        let result = match (&user_file, builtin(name)) {
            (Some(path), _) => std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|source| Theme::from_toml(&source))
                .map_err(|e| format!("Tema {} no válido: {} — se usa nord", path.display(), e)),
            (None, Some(source)) => {
                Theme::from_toml(source).map_err(|e| format!("Tema «{}» no válido: {}", name, e))
            }
            (None, None) => Err(format!("Tema «{}» no encontrado — se usa nord", name)),
        };
        match result {
            Ok(theme) => (theme, None),
            Err(warning) => (Theme::default(), Some(warning)),
        }
    }

    /// Load theme `name` looking for user themes in `~/.config/tlacuache-tui/themes/`
    pub fn load(name: &str) -> (Theme, Option<String>) {
        let user_dir: Option<PathBuf> = crate::config::Config::config_dir()
            .ok()
            .map(|dir| dir.join("themes"));
        Theme::load_from(name, user_dir.as_deref())
    }

    pub fn border_normal(&self) -> ThemeColor {
        self.border.normal.unwrap_or(self.foreground_inactive)
    }

    pub fn border_focus(&self) -> ThemeColor {
        self.border.focus.unwrap_or(self.accent)
    }

    /// Color of the "Edad" column for `bucket`
    /// Color of an age. The GUI's five buckets map to the theme colors
    /// that cover the same span (`now`, `minute` and `hour` stay for user
    /// themes but are no longer used)
    pub fn age_color(&self, age: &Age) -> ThemeColor {
        let colors = &self.age;
        match age.bucket {
            AgeBucket::Hour => colors.day,
            AgeBucket::Day => colors.week,
            AgeBucket::Week => colors.month,
            AgeBucket::Month => colors.year,
            AgeBucket::Year => colors.old,
        }
    }
}

fn builtin(name: &str) -> Option<&'static str> {
    BUILTIN_THEMES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, source)| *source)
}

/// Deep-merge `over` into `base` (tables merge, other values replace)
fn merge(base: &mut Table, over: Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (Some(Value::Table(base_table)), Value::Table(over_table)) => {
                merge(base_table, over_table)
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

/// Replace strings of the form `${colors.NAME}` with that `[colors]` value
fn substitute(value: &mut Value, variables: &Table) {
    match value {
        Value::String(text) => {
            let name = text
                .strip_prefix("${colors.")
                .and_then(|rest| rest.strip_suffix('}'));
            if let Some(Value::String(color)) = name.and_then(|name| variables.get(name)) {
                *text = color.clone();
            }
        }
        Value::Table(table) => table.iter_mut().for_each(|(_, v)| substitute(v, variables)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_themes_parse() {
        for (name, source) in BUILTIN_THEMES {
            let theme = Theme::from_toml(source).unwrap_or_else(|e| panic!("{}: {}", name, e));
            assert_eq!(theme.name, *name);
            let (loaded, warning) = Theme::load_from(name, None);
            assert_eq!(warning, None);
            assert_eq!(loaded, theme);
        }
    }

    #[test]
    fn consola_uses_only_ansi_colors() {
        let (theme, _) = Theme::load_from("consola", None);
        let text = format!("{:?}", theme);
        assert!(!text.contains("Rgb"), "{}", text);
    }

    #[test]
    fn parses_colors() {
        assert_eq!(
            ThemeColor::parse("#88C0D0"),
            Some(ThemeColor::Rgb(0x88, 0xC0, 0xD0))
        );
        assert_eq!(ThemeColor::parse("Light_Blue"), Some(ThemeColor::Ansi(12)));
        assert_eq!(ThemeColor::parse("bright red"), Some(ThemeColor::Ansi(9)));
        assert_eq!(ThemeColor::parse("reset"), Some(ThemeColor::Reset));
        assert_eq!(ThemeColor::parse("#12345"), None);
        assert_eq!(ThemeColor::parse("#GG0000"), None);
        assert_eq!(ThemeColor::parse("chartreuse"), None);
    }

    #[test]
    fn partial_user_theme_inherits_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("mio.toml"),
            "name = \"mio\"\naccent = \"#FF0000\"\n[colors]\nwarning = \"yellow\"\n[age]\nnow = \"green\"\n",
        )
        .unwrap();
        let (theme, warning) = Theme::load_from("mio", Some(dir.path()));
        assert_eq!(warning, None);
        let nord = Theme::default();
        assert_eq!(theme.name, "mio");
        assert_eq!(theme.accent, ThemeColor::Rgb(255, 0, 0));
        assert_eq!(theme.age.now, ThemeColor::Ansi(2));
        assert_eq!(theme.age.old, nord.age.old);
        assert_eq!(theme.background, nord.background);
        // Derived and `${colors.*}` values follow the user's colors
        assert_eq!(theme.border_focus(), ThemeColor::Rgb(255, 0, 0));
        assert_eq!(theme.files.marked, ThemeColor::Ansi(3));
    }

    #[test]
    fn user_theme_overrides_bundled_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("claro.toml"), "accent = \"red\"\n").unwrap();
        let (theme, _) = Theme::load_from("claro", Some(dir.path()));
        assert_eq!(theme.accent, ThemeColor::Ansi(1));
    }

    #[test]
    fn unknown_or_invalid_theme_falls_back_to_nord() {
        let (theme, warning) = Theme::load_from("inexistente", None);
        assert_eq!(theme, Theme::default());
        assert!(warning.unwrap().contains("inexistente"));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("malo.toml"), "accent = \"azulito\"\n").unwrap();
        let (theme, warning) = Theme::load_from("malo", Some(dir.path()));
        assert_eq!(theme, Theme::default());
        assert!(warning.unwrap().contains("azulito"));

        std::fs::write(dir.path().join("roto.toml"), "accent = \n").unwrap();
        let (_, warning) = Theme::load_from("roto", Some(dir.path()));
        assert!(warning.is_some());
    }

    #[test]
    fn age_buckets_map_to_colors() {
        use std::time::Duration;
        let theme = Theme::default();
        let color =
            |days: u64| theme.age_color(&Age::from_duration(Duration::from_secs(days * 86400)));
        assert_eq!(color(0), theme.age.day);
        assert_eq!(color(3), theme.age.week);
        assert_eq!(color(20), theme.age.month);
        assert_eq!(color(90), theme.age.year);
        assert_eq!(color(800), theme.age.old);
    }
}
