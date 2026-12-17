use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState},
};
use std::path::PathBuf;

use tlacuache_tui_core::config::{FavoriteGroup, expand_home};
use tlacuache_tui_core::fs::{UsageLevel, Volume, format_bytes, mounted_volumes, usage_bar};
use tlacuache_tui_core::theme::Theme;

use crate::ui::theme::{color, fg};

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
    /// Volumes behind `devices`, same order
    volumes: Vec<Volume>,
    /// Favorites from every group, flattened
    favorites: Vec<SidebarEntry>,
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
            volumes: Vec::new(),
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
        if let Some(downloads) = dirs::download_dir()
            && downloads != dirs::home_dir().unwrap_or_default()
        {
            self.places.push(SidebarEntry {
                name: "Descargas".to_string(),
                path: downloads,
                icon: "",
                entry_type: SidebarEntryType::Place,
            });
        }

        if let Some(documents) = dirs::document_dir()
            && documents != dirs::home_dir().unwrap_or_default()
        {
            self.places.push(SidebarEntry {
                name: "Documentos".to_string(),
                path: documents,
                icon: "",
                entry_type: SidebarEntryType::Place,
            });
        }

        if let Some(pictures) = dirs::picture_dir()
            && pictures != dirs::home_dir().unwrap_or_default()
        {
            self.places.push(SidebarEntry {
                name: "Imágenes".to_string(),
                path: pictures,
                icon: "",
                entry_type: SidebarEntryType::Place,
            });
        }

        if let Some(videos) = dirs::video_dir()
            && videos != dirs::home_dir().unwrap_or_default()
        {
            self.places.push(SidebarEntry {
                name: "Vídeos".to_string(),
                path: videos,
                icon: "",
                entry_type: SidebarEntryType::Place,
            });
        }

        if let Some(music) = dirs::audio_dir()
            && music != dirs::home_dir().unwrap_or_default()
        {
            self.places.push(SidebarEntry {
                name: "Música".to_string(),
                path: music,
                icon: "",
                entry_type: SidebarEntryType::Place,
            });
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

    /// Load devices (mounted filesystems) with their sizes; called on load
    /// and refresh, never per frame
    fn load_devices(&mut self) {
        self.volumes = mounted_volumes();
        self.devices = self
            .volumes
            .iter()
            .map(|v| SidebarEntry {
                name: v.display_name(),
                path: v.mount_point.clone(),
                icon: "",
                entry_type: SidebarEntryType::Device,
            })
            .collect();
        if self.current_section == SidebarSection::Devices {
            self.selected_index = self
                .selected_index
                .min(self.devices.len().saturating_sub(1));
            self.list_state.select(Some(self.selected_index));
        }
    }

    /// Re-read the drives and their sizes (Ctrl+R)
    pub fn refresh_devices(&mut self) {
        self.load_devices();
    }

    /// Set favorite groups (paths may start with `~`)
    pub fn set_favorites(&mut self, groups: &[FavoriteGroup]) {
        self.favorites = groups
            .iter()
            .flat_map(|group| {
                group.paths.iter().map(move |raw| {
                    let path = expand_home(raw);
                    let base = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| raw.clone());
                    let name = if group.group.is_empty() {
                        base
                    } else {
                        format!("{} › {}", group.group, base)
                    };
                    SidebarEntry {
                        name,
                        path,
                        icon: "",
                        entry_type: SidebarEntryType::Favorite,
                    }
                })
            })
            .collect();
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
            SidebarSection::Favorites => &self.favorites,
        }
    }

    /// Get total count of entries in current section
    fn current_entries_count(&self) -> usize {
        match self.current_section {
            SidebarSection::Places => self.places.len(),
            SidebarSection::Devices => self.devices.len(),
            SidebarSection::Favorites => self.favorites.len(),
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

    /// Click at (`x`, `y`) on a sidebar drawn in `area`. On the title
    /// (top border) the left half goes to the previous section and the right
    /// half to the next; on an entry it selects it and returns its path.
    pub fn click(&mut self, area: Rect, x: u16, y: u16) -> Option<PathBuf> {
        if y == area.y {
            let title_width = Line::from(vec![
                Span::raw(" ‹"),
                Span::raw(self.section_title()),
                Span::raw("› "),
            ])
            .width() as u16;
            // The block draws its title right after the corner
            if x < area.x + 1 + title_width / 2 {
                self.previous_section();
            } else {
                self.next_section();
            }
            return None;
        }
        let index = self.entry_at(area, y)?;
        self.selected_index = index;
        self.list_state.select(Some(index));
        self.selected_entry().map(|e| e.path.clone())
    }

    /// Entry drawn at screen row `y` of a sidebar drawn in `area`
    pub fn entry_at(&self, area: Rect, y: u16) -> Option<usize> {
        let inner = Block::default().borders(Borders::ALL).inner(area);
        if y < inner.y || y >= inner.bottom() {
            return None;
        }
        let index = self.list_state.offset() + (y - inner.y) as usize;
        (index < self.current_entries_count()).then_some(index)
    }

    /// Move the selection by `delta` entries (mouse wheel)
    pub fn move_selection(&mut self, delta: isize) {
        let max = self.current_entries_count().saturating_sub(1);
        self.selected_index = self.selected_index.saturating_add_signed(delta).min(max);
        self.list_state.select(Some(self.selected_index));
    }

    /// Title of the current section
    fn section_title(&self) -> &'static str {
        match self.current_section {
            SidebarSection::Places => " Lugares ",
            SidebarSection::Devices => " Unidades ",
            SidebarSection::Favorites => " Favoritos ",
        }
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
        if self.current_section == SidebarSection::Devices {
            self.load_devices();
        }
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
        if self.current_section == SidebarSection::Devices {
            self.load_devices();
        }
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
    pub fn render(&mut self, frame: &mut Frame, area: Rect, focused: bool, theme: &Theme) {
        self.focused = focused;

        // Clone entries to avoid borrow checker issues
        let entries: Vec<SidebarEntry> = match self.current_section {
            SidebarSection::Places => self.places.clone(),
            SidebarSection::Devices => self.devices.clone(),
            SidebarSection::Favorites => self.favorites.clone(),
        };

        // Inner width minus the highlight symbol column reserved on every row
        let row_width = area.width.saturating_sub(4) as usize;
        // Same bar width on every row so the bars line up
        let widest_name = entries
            .iter()
            .map(|e| Line::from(format!("{} {}", e.icon, e.name)).width())
            .max()
            .unwrap_or(0);
        let bar_width = row_width.saturating_sub(widest_name + 1);
        let items: Vec<ListItem> = entries
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let style = if self.focused {
                    fg(theme.sidebar.foreground)
                } else {
                    fg(theme.sidebar.foreground_inactive)
                };

                let mut spans = vec![
                    Span::styled(format!("{} ", entry.icon), style),
                    Span::styled(entry.name.clone(), style),
                ];
                let usage = (self.current_section == SidebarSection::Devices)
                    .then(|| self.volumes.get(i).and_then(Volume::usage_percent))
                    .flatten();
                if let Some(percent) = usage {
                    let used = Line::from(spans.clone()).width();
                    let bar = usage_bar(percent, bar_width);
                    if !bar.is_empty() {
                        let bar_style = match UsageLevel::from_percent(percent) {
                            UsageLevel::Normal => style,
                            UsageLevel::Warning => fg(theme.colors.warning),
                            UsageLevel::Critical => fg(theme.colors.error),
                        };
                        let pad = row_width.saturating_sub(used + bar.chars().count());
                        spans.push(Span::raw(" ".repeat(pad)));
                        spans.push(Span::styled(bar, bar_style));
                    }
                }

                ListItem::new(Line::from(spans))
            })
            .collect();

        let title = self.section_title();

        let (border_style, background) = if focused {
            (fg(theme.border_focus()), theme.sidebar.background)
        } else {
            (fg(theme.border_normal()), theme.sidebar.background_inactive)
        };
        let highlight = if focused {
            fg(theme.background)
                .bg(color(theme.accent))
                .add_modifier(Modifier::BOLD)
        } else {
            fg(theme.selection.foreground).bg(color(theme.selection.background))
        };
        let dim = fg(theme.foreground_inactive);

        let status_text = match self.current_section {
            SidebarSection::Places => format!(" {} lugares ", self.places.len()),
            SidebarSection::Devices => match self.volumes.get(self.selected_index) {
                Some(Volume {
                    total_space: Some(total),
                    available_space: Some(free),
                    fs_type,
                    ..
                }) => format!(
                    " {} libre de {} · {} ",
                    format_bytes(*free),
                    format_bytes(*total),
                    fs_type.as_deref().unwrap_or("?")
                ),
                _ => format!(" {} unidades ", self.devices.len()),
            },
            SidebarSection::Favorites => format!(" {} favoritos ", self.favorites.len()),
        };

        let list = List::new(items)
            .block(
                Block::default()
                    .title(Line::from(vec![
                        Span::styled(" ‹", dim),
                        Span::raw(title),
                        Span::styled("› ", dim),
                    ]))
                    .title_bottom(Line::from(Span::styled(status_text, dim)))
                    .style(Style::default().bg(color(background)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_selects_entries_and_title_switches_sections() {
        let mut sidebar = Sidebar::new();
        sidebar.places = ["uno", "dos", "tres"]
            .iter()
            .map(|n| SidebarEntry {
                name: n.to_string(),
                path: PathBuf::from(format!("/{}", n)),
                icon: "",
                entry_type: SidebarEntryType::Place,
            })
            .collect();
        let area = Rect::new(0, 1, 20, 10);
        // Border rows and rows past the entries
        assert_eq!(sidebar.entry_at(area, 1), None);
        assert_eq!(sidebar.entry_at(area, 2), Some(0));
        assert_eq!(sidebar.entry_at(area, 5), None);
        assert_eq!(sidebar.click(area, 5, 4), Some(PathBuf::from("/tres")));
        assert_eq!(sidebar.selected_index, 2);
        sidebar.move_selection(-5);
        assert_eq!(sidebar.selected_index, 0);
        sidebar.move_selection(5);
        assert_eq!(sidebar.selected_index, 2);

        // Title: right half → next section, left half → previous
        assert_eq!(sidebar.click(area, 12, 1), None);
        assert_eq!(sidebar.current_section, SidebarSection::Devices);
        assert_eq!(sidebar.selected_index, 0);
        sidebar.click(area, 2, 1);
        assert_eq!(sidebar.current_section, SidebarSection::Places);
    }
}
