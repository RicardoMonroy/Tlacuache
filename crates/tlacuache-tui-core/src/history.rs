//! Back/forward history per tab

use std::path::PathBuf;

/// History entry representing a visited directory
#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub path: PathBuf,
    pub selected_index: Option<usize>,
}

/// Navigation history for a tab (back/forward)
#[derive(Debug, Clone, Default)]
pub struct History {
    entries: Vec<HistoryEntry>,
    current: usize, // Index of current position
}

impl History {
    /// Create a new empty history
    pub fn new() -> Self {
        Self::default()
    }

    /// Create history with an initial path
    pub fn with_initial(path: PathBuf) -> Self {
        Self {
            entries: vec![HistoryEntry {
                path,
                selected_index: None,
            }],
            current: 0,
        }
    }

    /// Get the current path
    pub fn current_path(&self) -> Option<&PathBuf> {
        self.entries.get(self.current).map(|e| &e.path)
    }

    /// Get the current entry
    pub fn current_entry(&self) -> Option<&HistoryEntry> {
        self.entries.get(self.current)
    }

    /// Check if we can go back
    pub fn can_go_back(&self) -> bool {
        self.current > 0
    }

    /// Check if we can go forward
    pub fn can_go_forward(&self) -> bool {
        self.current + 1 < self.entries.len()
    }

    /// Go back in history
    pub fn go_back(&mut self) -> Option<&PathBuf> {
        if self.can_go_back() {
            self.current -= 1;
            Some(&self.entries[self.current].path)
        } else {
            None
        }
    }

    /// Go forward in history
    pub fn go_forward(&mut self) -> Option<&PathBuf> {
        if self.can_go_forward() {
            self.current += 1;
            Some(&self.entries[self.current].path)
        } else {
            None
        }
    }

    /// Push a new path to history (truncates forward history)
    pub fn push(&mut self, path: PathBuf, selected_index: Option<usize>) {
        // Truncate any forward history
        self.entries.truncate(self.current + 1);
        // Add new entry
        self.entries.push(HistoryEntry {
            path,
            selected_index,
        });
        self.current = self.entries.len() - 1;
    }

    /// Update the selected index for the current entry
    pub fn update_selected_index(&mut self, index: Option<usize>) {
        if let Some(entry) = self.entries.get_mut(self.current) {
            entry.selected_index = index;
        }
    }

    /// Get all history entries (for debugging/display)
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    /// Get current index
    pub fn current_index(&self) -> usize {
        self.current
    }

    /// Clear history
    pub fn clear(&mut self) {
        self.entries.clear();
        self.current = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_history_basic() {
        let mut history = History::with_initial(PathBuf::from("/home"));
        assert_eq!(history.current_path(), Some(&PathBuf::from("/home")));

        history.push(PathBuf::from("/home/user"), None);
        assert_eq!(history.current_path(), Some(&PathBuf::from("/home/user")));
        assert!(history.can_go_back());
        assert!(!history.can_go_forward());

        history.push(PathBuf::from("/home/user/docs"), None);
        assert_eq!(
            history.current_path(),
            Some(&PathBuf::from("/home/user/docs"))
        );

        history.go_back();
        assert_eq!(history.current_path(), Some(&PathBuf::from("/home/user")));

        history.go_back();
        assert_eq!(history.current_path(), Some(&PathBuf::from("/home")));

        assert!(!history.can_go_back());
    }

    #[test]
    fn test_history_truncates_forward() {
        let mut history = History::with_initial(PathBuf::from("/home"));
        history.push(PathBuf::from("/home/user"), None);
        history.push(PathBuf::from("/home/user/docs"), None);

        history.go_back(); // back to /home/user
        history.push(PathBuf::from("/home/user/downloads"), None); // should truncate /home/user/docs

        assert_eq!(history.entries.len(), 3);
        assert_eq!(
            history.entries[2].path,
            PathBuf::from("/home/user/downloads")
        );
    }
}
