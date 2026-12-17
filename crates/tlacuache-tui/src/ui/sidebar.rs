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

/// Sidebar sections, drawn stacked in this order (empty ones are hidden)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarSection {
    Places,
    Devices,
    Clouds,
    Favorites,
}

impl SidebarSection {
    const ALL: [Self; 4] = [Self::Places, Self::Devices, Self::Clouds, Self::Favorites];

    fn title(self) -> &'static str {
        match self {
            Self::Places => "Lugares",
            Self::Devices => "Unidades",
            Self::Clouds => "Nubes",
            Self::Favorites => "Favoritos",
        }
    }
}

/// A row of the stacked list: a section header or one of its entries
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Header(SidebarSection),
    Entry(SidebarSection, usize),
}

/// Sidebar state
pub struct Sidebar {
    /// Selected row (always an entry, or 0 if there are none)
    selected_index: usize,
    /// List state for rendering
    list_state: ListState,
    /// Places entries
    places: Vec<SidebarEntry>,
    /// Local disks, and the volumes behind them (same order)
    devices: Vec<SidebarEntry>,
    device_volumes: Vec<Volume>,
    /// Cloud and network mounts, and the volumes behind them
    clouds: Vec<SidebarEntry>,
    cloud_volumes: Vec<Volume>,
    /// Favorites from every group, flattened
    favorites: Vec<SidebarEntry>,
    /// Whether sidebar is focused
    focused: bool,
}

