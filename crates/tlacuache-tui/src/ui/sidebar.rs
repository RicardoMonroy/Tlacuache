use anyhow::Result;
use crossterm::event::{KeyEvent, KeyCode, KeyModifiers};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState},
    Frame,
};
use std::path::PathBuf;

use tlacuache_tui_core::config::FavoriteGroup;

/// Sidebar section types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarSection {
    Places,
    Devices,
    Favorites,
}

/// Sidebar state
pub struct Sidebar {
    /// Current section being viewed
    current_section: SidebarSection,
    /// Selected index within the current section
    selected_index: usize,
    /// List state for rendering
    list_state: ListState,
    /// Places entries
    places: Vec<SidebarEntry>,
    /// Device entries
    devices: Vec<SidebarEntry>,
    /// Favorite groups
    favorites: Vec<FavoriteGroup>,
    /// Whether sidebar is focused
    focused: bool,
}

impl Sidebar {
    /// Create a new sidebar
    pub fn new() -> Self {
        let mut sidebar = Self {
            current_section: SidebarSection::Places,
            selected_index: 0,
            list_state: ListState::default().with_selected(Some(0)),
            places: Vec::new(),
            devices: Vec::new(),
            favorites: Vec::new(),
            focused: false,
        };
        sidebar.load_places();
        sidebar.load_devices();
        sidebar
    }

    /// Load places (home, XDG directories, trash)
    fn load_places(&mut self) {
        use dirs;
        
        self.places.clear();
        
        // Home directory
        if let Some(home) = dirs::home_dir() {
            self.places.push(SidebarEntry {
                name: "Inicio".to_string(),
                path: home,
                icon: "",
                entry_type: SidebarEntryType::Place,
            });
        }
        
        // XDG directories
        if let Some(downloads) = dirs::download_dir() {
            if downloads != dirs::home_dir().unwrap_or_default() {
                self.places.push(SidebarEntry {
                    name: "Descargas".to_string(),
                    path: downloads,
                    icon: "",
                    entry_type: SidebarEntryType::Place,
                });
            }
        }
        
        if let Some(documents) = dirs::document_dir() {
            if documents != dirs::home_dir().unwrap_or_default() {
                self.places.push(SidebarEntry {
                    name: "Documentos".to_string(),
                    path: documents,
                    icon: "",
                    entry_type: SidebarEntryType::Place,
                });
            }
        }
        
        if let Some(pictures) = dirs::picture_dir() {
            if pictures != dirs::home_dir().unwrap_or_default() {
                self.places.push(SidebarEntry {
                    name: "Imágenes".to_string(),
                    path: pictures,
                    icon: "",
                    entry_type: SidebarEntryType::Place,
                });
            }
        }
        
        if let Some(videos) = dirs::video_dir() {
            if videos != dirs::home_dir().unwrap_or_default() {
                self.places.push(SidebarEntry {
                    name: "Vídeos".to_string(),
                    path: videos,
                    icon: "",
                    entry_type: SidebarEntryType::Place,
                });
            }
        }
        
        if let Some(music) = dirs::audio_dir() {
            if music != dirs::home_dir().unwrap_or_default() {
                self.places.push(SidebarEntry {
                    name: "Música".to_string(),
                    path: music,
                    icon: "",
                    entry_type: SidebarEntryType::Place,
                });
            }
        }
        
        // Trash
        if let Some(home) = dirs::home_dir() {
            let trash = home.join(".local/share/Trash");
            if trash.exists() {
                self.places.push(SidebarEntry {
                    name: "Papelera".to_string(),
                    path: trash,
                    icon: "",
                    entry_type: SidebarEntryType::Place,
                });
            }
        }
    }

