//! Tab page implementation

use anyhow::Result;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::fs as std_fs;
use std::io;
use std::str::FromStr;
use time::{macros::format_description, OffsetDateTime};
use tlacuache_tui_core::{
    config::ViewMode,
    entry::FileEntry,
    entry::FileType,
    history::History,
};
use uuid::Uuid;

use ratatui::{
    layout::Rect,
    Frame,
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, StatefulWidget, Tabs, Table, TableState, Cell, Row},
};

use crate::layout::{FocusArea, calculate_panel_layout};

/// Represents a single tab with its content and state
pub struct TabPage {
    /// Current directory path
    pub current_path: PathBuf,
    /// History of visited directories
    pub history: History,
    /// Currently displayed files
    pub files: Vec<FileEntry>,
    /// Currently selected file index
    pub selected_index: usize,
    /// Current view mode
    pub view_mode: tlacuache_tui_core::config::ViewMode,
    /// Whether to show hidden files
    pub show_hidden: bool,
    /// Current filter string
    pub filter_query: String,
    /// Tab title
    pub title: String,
    /// Cached token for gio initialization (if needed)
    #[doc(hidden)]
    pub _gio_token: OnceLock<()>,
}

impl TabPage {
    /// Create a new tab page
    pub fn new(start_path: PathBuf) -> Self {
        let mut history = History::new();
        history.push(start_path.clone(), None);
        
        let title = start_path.file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new("/"))
            .to_string_lossy()
            .to_string();
        