impl Sidebar {
    /// Create a new sidebar
    pub fn new() -> Self {
        let mut sidebar = Self {
            selected_index: 0,
            list_state: ListState::default(),
            places: Vec::new(),
            devices: Vec::new(),
            device_volumes: Vec::new(),
            clouds: Vec::new(),
            cloud_volumes: Vec::new(),
            favorites: Vec::new(),
            focused: false,
        };
        sidebar.load_places();
        sidebar.load_devices();
        sidebar.select_row(sidebar.first_entry_row());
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

    /// Load mounted filesystems with their sizes, split into local disks
    /// and clouds; called on load, refresh and focus, never per frame
    fn load_devices(&mut self) {
        let selected = self.selected_entry().map(|e| e.path.clone());
        let (clouds, devices): (Vec<Volume>, Vec<Volume>) =
            mounted_volumes().into_iter().partition(Volume::is_cloud);
        // No icon: with the default sidebar width an icon leaves no room for
        // the usage bar
        let entries = |volumes: &[Volume], entry_type| {
            volumes
                .iter()
                .map(|v| SidebarEntry {
                    name: v.display_name(),
                    path: v.mount_point.clone(),
                    icon: "",
                    entry_type,
                })
                .collect()
        };
        self.devices = entries(&devices, SidebarEntryType::Device);
        self.clouds = entries(&clouds, SidebarEntryType::Cloud);
        self.device_volumes = devices;
        self.cloud_volumes = clouds;
        self.reselect(selected);
    }

    /// Re-read the drives and their sizes (Ctrl+R)
    pub fn refresh_devices(&mut self) {
        self.load_devices();
    }

    /// Set favorite groups (paths may start with `~`)
    pub fn set_favorites(&mut self, groups: &[FavoriteGroup]) {
        let selected = self.selected_entry().map(|e| e.path.clone());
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
                        // Nerd Font star
                        icon: "\u{f005}",
                        entry_type: SidebarEntryType::Favorite,
                    }
                })
            })
            .collect();
        self.reselect(selected);
    }

    fn entries(&self, section: SidebarSection) -> &[SidebarEntry] {
        match section {
            SidebarSection::Places => &self.places,
            SidebarSection::Devices => &self.devices,
            SidebarSection::Clouds => &self.clouds,
            SidebarSection::Favorites => &self.favorites,
        }
    }

    fn volume(&self, section: SidebarSection, index: usize) -> Option<&Volume> {
        match section {
            SidebarSection::Devices => self.device_volumes.get(index),
            SidebarSection::Clouds => self.cloud_volumes.get(index),
            _ => None,
        }
    }

    /// Every row in drawing order: each non-empty section's header, then
    /// its entries
    fn rows(&self) -> Vec<Row> {
        SidebarSection::ALL
            .into_iter()
            .filter(|&section| !self.entries(section).is_empty())
            .flat_map(|section| {
                std::iter::once(Row::Header(section))
                    .chain((0..self.entries(section).len()).map(move |i| Row::Entry(section, i)))
            })
            .collect()
    }

    fn first_entry_row(&self) -> usize {
        self.rows()
            .iter()
            .position(|r| matches!(r, Row::Entry(..)))
            .unwrap_or(0)
    }

    fn select_row(&mut self, row: usize) {
        self.selected_index = row;
        self.list_state.select(Some(row));
    }

    /// Keep the selection on the entry at `path` after the lists change, or
    /// the first entry
    fn reselect(&mut self, path: Option<PathBuf>) {
        let rows = self.rows();
        let row = path
            .and_then(|path| {
                rows.iter().position(|&row| {
                    matches!(row, Row::Entry(s, i) if self.entries(s).get(i).is_some_and(|e| e.path == path))
                })
            })
            .unwrap_or_else(|| self.first_entry_row());
        self.select_row(row);
    }

    /// Get the currently selected entry
    pub fn selected_entry(&self) -> Option<&SidebarEntry> {
        match self.rows().get(self.selected_index)? {
            Row::Entry(section, i) => self.entries(*section).get(*i),
            Row::Header(_) => None,
        }
    }

    /// Move the selection `steps` entries down (negative: up), skipping the
    /// section headers
    pub fn move_selection(&mut self, steps: isize) {
        let rows = self.rows();
        let mut row = self.selected_index;
        for _ in 0..steps.unsigned_abs() {
            let next = if steps > 0 {
                (row + 1..rows.len()).find(|&r| matches!(rows[r], Row::Entry(..)))
            } else {
                (0..row).rev().find(|&r| matches!(rows[r], Row::Entry(..)))
            };
            match next {
                Some(next) => row = next,
                None => break,
            }
        }
        self.select_row(row);
    }

    /// First entry of the previous (`forward = false`) or next section
    fn jump_section(&mut self, forward: bool) {
        let rows = self.rows();
        let current = match rows.get(self.selected_index) {
            Some(Row::Entry(section, _)) => *section,
            _ => return,
        };
        let headers: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter_map(|(r, row)| matches!(row, Row::Header(_)).then_some(r))
            .collect();
        let Some(at) = headers
            .iter()
            .position(|&r| rows[r] == Row::Header(current))
        else {
            return;
        };
        let target = if forward {
            headers.get(at + 1)
        } else {
            at.checked_sub(1).and_then(|i| headers.get(i))
        };
        if let Some(&header) = target {
            self.select_row(header + 1);
        }
    }

    /// Handle key event
    pub fn handle_key(&mut self, key: KeyEvent) -> Result<Option<PathBuf>> {
        match (key.code, key.modifiers) {
            (KeyCode::Up, KeyModifiers::NONE) | (KeyCode::Char('k'), KeyModifiers::NONE) => {
                self.move_selection(-1);
            }
            (KeyCode::Down, KeyModifiers::NONE) | (KeyCode::Char('j'), KeyModifiers::NONE) => {
                self.move_selection(1);
            }
            (KeyCode::Left, KeyModifiers::NONE) => self.jump_section(false),
            (KeyCode::Right, KeyModifiers::NONE) => self.jump_section(true),
            (KeyCode::Enter, KeyModifiers::NONE) => {
                if let Some(entry) = self.selected_entry() {
                    return Ok(Some(entry.path.clone()));
                }
            }
            (KeyCode::Char('g'), KeyModifiers::NONE) => {
                let first = self.first_entry_row();
                self.select_row(first);
            }
            (KeyCode::Char('G'), KeyModifiers::SHIFT) => {
                self.move_selection(isize::MAX);
            }
            _ => {}
        }
        Ok(None)
    }

    /// Click at (`x`, `y`) on a sidebar drawn in `area`: on an entry it
    /// selects it and returns its path; headers and borders do nothing
    pub fn click(&mut self, area: Rect, _x: u16, y: u16) -> Option<PathBuf> {
        let row = self.entry_at(area, y)?;
        self.select_row(row);
        self.selected_entry().map(|e| e.path.clone())
    }

    /// Entry row drawn at screen row `y` of a sidebar drawn in `area`
    /// (`None` on a header, a border or past the last row)
    pub fn entry_at(&self, area: Rect, y: u16) -> Option<usize> {
        let inner = Block::default().borders(Borders::ALL).inner(area);
        if y < inner.y || y >= inner.bottom() {
            return None;
        }
        let row = self.list_state.offset() + (y - inner.y) as usize;
        matches!(self.rows().get(row), Some(Row::Entry(..))).then_some(row)
    }

    /// Set focus state; gaining it re-reads the mounts (a drive or cloud may
    /// have been mounted meanwhile)
    pub fn set_focused(&mut self, focused: bool) {
        if focused && !self.focused {
            self.load_devices();
        }
        self.focused = focused;
    }

    /// Check if focused
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Render the sidebar
    pub fn render(&mut self, frame: &mut Frame, area: Rect, focused: bool, theme: &Theme) {
        self.focused = focused;
        let rows = self.rows();
        let style = if self.focused {
            fg(theme.sidebar.foreground)
        } else {
            fg(theme.sidebar.foreground_inactive)
        };
        let dim = fg(theme.foreground_inactive);

        // Inner width minus the highlight symbol column reserved on every row
        let row_width = area.width.saturating_sub(4) as usize;
        // Same bar width on every drive and cloud so the bars line up; only
        // their names count (a long place name would squeeze the bars away)
        let widest_name = self
            .devices
            .iter()
            .chain(&self.clouds)
            .map(|e| Line::from(format!("{} {}", e.icon, e.name)).width())
            .max()
            .unwrap_or(0);
        let bar_width = row_width.saturating_sub(widest_name + 1);
        let items: Vec<ListItem> = rows
            .iter()
            .map(|row| match *row {
                Row::Header(section) => ListItem::new(Line::from(Span::styled(
                    section.title(),
                    dim.add_modifier(Modifier::BOLD),
                ))),
                Row::Entry(section, i) => {
                    let Some(entry) = self.entries(section).get(i) else {
                        return ListItem::new(Line::default());
                    };
                    let mut spans = vec![
                        Span::styled(format!("{} ", entry.icon), style),
                        Span::styled(entry.name.clone(), style),
                    ];
                    if let Some(percent) = self.volume(section, i).and_then(Volume::usage_percent) {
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
                }
            })
            .collect();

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

        // Free space of the selected drive or cloud
        let status_text = match rows.get(self.selected_index) {
            Some(Row::Entry(section, i)) => match self.volume(*section, *i) {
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
                _ => String::new(),
            },
            _ => String::new(),
        };

        let list = List::new(items)
            .block(
                Block::default()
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
    Cloud,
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

    fn entry(name: &str, entry_type: SidebarEntryType) -> SidebarEntry {
        SidebarEntry {
            name: name.to_string(),
            path: PathBuf::from(format!("/{name}")),
            icon: "",
            entry_type,
        }
    }

    /// Lugares (2), Nubes (1), sin unidades ni favoritos
    fn sidebar() -> Sidebar {
        let mut sidebar = Sidebar::new();
        sidebar.places = vec![
            entry("uno", SidebarEntryType::Place),
            entry("dos", SidebarEntryType::Place),
        ];
        sidebar.devices.clear();
        sidebar.device_volumes.clear();
        sidebar.clouds = vec![entry("OneDrive", SidebarEntryType::Cloud)];
        sidebar.cloud_volumes = vec![Volume::default()];
        sidebar.favorites.clear();
        let first = sidebar.first_entry_row();
        sidebar.select_row(first);
        sidebar
    }

    #[test]
    fn sections_are_stacked_and_empty_ones_hidden() {
        let sidebar = sidebar();
        assert_eq!(
            sidebar.rows(),
            [
                Row::Header(SidebarSection::Places),
                Row::Entry(SidebarSection::Places, 0),
                Row::Entry(SidebarSection::Places, 1),
                Row::Header(SidebarSection::Clouds),
                Row::Entry(SidebarSection::Clouds, 0),
            ]
        );
        assert_eq!(sidebar.selected_entry().unwrap().name, "uno");
    }

    #[test]
    fn selection_skips_headers_and_jumps_sections() {
        let mut sidebar = sidebar();
        sidebar.move_selection(2);
        assert_eq!(sidebar.selected_entry().unwrap().name, "OneDrive");
        sidebar.move_selection(5);
        assert_eq!(sidebar.selected_entry().unwrap().name, "OneDrive");
        sidebar.move_selection(-1);
        assert_eq!(sidebar.selected_entry().unwrap().name, "dos");
        sidebar.jump_section(true);
        assert_eq!(sidebar.selected_entry().unwrap().name, "OneDrive");
        sidebar.jump_section(false);
        assert_eq!(sidebar.selected_entry().unwrap().name, "uno");
    }

    #[test]
    fn click_selects_entries_but_not_headers() {
        let mut sidebar = sidebar();
        let area = Rect::new(0, 1, 20, 10);
        // Border, header «Lugares», entries at rows 3 and 4
        assert_eq!(sidebar.entry_at(area, 1), None);
        assert_eq!(sidebar.entry_at(area, 2), None);
        assert_eq!(sidebar.click(area, 5, 4), Some(PathBuf::from("/dos")));
        assert_eq!(sidebar.click(area, 5, 5), None);
        assert_eq!(sidebar.click(area, 5, 6), Some(PathBuf::from("/OneDrive")));
        assert_eq!(sidebar.click(area, 5, 9), None);
    }
}
