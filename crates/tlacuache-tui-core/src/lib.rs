//! Tlacuache TUI Core - Pure logic, no TUI dependencies
//!
//! This crate contains all the core data models, filesystem operations,
//! sorting, filtering, and other business logic for the Tlacuache file manager.

pub mod age;
pub mod bulk_rename;
pub mod clipboard;
pub mod complete;
pub mod config;
pub mod entry;
pub mod filetype;
pub mod filter;
pub mod fs;
pub mod history;
pub mod keymap;
pub mod ops;
pub mod preview;
pub mod search;
pub mod shell;
pub mod sort;
pub mod theme;
pub mod undo;

// Re-export commonly used types
pub use age::AgeBucket;
pub use config::Config;
pub use entry::{FileEntry, FileType};
pub use filetype::{FileTypeCategory, get_file_category, get_mime_type};
pub use filter::filter_entries;
pub use history::History;
pub use keymap::{Action, Key, KeyMap, KeyName};
pub use shell::{
    Shell, build_shell_command, escape_for_shell, escape_path_for_shell, parse_shell_command,
};
pub use sort::{SortBy, SortOrder, sort_entries};
pub use theme::{Theme, ThemeColor};

#[cfg(test)]
mod tests {
    #[test]
    fn test_core_crate_compiles() {
        // This test ensures the crate compiles and all modules are accessible
        let _ = crate::entry::FileType::File;
        let _ = crate::sort::SortBy::Name;
        let _ = crate::filter::filter_entries(&[], "");
        let _ = crate::age::AgeBucket::Now;
        let _ = crate::history::History::new();
        let _ = crate::config::Config::default();
        let _ = crate::keymap::KeyMap::with_defaults();
        let _ = crate::shell::Shell::default();
        let _ = crate::filetype::FileTypeCategory::Text;
    }
}