        let mut tab = Self {
            current_path: start_path,
            history,
            files: Vec::new(),
            selected_index: 0,
            view_mode: tlacuache_tui_core::config::ViewMode::Columns,
            show_hidden: false,
            filter_query: String::new(),
            title,
            _gio_token: OnceLock::new(),
        };
        // Load initial directory contents
        let _ = tab.refresh(false, "");
        tab
    }
    
    /// Get the mutable active tab
    pub fn active_tab_mut(&mut self) -> &mut Self {
        self
    }
    
    /// Set view mode
    pub fn set_view_mode(&mut self, mode: ViewMode) -> Result<()> {
        self.view_mode = mode;
        Ok(())
    }
    
    /// Handle key event
    pub fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> Result<()> {
        use crossterm::event::{KeyCode, KeyModifiers};
        match (key.code, key.modifiers) {
            (KeyCode::Up, KeyModifiers::NONE) => {
                if self.selected_index > 0 {
                    self.selected_index -= 1;
                }
            }
            (KeyCode::Down, KeyModifiers::NONE) => {
                if self.selected_index + 1 < self.files.len() {
                    self.selected_index += 1;
                }
            }
            (KeyCode::Enter, KeyModifiers::NONE) => {
                if let Some(entry) = self.files.get(self.selected_index) {
                    if entry.file_type.is_dir() {
                        self.navigate_to(PathBuf::from(entry.path.clone()))?;
                    }
                }
            }
            (KeyCode::Backspace, KeyModifiers::NONE) => {
                self.go_up()?;
            }
            _ => {}
        }
        Ok(())
    }
    
    /// Handle path bar key event
    pub fn handle_path_bar_key(&mut self, _key: crossterm::event::KeyEvent) -> Result<()> {
        // Path bar handling would go here
        Ok(())
    }
    
    /// Navigate to a path
    pub fn navigate_to(&mut self, path: PathBuf) -> Result<()> {
        if path.is_dir() {
            self.history.push(path.clone(), Some(self.selected_index));
            self.current_path = path;
            let title = self.current_path.file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new("/"))
                .to_string_lossy()
                .to_string();
            self.title = title;
            self.selected_index = 0;
            // Trigger refresh to load new directory contents
            let show_hidden = self.show_hidden;
            let filter_query = self.filter_query.clone();
            let _ = self.refresh(show_hidden, &filter_query);
        }
        Ok(())
    }
    
    /// Go up one directory
    pub fn go_up(&mut self) -> Result<()> {
        if let Some(parent) = self.current_path.parent() {
            self.navigate_to(parent.to_path_buf())?;
        }
        Ok(())
    }
    
    /// Go back in history
    pub fn go_back(&mut self) -> Result<()> {
        if let Some(path) = self.history.go_back() {
            let path_clone = path.clone();
            self.current_path = path_clone;
            let title = self.current_path.file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new("/"))
                .to_string_lossy()
                .to_string();
            self.title = title;
            // Get selected index from history entry
            if let Some(entry) = self.history.current_entry() {
                self.selected_index = entry.selected_index.unwrap_or(0);
            }
            // Trigger refresh to load directory contents
            let show_hidden = self.show_hidden;
            let filter_query = self.filter_query.clone();
            let _ = self.refresh(show_hidden, &filter_query);
        }
        Ok(())
    }
    
    /// Go forward in history
    pub fn go_forward(&mut self) -> Result<()> {
        if let Some(path) = self.history.go_forward() {
            let path_clone = path.clone();
            self.current_path = path_clone;
            let title = self.current_path.file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new("/"))
                .to_string_lossy()
                .to_string();
            self.title = title;
            // Get selected index from history entry
            if let Some(entry) = self.history.current_entry() {
                self.selected_index = entry.selected_index.unwrap_or(0);
            }
            // Trigger refresh to load directory contents
            let show_hidden = self.show_hidden;
            let filter_query = self.filter_query.clone();
            let _ = self.refresh(show_hidden, &filter_query);
        }
        Ok(())
    }
    
    /// Refresh panel content by loading directory listing
    pub fn refresh(&mut self, show_hidden: bool, filter: &str) -> Result<()> {
        self.show_hidden = show_hidden;
        self.filter_query = filter.to_string();
        

        
        // Synchronous directory listing using std::fs
        let mut entries = Vec::new();
        match std::fs::read_dir(&self.current_path) {
            Ok(read_dir) => {
                for entry in read_dir.flatten() {
                    let path = entry.path();
                    let file_name = path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    
                    // Skip hidden files if not show_hidden
                    if !show_hidden && file_name.starts_with('.') {
                        continue;
                    }
                    
                    // Get metadata
                    let metadata = match entry.metadata() {
                        Ok(meta) => meta,
                        Err(_) => continue,
                    };
                    
                    // Determine file type
                    let file_type = tlacuache_tui_core::entry::FileType::from_file_type(metadata.file_type());
                    
                    // Basic FileEntry fields
                    let file_entry = tlacuache_tui_core::entry::FileEntry {
                        id: uuid::Uuid::new_v4(),
                        name: file_name.clone(),
                        path: path.to_string_lossy().to_string(),
                        size: if file_type == tlacuache_tui_core::entry::FileType::File {
                            metadata.len()
                        } else {
                            0
                        },
                        modified: OffsetDateTime::from(metadata.modified().unwrap_or_else(|_| std::time::SystemTime::now())),
                        created: metadata.created().ok().map(OffsetDateTime::from),
                        file_type,
                        is_hidden: file_name.starts_with('.'),
                        mime_type: None,
                        mode: None,
                        owner: None,
                        group: None,
                        inode: None,
                    };
                    
                    entries.push(file_entry);
                }
            }
            Err(e) => {
                // On error, clear files and return error
                self.files.clear();
                return Err(anyhow::anyhow!("Failed to read directory: {}", e));
            }
        }
        
        // Apply filter if any
        if !filter.is_empty() {
            entries.retain(|entry| entry.matches_filter(filter));
        }
        
        // Sort entries (basic sort by name for now)
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        
        // Update files and reset selection
        self.files = entries;
        if self.selected_index >= self.files.len() && !self.files.is_empty() {
            self.selected_index = self.files.len() - 1;
        } else if self.files.is_empty() {
            self.selected_index = 0;
        }
        
        Ok(())
    }
    
    /// Update panel state
    pub fn update(&mut self) -> Result<()> {
        // Periodic updates (e.g., file monitoring)
        Ok(())
    }
    
    /// Render file list in the given area
    pub fn render_file_list(&mut self, frame: &mut Frame, area: Rect, focus: FocusArea) {
        if self.files.is_empty() {
            let empty = vec![Line::from("No files to display")];
            let paragraph = Paragraph::new(Text::from(empty))
                .block(
                    Block::default()
                        .title(format!(" {} ", self.title))
                        .borders(Borders::ALL)
                        .style(if focus == FocusArea::LeftPanel || focus == FocusArea::RightPanel {
                            Style::default().fg(Color::Yellow)
                        } else {
                            Style::default()
                        }),
                );
            frame.render_widget(paragraph, area);
            return;
        }
        
        // Create time format for display
        let time_format = format_description!("[year]-[month]-[day] [hour]:[minute]");
        
        // Create list items
        let items: Vec<ListItem> = self.files
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let mut lines = Vec::new();
                
                // Icon based on file type
                let icon = match entry.file_type {
                    tlacuache_tui_core::entry::FileType::Directory => "📁 ",
                    tlacuache_tui_core::entry::FileType::Symlink => "🔗 ",
                    tlacuache_tui_core::entry::FileType::File => "📄 ",
                    _ => "❓ ",
                };
                
                // File name
                let name = Line::from(format!("{}{}", icon, entry.name));
                
                // Size (for files)
                let size = if entry.file_type == tlacuache_tui_core::entry::FileType::File {
                    format!("{:>8}", entry.size)
                } else {
                    "     <DIR>".to_string()
                };
                
                // Modified date
                let modified = entry.modified.format(&time_format).unwrap_or_else(|_| "Invalid date".to_string());
                
                // Combine into lines
                lines.push(name);
                lines.push(Line::from(format!("  {}  {}", size, modified)));
                
                // Highlight selected item
                let style = if i == self.selected_index {
                    Style::default().bg(Color::DarkGray).fg(Color::White)
                } else {
                    Style::default()
                };
                
                ListItem::new(lines).style(style)
            })
            .collect();
        
        // Create list with highlight
        let list = List::new(items)
            .block(
                Block::default()
                    .title(format!(" {} ", self.title))
                    .borders(Borders::ALL)
                    .style(if focus == FocusArea::LeftPanel || focus == FocusArea::RightPanel {
                        Style::default().fg(Color::Yellow)
                    } else {
                        Style::default()
                    }),
            )
            .highlight_style(
                Style::default()
                    .bg(Color::DarkGray)
                    .fg(Color::White),
            )
            .highlight_symbol("> ");
        
        // Render list with state
        let mut state = ListState::default().with_selected(Some(self.selected_index));
        frame.render_stateful_widget(list, area, &mut state);
    }
    
    /// Render preview in the given area
    pub fn render_preview(&mut self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title("Preview")
            .borders(Borders::ALL);
        
        let empty = vec![Line::from("No preview available")];
        let paragraph = Paragraph::new(Text::from(empty))
            .block(block);
        
        frame.render_widget(paragraph, area);
    }
    
    /// Render terminal in the given area
    pub fn render_terminal(&mut self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title("Terminal")
            .borders(Borders::ALL);
        
        let empty = vec![Line::from("Terminal not implemented")];
        let paragraph = Paragraph::new(Text::from(empty))
            .block(block);
        
        frame.render_widget(paragraph, area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    
    #[test]
    fn test_tab_page_creation() {
        let tab = TabPage::new(PathBuf::from("/home/user"));
        assert_eq!(tab.current_path, PathBuf::from("/home/user"));
        assert_eq!(tab.title, "user");
    }
}