    /// Load devices (mounted filesystems)
    fn load_devices(&mut self) {
        self.devices.clear();
        
        // Root filesystem
        self.devices.push(SidebarEntry {
            name: "Sistema".to_string(),
            path: PathBuf::from("/"),
            icon: "",
            entry_type: SidebarEntryType::Device,
        });
        
        // Read mounted filesystems from /proc/mounts
        if let Ok(content) = std::fs::read_to_string("/proc/self/mountinfo") {
            for line in content.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 5 {
                    let mount_point = parts[4];
                    let fs_type = parts[parts.len() - 1];
                    
                    // Skip virtual filesystems
                    let skip_fs = ["proc", "sysfs", "devtmpfs", "devpts", "tmpfs", "cgroup", "cgroup2", "pstore", "bpf", "tracefs", "securityfs", "configfs", "debugfs", "hugetlbfs", "mqueue", "rpc_pipefs", "autofs", "binfmt_misc", "nsfs", "fuse.gvfsd-fuse", "fuse.portal"];
                    if skip_fs.contains(&fs_type) {
                        continue;
                    }
                    
                    let path = PathBuf::from(mount_point);
                    if path == PathBuf::from("/") {
                        continue; // Already added as "Sistema"
                    }
                    
                    // Get display name from mount point
                    let name = path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(mount_point)
                        .to_string();
                    
                    self.devices.push(SidebarEntry {
                        name,
                        path,
                        icon: "",
                        entry_type: SidebarEntryType::Device,
                    });
                }
            }
        }
    }

    /// Set favorite groups
    pub fn set_favorites(&mut self, favorites: Vec<FavoriteGroup>) {
        self.favorites = favorites;
    }

    /// Get the currently selected entry
    pub fn selected_entry(&self) -> Option<&SidebarEntry> {
        let entries = self.current_entries();
        entries.get(self.selected_index)
    }

    /// Get entries for current section
    fn current_entries(&self) -> &[SidebarEntry] {
        match self.current_section {
            SidebarSection::Places => &self.places,
            SidebarSection::Devices => &self.devices,
            SidebarSection::Favorites => {
                // For favorites, we flatten the groups
                // This is a simplified version - in reality we'd need a different structure
                &[]
            }
        }
    }

    /// Get total count of entries in current section
    fn current_entries_count(&self) -> usize {
        match self.current_section {
            SidebarSection::Places => self.places.len(),
            SidebarSection::Devices => self.devices.len(),
            SidebarSection::Favorites => {
                self.favorites.iter().map(|g| g.paths.len()).sum()
            }
        }
    }

    /// Handle key event
    pub fn handle_key(&mut self, key: KeyEvent) -> Result<Option<PathBuf>> {
        match (key.code, key.modifiers) {
            (KeyCode::Up, KeyModifiers::NONE) => {
                if self.selected_index > 0 {
                    self.selected_index -= 1;
                    self.list_state.select(Some(self.selected_index));
                }
            }
            (KeyCode::Down, KeyModifiers::NONE) => {
                let count = self.current_entries_count();
                if self.selected_index + 1 < count {
                    self.selected_index += 1;
                    self.list_state.select(Some(self.selected_index));
                }
            }
            (KeyCode::Left, KeyModifiers::NONE) => {
                // Collapse/expand or go to parent section
                self.previous_section();
            }
            (KeyCode::Right, KeyModifiers::NONE) => {
                // Expand or go to child
                self.next_section();
            }
            (KeyCode::Enter, KeyModifiers::NONE) => {
                if let Some(entry) = self.selected_entry() {
                    return Ok(Some(entry.path.clone()));
                }
            }
            (KeyCode::Char('j'), KeyModifiers::NONE) => {
                // Vim-style down
                let count = self.current_entries_count();
                if self.selected_index + 1 < count {
                    self.selected_index += 1;
                    self.list_state.select(Some(self.selected_index));
                }
            }
            (KeyCode::Char('k'), KeyModifiers::NONE) => {
                // Vim-style up
                if self.selected_index > 0 {
                    self.selected_index -= 1;
                    self.list_state.select(Some(self.selected_index));
                }
            }
            (KeyCode::Char('g'), KeyModifiers::NONE) => {
                // Go to top
                self.selected_index = 0;
                self.list_state.select(Some(0));
            }
            (KeyCode::Char('G'), KeyModifiers::SHIFT) => {
                // Go to bottom
                let count = self.current_entries_count();
                if count > 0 {
                    self.selected_index = count - 1;
                    self.list_state.select(Some(self.selected_index));
                }
            }
            _ => {}
        }
        Ok(None)
    }

    /// Switch to previous section
    fn previous_section(&mut self) {
        self.current_section = match self.current_section {
            SidebarSection::Places => SidebarSection::Favorites,
            SidebarSection::Devices => SidebarSection::Places,
            SidebarSection::Favorites => SidebarSection::Devices,
        };
        self.selected_index = 0;
        self.list_state.select(Some(0));
    }

    /// Switch to next section
    fn next_section(&mut self) {
        self.current_section = match self.current_section {
            SidebarSection::Places => SidebarSection::Devices,
            SidebarSection::Devices => SidebarSection::Favorites,
            SidebarSection::Favorites => SidebarSection::Places,
        };
        self.selected_index = 0;
        self.list_state.select(Some(0));
    }

    /// Set focus state
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Check if focused
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Render the sidebar
    pub fn render(&mut self, frame: &mut Frame, area: Rect, focused: bool) {
        self.focused = focused;
        
        // Clone entries to avoid borrow checker issues
        let entries: Vec<SidebarEntry> = match self.current_section {
            SidebarSection::Places => self.places.clone(),
            SidebarSection::Devices => self.devices.clone(),
            SidebarSection::Favorites => {
                // For favorites, we flatten the groups
                self.favorites.iter()
                    .flat_map(|g| g.paths.iter().map(|p| {
                        let path_buf = PathBuf::from(p);
                        SidebarEntry {
                            name: path_buf.file_name().unwrap_or_default().to_string_lossy().to_string(),
                            path: path_buf,
                            icon: "♥",
                            entry_type: SidebarEntryType::Favorite,
                        }
                    }))
                    .collect()
            }
        };
        
        let items: Vec<ListItem> = entries.iter().map(|entry| {
            let style = if self.focused {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            
            let line = Line::from(vec![
                Span::styled(format!("{} ", entry.icon), style),
                Span::styled(&entry.name, style),
            ]);
            
            ListItem::new(line)
        }).collect();
        
        let title = match self.current_section {
            SidebarSection::Places => " Lugares ",
            SidebarSection::Devices => " Unidades ",
            SidebarSection::Favorites => " Favoritos ",
        };
        
        let border_style = if focused {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let highlight = if focused {
            Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)
        } else {
            Style::default().bg(Color::DarkGray)
        };

        let status_text = match self.current_section {
            SidebarSection::Places => format!(" {} lugares ", self.places.len()),
            SidebarSection::Devices => format!(" {} unidades ", self.devices.len()),
            SidebarSection::Favorites => {
                let total: usize = self.favorites.iter().map(|g| g.paths.len()).sum();
                format!(" {} favoritos ", total)
            }
        };

        let list = List::new(items)
            .block(
                Block::default()
                    .title(Line::from(vec![
                        Span::styled(" ‹", Style::default().fg(Color::DarkGray)),
                        Span::raw(title),
                        Span::styled("› ", Style::default().fg(Color::DarkGray)),
                    ]))
                    .title_bottom(Line::from(Span::styled(status_text, Style::default().fg(Color::DarkGray))))
                    .borders(Borders::ALL)
                    .border_style(border_style),
            )
            .highlight_style(highlight)
            .highlight_symbol("▶ ");

        frame.render_stateful_widget(list, area, &mut self.list_state);
    }
}

/// Sidebar entry
#[derive(Debug, Clone)]
pub struct SidebarEntry {
    /// Display name
    pub name: String,
    /// Path
    pub path: PathBuf,
    /// Icon
    pub icon: &'static str,
    /// Entry type
    pub entry_type: SidebarEntryType,
}

/// Sidebar entry type
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarEntryType {
    Place,
    Device,
    Favorite,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self::new()
    }
}