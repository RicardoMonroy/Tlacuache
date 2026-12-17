//! Loading the user's settings (config, keymap, theme) and noticing when
//! their files change, so the app can reload them while it runs

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use tlacuache_tui_core::{config::Config, keymap::KeyMap, theme::Theme};

/// How often the watched files are checked
const CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// Everything derived from `config.toml`
pub struct Settings {
    pub config: Config,
    pub keymap: KeyMap,
    pub theme: Theme,
    /// Problems that did not stop loading (bad keys, unknown theme…)
    pub warnings: Vec<String>,
}

impl Settings {
    /// Keymap and theme for `config`
    pub fn from_config(config: Config) -> Self {
        let (keymap, mut warnings) = KeyMap::from_config(&config.keys);
        let (theme, theme_warning) = Theme::load(config.effective_theme());
        warnings.extend(theme_warning);
        Self {
            config,
            keymap,
            theme,
            warnings,
        }
    }

    /// Load `path` (the default location if `None`); fails only if the
    /// config file exists but cannot be read or parsed
    pub fn load(path: Option<&Path>) -> Result<Self> {
        let config = match path {
            Some(path) => Config::load_from(path)?,
            None => Config::load()?,
        };
        Ok(Self::from_config(config))
    }
}

/// The user's theme file for `theme_name`, where `Theme::load` looks first
fn user_theme_path(theme_name: &str) -> Option<PathBuf> {
    Config::config_dir()
        .ok()
        .map(|dir| dir.join("themes").join(format!("{}.toml", theme_name)))
}

/// Notices changes to `config.toml` and to the active user theme file
pub struct ConfigWatch {
    config_path: PathBuf,
    /// Watched files and their modification times (`None`: missing)
    seen: Vec<(PathBuf, Option<SystemTime>)>,
    last_check: Instant,
}

impl ConfigWatch {
    pub fn new(config_path: PathBuf, theme_name: &str) -> Self {
        let mut watch = Self {
            config_path,
            seen: Vec::new(),
            last_check: Instant::now(),
        };
        watch.reset(theme_name);
        watch
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    fn snapshot(&self, theme_name: &str) -> Vec<(PathBuf, Option<SystemTime>)> {
        std::iter::once(self.config_path.clone())
            .chain(user_theme_path(theme_name))
            .map(|path| {
                let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                (path, modified)
            })
            .collect()
    }

    /// Take the current state of the files as seen (after a reload)
    pub fn reset(&mut self, theme_name: &str) {
        self.seen = self.snapshot(theme_name);
    }

    /// Whether a watched file changed since the last call that returned true;
    /// checks the disk at most once per `CHECK_INTERVAL`
    pub fn changed(&mut self, theme_name: &str) -> bool {
        if self.last_check.elapsed() < CHECK_INTERVAL {
            return false;
        }
        self.last_check = Instant::now();
        let now = self.snapshot(theme_name);
        if now == self.seen {
            return false;
        }
        self.seen = now;
        true
    }

    #[cfg(test)]
    pub(crate) fn force_check(&mut self) {
        self.last_check = Instant::now() - CHECK_INTERVAL;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_changes_once_and_throttles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "").unwrap();
        let mut watch = ConfigWatch::new(path.clone(), "nord");
        watch.force_check();
        assert!(!watch.changed("nord"));

        // Same size, later mtime: still a change
        let later = SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert!(!watch.changed("nord"), "checked less than a second ago");
        watch.force_check();
        assert!(watch.changed("nord"));
        watch.force_check();
        assert!(!watch.changed("nord"), "reported only once");

        // Deleting the file is a change too
        std::fs::remove_file(&path).unwrap();
        watch.force_check();
        assert!(watch.changed("nord"));
    }

    #[test]
    fn invalid_config_is_an_error_and_missing_one_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(Settings::load(Some(&path)).unwrap().warnings.is_empty());
        std::fs::write(&path, "[general\n").unwrap();
        assert!(Settings::load(Some(&path)).is_err());
        std::fs::write(&path, "[theme]\nname = \"nada\"\n").unwrap();
        let settings = Settings::load(Some(&path)).unwrap();
        assert_eq!(settings.warnings.len(), 1, "{:?}", settings.warnings);
    }
}
