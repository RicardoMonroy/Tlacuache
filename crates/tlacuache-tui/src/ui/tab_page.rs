//! Tab page implementation

use anyhow::Result;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use time::{macros::format_description, OffsetDateTime, UtcOffset};
use tlacuache_tui_core::{
    age::calculate_age,
    complete::{common_prefix, matching_dirs, split_last_component},
    config::ViewMode,
    entry::{FileEntry, FileType},
    filter::filter_entries,
    fs::format_bytes,
    history::History,
    sort::sort_entries,
};

use crate::ui::preview::PreviewPane;
use crate::ui::theme::{color, fg, pair};
use tlacuache_tui_core::theme::Theme;

use ratatui::{
    layout::{Alignment, Constraint, Rect},
    style::{Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Cell, Paragraph, Row, Table, TableState},
    Frame,
};

/// Local UTC offset, computed once.
///
/// `time` can only query the local offset while the process is single-threaded,
/// so this must first be called before any thread is spawned (the first
/// `TabPage::new` during `App::new` does it). Falls back to UTC.
pub fn local_offset() -> UtcOffset {
    static OFFSET: OnceLock<UtcOffset> = OnceLock::new();
    *OFFSET.get_or_init(|| UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC))
}

/// Result of handling a key while the path bar is being edited
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathBarResult {
    /// Still editing
    Continue,
    /// Editing finished (navigated or cancelled)
    Close,
}

/// Folder candidates being cycled with Tab in the path bar
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathCompletion {
    /// Path bar text before the completed component (ends with `/` or is empty)
    pub base: String,
    /// Matching folder names, natural order
    pub matches: Vec<String>,
    /// Candidate currently inserted, `None` until the first cycling Tab
    pub selected: Option<usize>,
}

/// Represents a single tab with its content and state
pub struct TabPage {
    /// Current directory path
    pub current_path: PathBuf,
    /// History of visited directories
    pub history: History,
    /// All entries of the current directory (sorted, hidden files already excluded)
    pub all_files: Vec<FileEntry>,
    /// Entries currently displayed (after quick filter)
    pub files: Vec<FileEntry>,
    /// Currently selected file index (into `files`)
    pub selected_index: usize,
    /// Current view mode
    pub view_mode: ViewMode,
    /// Whether to show hidden files
    pub show_hidden: bool,
    /// Quick filter query
    pub filter_query: String,
    /// Paths of the entries marked for an operation
    pub marked: HashSet<String>,
    /// Tab title
    pub title: String,
    /// Editable path bar text, `Some` while editing
    pub path_input: Option<String>,
    /// Tab completion candidates while several folders match
    pub path_completion: Option<PathCompletion>,
    /// Error from the last directory read, if any
    pub load_error: Option<String>,
    /// Table state (keeps scroll offset between frames)
    table_state: TableState,
    /// Visible rows in the file list, updated on render (for PageUp/PageDown)
    page_size: usize,
    /// Preview of the selected entry
    preview: PreviewPane,
}

impl TabPage {
    /// Create a new tab page and load its directory
    pub fn new(start_path: PathBuf) -> Self {
        let mut history = History::new();
        history.push(start_path.clone(), None);

        let mut tab = Self {
            title: title_for(&start_path),
            current_path: start_path,
            history,
            all_files: Vec::new(),
            files: Vec::new(),
            selected_index: 0,
            view_mode: ViewMode::Columns,
            show_hidden: false,
            filter_query: String::new(),
            marked: HashSet::new(),
            path_input: None,
            path_completion: None,
            load_error: None,
            table_state: TableState::default(),
            page_size: 10,
            preview: PreviewPane::new(),
        };
        let _ = tab.reload();
        tab
    }

    /// Set view mode
    pub fn set_view_mode(&mut self, mode: ViewMode) -> Result<()> {
        self.view_mode = mode;
        Ok(())
    }

    /// Currently selected entry
    pub fn selected_entry(&self) -> Option<&FileEntry> {
        self.files.get(self.selected_index)
    }

    /// Handle a navigation key event
    pub fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> Result<()> {
        use crossterm::event::{KeyCode, KeyModifiers};
        match (key.code, key.modifiers) {
            (KeyCode::Up, KeyModifiers::NONE) => self.move_selection(-1),
            (KeyCode::Down, KeyModifiers::NONE) => self.move_selection(1),
            (KeyCode::PageUp, KeyModifiers::NONE) => self.move_selection(-(self.page_size as isize)),
            (KeyCode::PageDown, KeyModifiers::NONE) => self.move_selection(self.page_size as isize),
            (KeyCode::Home, KeyModifiers::NONE) => self.selected_index = 0,
            (KeyCode::End, KeyModifiers::NONE) => {
                self.selected_index = self.files.len().saturating_sub(1);
            }
            (KeyCode::Enter, KeyModifiers::NONE) => self.open_selected()?,
            _ => {}
        }
        Ok(())
    }

    /// Enter the folder under the cursor (files don't open yet)
    pub fn open_selected(&mut self) -> Result<()> {
        if let Some(entry) = self.selected_entry() {
            if entry.file_type.is_dir() || Path::new(&entry.path).is_dir() {
                let path = PathBuf::from(&entry.path);
                self.navigate_to(path)?;
            }
        }
        Ok(())
    }

    /// Index of the entry drawn at screen row `y` of a file list drawn in
    /// `list_area` (the first row is the column header)
    pub fn row_at(&self, list_area: Rect, y: u16) -> Option<usize> {
        if self.files.is_empty() || y <= list_area.y || y >= list_area.bottom() {
            return None;
        }
        let index = self.table_state.offset() + (y - list_area.y - 1) as usize;
        (index < self.files.len()).then_some(index)
    }

    /// Put the cursor on entry `index`
    pub fn select_index(&mut self, index: usize) {
        self.selected_index = index.min(self.files.len().saturating_sub(1));
    }

    /// Mark or unmark the entry under the cursor, then move by `delta` rows
    pub fn mark_and_move(&mut self, delta: isize) {
        self.toggle_mark();
        self.move_selection(delta);
    }

    /// Move the selection by `delta` rows, clamped to the list
    pub fn move_selection(&mut self, delta: isize) {
        if self.files.is_empty() {
            self.selected_index = 0;
            return;
        }
        let max = self.files.len() as isize - 1;
        self.selected_index = (self.selected_index as isize + delta).clamp(0, max) as usize;
    }

    /// Mark or unmark the entry under the cursor
    pub fn toggle_mark(&mut self) {
        if let Some(path) = self.selected_entry().map(|e| e.path.clone()) {
            if !self.marked.remove(&path) {
                self.marked.insert(path);
            }
        }
    }

    /// Mark every visible entry, or clear the marks if all are already marked
    pub fn toggle_mark_all(&mut self) {
        let all_marked = !self.files.is_empty() && self.files.iter().all(|e| self.marked.contains(&e.path));
        if all_marked {
            self.marked.clear();
        } else {
            self.marked.extend(self.files.iter().map(|e| e.path.clone()));
        }
    }

    /// Clear the marks; returns false if nothing was marked
    pub fn clear_marks(&mut self) -> bool {
        let had = !self.marked.is_empty();
        self.marked.clear();
        had
    }

    /// Entries an operation applies to: the marked ones (in listing order),
    /// or the one under the cursor
    pub fn operation_targets(&self) -> Vec<PathBuf> {
        if self.marked.is_empty() {
            return self.selected_entry().map(|e| vec![PathBuf::from(&e.path)]).unwrap_or_default();
        }
        self.all_files
            .iter()
            .filter(|e| self.marked.contains(&e.path))
            .map(|e| PathBuf::from(&e.path))
            .collect()
    }

    /// Start editing the path bar
    pub fn start_path_edit(&mut self) {
        let mut text = self.current_path.to_string_lossy().to_string();
        if !text.ends_with('/') {
            text.push('/');
        }
        self.path_input = Some(text);
        self.path_completion = None;
    }

    /// Handle a key while the path bar is being edited.
    ///
    /// Returns an error (and keeps editing) when Enter is pressed on a path
    /// that is not a directory.
    pub fn handle_path_bar_key(&mut self, key: crossterm::event::KeyEvent) -> Result<PathBarResult> {
        use crossterm::event::{KeyCode, KeyModifiers};
        // Any key other than Tab/Shift+Tab ends the cycling
        let completion = self.path_completion.take();
        match key.code {
            KeyCode::Tab => {
                self.complete_path(completion, true);
                return Ok(PathBarResult::Continue);
            }
            KeyCode::BackTab => {
                self.complete_path(completion, false);
                return Ok(PathBarResult::Continue);
            }
            _ => {}
        }
        let Some(input) = self.path_input.as_mut() else {
            return Ok(PathBarResult::Close);
        };
        match (key.code, key.modifiers) {
            (KeyCode::Esc, _) => {
                self.path_input = None;
                return Ok(PathBarResult::Close);
            }
            (KeyCode::Enter, _) => {
                let text = input.clone();
                let target = self.resolve_input_path(&text);
                self.navigate_to(target)?;
                self.path_input = None;
                return Ok(PathBarResult::Close);
            }
            (KeyCode::Backspace, _) => {
                input.pop();
            }
            (KeyCode::Char('u'), KeyModifiers::CONTROL) => input.clear(),
            (KeyCode::Char(c), KeyModifiers::NONE | KeyModifiers::SHIFT) => input.push(c),
            _ => {}
        }
        Ok(PathBarResult::Continue)
    }

    /// Tab completion of the last path bar component with folder names.
    ///
    /// The first Tab inserts the single match (plus `/`) or the longest common
    /// prefix; later Tabs (`forward`) or Shift+Tabs cycle through the matches.
    fn complete_path(&mut self, completion: Option<PathCompletion>, forward: bool) {
        let Some(input) = self.path_input.clone() else {
            return;
        };
        if let Some(mut completion) = completion {
            let n = completion.matches.len();
            let next = match (completion.selected, forward) {
                (None, true) => 0,
                (None, false) => n - 1,
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
            };
            completion.selected = Some(next);
            self.path_input = Some(format!("{}{}/", completion.base, completion.matches[next]));
            self.path_completion = Some(completion);
            return;
        }
        if !forward {
            return;
        }
        let (base, prefix) = split_last_component(&input);
        let dir = self.resolve_input_path(base);
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            return;
        };
        let names: Vec<String> = read_dir
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let matches = matching_dirs(&names, prefix, self.show_hidden);
        match matches.len() {
            0 => {}
            1 => self.path_input = Some(format!("{}{}/", base, matches[0])),
            _ => {
                // A case-insensitive match may share a shorter prefix than the typed one
                let common = common_prefix(&matches);
                if common.chars().count() >= prefix.chars().count() {
                    self.path_input = Some(format!("{}{}", base, common));
                }
                self.path_completion = Some(PathCompletion { base: base.to_string(), matches, selected: None });
            }
        }
    }

    /// Resolve path bar text: expands `~` and makes relative paths relative to the current dir
    fn resolve_input_path(&self, input: &str) -> PathBuf {
        let input = input.trim();
        let path = if input == "~" {
            dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
        } else if let Some(rest) = input.strip_prefix("~/") {
            dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")).join(rest)
        } else {
            PathBuf::from(input)
        };
        if path.is_absolute() {
            path
        } else {
            self.current_path.join(path)
        }
    }

    /// Navigate to a directory, recording it in the history
    pub fn navigate_to(&mut self, path: PathBuf) -> Result<()> {
        if !path.is_dir() {
            anyhow::bail!("No es una carpeta: {}", path.display());
        }
        let path = path.canonicalize().unwrap_or(path);
        self.history.update_selected_index(Some(self.selected_index));
        self.history.push(path.clone(), None);
        self.set_path(path);
        self.selected_index = 0;
        Ok(())
    }

    /// Change the current directory without touching the history
    fn set_path(&mut self, path: PathBuf) {
        self.title = title_for(&path);
        self.current_path = path;
        self.filter_query.clear();
        self.marked.clear();
        *self.table_state.offset_mut() = 0;
        let _ = self.reload();
    }

    /// Go up one directory, keeping the folder we came from selected
    pub fn go_up(&mut self) -> Result<()> {
        let child = self.current_path.file_name().map(|n| n.to_string_lossy().to_string());
        if let Some(parent) = self.current_path.parent().map(Path::to_path_buf) {
            self.navigate_to(parent)?;
            if let Some(child) = child {
                self.select_name(&child);
            }
        }
        Ok(())
    }

    /// Go back in history
    pub fn go_back(&mut self) -> Result<()> {
        self.history.update_selected_index(Some(self.selected_index));
        if let Some(path) = self.history.go_back().cloned() {
            self.restore_from_history(path);
        }
        Ok(())
    }

    /// Go forward in history
    pub fn go_forward(&mut self) -> Result<()> {
        self.history.update_selected_index(Some(self.selected_index));
        if let Some(path) = self.history.go_forward().cloned() {
            self.restore_from_history(path);
        }
        Ok(())
    }

    fn restore_from_history(&mut self, path: PathBuf) {
        self.set_path(path);
        let index = self.history.current_entry().and_then(|e| e.selected_index).unwrap_or(0);
        self.selected_index = index.min(self.files.len().saturating_sub(1));
    }

    /// Select the entry with the given name, if present
    pub fn select_name(&mut self, name: &str) {
        if let Some(i) = self.files.iter().position(|e| e.name == name) {
            self.selected_index = i;
        }
    }

    /// Change hidden-file visibility and reload, keeping the selection by name
    pub fn refresh(&mut self, show_hidden: bool) -> Result<()> {
        self.show_hidden = show_hidden;
        let selected = self.selected_entry().map(|e| e.name.clone());
        let result = self.reload();
        if let Some(name) = selected {
            self.select_name(&name);
        }
        result
    }

    /// Re-read the current directory
    fn reload(&mut self) -> Result<()> {
        self.load_error = None;
        self.preview.invalidate();
        let mut entries = Vec::new();
        let read_dir = match std::fs::read_dir(&self.current_path) {
            Ok(read_dir) => read_dir,
            Err(e) => {
                self.all_files.clear();
                self.files.clear();
                self.selected_index = 0;
                self.load_error = Some(e.to_string());
                return Err(anyhow::anyhow!("No se pudo leer la carpeta: {}", e));
            }
        };

        for entry in read_dir.flatten() {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();

            if !self.show_hidden && file_name.starts_with('.') {
                continue;
            }

            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let file_type = FileType::from_file_type(metadata.file_type());
            // Treat symlinks to directories as directories for sorting/navigation
            let is_dir_link = file_type == FileType::Symlink && path.is_dir();

            entries.push(FileEntry {
                id: uuid::Uuid::new_v4(),
                name: file_name.clone(),
                path: path.to_string_lossy().to_string(),
                size: if file_type == FileType::File { metadata.len() } else { 0 },
                modified: OffsetDateTime::from(
                    metadata.modified().unwrap_or_else(|_| std::time::SystemTime::now()),
                ),
                created: metadata.created().ok().map(OffsetDateTime::from),
                file_type: if is_dir_link { FileType::Directory } else { file_type },
                is_hidden: file_name.starts_with('.'),
                mime_type: None,
                mode: None,
                owner: None,
                group: None,
                inode: None,
            });
        }

        sort_entries(&mut entries, true);
        self.marked.retain(|path| entries.iter().any(|e| &e.path == path));
        self.all_files = entries;
        self.apply_filter();
        Ok(())
    }

    /// Recompute `files` from `all_files` and the quick filter
    fn apply_filter(&mut self) {
        self.files = filter_entries(&self.all_files, &self.filter_query);
        if self.selected_index >= self.files.len() {
            self.selected_index = self.files.len().saturating_sub(1);
        }
    }

    /// Append a character to the quick filter
    pub fn push_filter_char(&mut self, c: char) {
        self.filter_query.push(c);
        self.selected_index = 0;
        self.apply_filter();
    }

    /// Remove the last character of the quick filter
    pub fn pop_filter_char(&mut self) {
        self.filter_query.pop();
        self.apply_filter();
    }

    /// Clear the quick filter, keeping the selected entry selected.
    /// Returns false if there was no filter.
    pub fn clear_filter(&mut self) -> bool {
        if self.filter_query.is_empty() {
            return false;
        }
        let selected = self.selected_entry().map(|e| e.name.clone());
        self.filter_query.clear();
        self.apply_filter();
        if let Some(name) = selected {
            self.select_name(&name);
        }
        true
    }

    /// Path for display, with `$HOME` shortened to `~`
    pub fn display_path(&self) -> String {
        if let Some(home) = dirs::home_dir() {
            if let Ok(rest) = self.current_path.strip_prefix(&home) {
                return if rest.as_os_str().is_empty() {
                    "~".to_string()
                } else {
                    format!("~/{}", rest.display())
                };
            }
        }
        self.current_path.display().to_string()
    }

    /// Update panel state
    pub fn update(&mut self) -> Result<()> {
        // Periodic updates (e.g., file monitoring)
        Ok(())
    }

    /// Render the file list (no border; the panel draws it)
    pub fn render_file_list(&mut self, frame: &mut Frame, area: Rect, focused: bool, theme: &Theme) {
        self.page_size = area.height.saturating_sub(2).max(1) as usize;

        if self.files.is_empty() {
            let (msg, style) = if let Some(err) = &self.load_error {
                (format!("No se pudo leer la carpeta: {}", err), fg(theme.colors.error))
            } else if !self.filter_query.is_empty() {
                (format!("Sin coincidencias para «{}»", self.filter_query), fg(theme.foreground_inactive))
            } else {
                ("(carpeta vacía)".to_string(), fg(theme.foreground_inactive))
            };
            frame.render_widget(Paragraph::new(msg).style(style).alignment(Alignment::Center), area);
            return;
        }

        let time_format = format_description!("[year]-[month]-[day] [hour]:[minute]");
        let offset = local_offset();
        let now = OffsetDateTime::now_utc();
        let show_date = area.width >= 70;

        let rows: Vec<Row> = self
            .files
            .iter()
            .map(|entry| {
                let is_dir = entry.file_type.is_dir();
                let marked = self.marked.contains(&entry.path);
                let name_style = if marked {
                    fg(theme.files.marked).add_modifier(Modifier::BOLD)
                } else if is_dir {
                    fg(theme.files.directory).add_modifier(Modifier::BOLD)
                } else if entry.file_type == FileType::Symlink {
                    fg(theme.files.symlink)
                } else {
                    Style::default()
                };
                let name = Line::from(vec![
                    Span::styled(format!("{} ", if marked { "●" } else { entry.file_type.icon() }), name_style),
                    Span::styled(entry.name.clone(), name_style),
                ]);
                let size = if is_dir { String::new() } else { format_bytes(entry.size) };
                let age = calculate_age(entry, now);

                let mut cells = vec![Cell::from(name), Cell::from(Line::from(size).alignment(Alignment::Right))];
                if show_date {
                    let modified = entry
                        .modified
                        .to_offset(offset)
                        .format(&time_format)
                        .unwrap_or_default();
                    cells.push(Cell::from(modified));
                }
                cells.push(Cell::from(Line::styled(age.display(), fg(theme.age_color(age))).alignment(Alignment::Right)));
                Row::new(cells)
            })
            .collect();

        let header_style = fg(theme.foreground_inactive).add_modifier(Modifier::BOLD);
        let mut header = vec![Cell::from("Nombre"), Cell::from(Line::from("Tamaño").alignment(Alignment::Right))];
        let mut widths = vec![Constraint::Fill(1), Constraint::Length(10)];
        if show_date {
            header.push(Cell::from("Modificado"));
            widths.push(Constraint::Length(16));
        }
        header.push(Cell::from(Line::from("Edad").alignment(Alignment::Right)));
        widths.push(Constraint::Length(5));

        let highlight = if focused {
            fg(theme.background).bg(color(theme.accent))
        } else {
            pair(theme.selection)
        };

        let table = Table::new(rows, widths)
            .header(Row::new(header).style(header_style))
            .column_spacing(1)
            .highlight_style(highlight);

        self.table_state.select(Some(self.selected_index));
        frame.render_stateful_widget(table, area, &mut self.table_state);
    }

    /// Render the one-line status bar of the panel
    pub fn render_status(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let dim = fg(theme.foreground_inactive);
        let mut spans = vec![Span::styled(format!(" {}", count_label(self.all_files.len())), dim)];
        if !self.filter_query.is_empty() {
            spans.push(Span::styled(" · filtro ", dim));
            spans.push(Span::styled(
                format!("«{}»", self.filter_query),
                fg(theme.colors.warning),
            ));
            spans.push(Span::styled(format!(" {} de {}", self.files.len(), self.all_files.len()), dim));
        }
        if !self.marked.is_empty() {
            let bytes: u64 = self.all_files.iter().filter(|e| self.marked.contains(&e.path)).map(|e| e.size).sum();
            spans.push(Span::styled(
                format!(" · {} marcados ({})", self.marked.len(), format_bytes(bytes)),
                fg(theme.files.marked),
            ));
        }
        if self.show_hidden {
            spans.push(Span::styled(" · ocultos visibles", dim));
        }
        frame.render_widget(Paragraph::new(Line::from(spans)).style(pair(theme.status_bar)), area);
    }

    /// Render the preview of the selected entry (inside the block drawn by the panel)
    pub fn render_preview(&mut self, frame: &mut Frame, area: Rect, max_text_bytes: usize, theme: &Theme) {
        let path = self.selected_entry().map(|e| PathBuf::from(&e.path));
        self.preview.render(frame, area, path.as_deref(), self.show_hidden, max_text_bytes, theme);
    }

    /// Render the details of the selected entry (inside the block drawn by the panel)
    pub fn render_details(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let label = fg(theme.foreground_inactive);
        let lines: Vec<Line> = match self.selected_entry() {
            Some(entry) => {
                let time_format = format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
                let modified = entry
                    .modified
                    .to_offset(local_offset())
                    .format(&time_format)
                    .unwrap_or_default();
                let kind = match entry.file_type {
                    FileType::Directory => "Carpeta",
                    FileType::File => "Archivo",
                    FileType::Symlink => "Enlace simbólico",
                    _ => "Especial",
                };
                let mut lines = vec![
                    Line::from(vec![Span::styled("Nombre      ", label), Span::raw(entry.name.clone())]),
                    Line::from(vec![Span::styled("Tipo        ", label), Span::raw(kind)]),
                ];
                if !entry.file_type.is_dir() {
                    lines.push(Line::from(vec![
                        Span::styled("Tamaño      ", label),
                        Span::raw(format!("{} ({} bytes)", format_bytes(entry.size), entry.size)),
                    ]));
                }
                lines.push(Line::from(vec![Span::styled("Modificado  ", label), Span::raw(modified)]));
                lines
            }
            None => vec![Line::from(Span::styled("Nada seleccionado", label))],
        };
        frame.render_widget(Paragraph::new(Text::from(lines)), area);
    }
}

/// "1 elemento" / "N elementos"
pub fn count_label(n: usize) -> String {
    if n == 1 {
        "1 elemento".to_string()
    } else {
        format!("{} elementos", n)
    }
}

/// Tab title for a path (its last component, or "/")
fn title_for(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "/".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("zeta")).unwrap();
        fs::create_dir(dir.path().join("Alfa")).unwrap();
        fs::write(dir.path().join("b10.txt"), "x").unwrap();
        fs::write(dir.path().join("b2.txt"), "x").unwrap();
        fs::write(dir.path().join(".oculto"), "x").unwrap();
        dir
    }

    fn names(tab: &TabPage) -> Vec<&str> {
        tab.files.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn test_tab_page_creation() {
        let tab = TabPage::new(PathBuf::from("/home/user"));
        assert_eq!(tab.current_path, PathBuf::from("/home/user"));
        assert_eq!(tab.title, "user");
    }

    #[test]
    fn test_loads_dirs_first_natural_order_without_hidden() {
        let dir = temp_tree();
        let tab = TabPage::new(dir.path().to_path_buf());
        assert_eq!(names(&tab), ["Alfa", "zeta", "b2.txt", "b10.txt"]);
    }

    #[test]
    fn test_show_hidden() {
        let dir = temp_tree();
        let mut tab = TabPage::new(dir.path().to_path_buf());
        tab.refresh(true).unwrap();
        assert!(names(&tab).contains(&".oculto"));
    }

    #[test]
    fn test_filter_and_clear_keeps_selection() {
        let dir = temp_tree();
        let mut tab = TabPage::new(dir.path().to_path_buf());
        tab.push_filter_char('b');
        tab.push_filter_char('1');
        assert_eq!(names(&tab), ["b10.txt"]);
        assert!(tab.clear_filter());
        assert_eq!(tab.files.len(), 4);
        assert_eq!(tab.selected_entry().unwrap().name, "b10.txt");
        assert!(!tab.clear_filter());
    }

    #[test]
    fn test_go_up_selects_previous_folder_and_back_restores() {
        let dir = temp_tree();
        let root = dir.path().canonicalize().unwrap();
        let mut tab = TabPage::new(root.clone());
        tab.navigate_to(root.join("zeta")).unwrap();
        assert!(tab.filter_query.is_empty());
        tab.go_up().unwrap();
        assert_eq!(tab.current_path, root);
        assert_eq!(tab.selected_entry().unwrap().name, "zeta");
        tab.go_back().unwrap();
        assert_eq!(tab.current_path, root.join("zeta"));
    }

    #[test]
    fn test_path_bar_relative_and_invalid() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let dir = temp_tree();
        let root = dir.path().canonicalize().unwrap();
        let mut tab = TabPage::new(root.clone());
        let key = |c| KeyEvent::new(c, KeyModifiers::NONE);

        tab.path_input = Some(String::new());
        for c in "Alfa".chars() {
            tab.handle_path_bar_key(key(KeyCode::Char(c))).unwrap();
        }
        assert_eq!(tab.handle_path_bar_key(key(KeyCode::Enter)).unwrap(), PathBarResult::Close);
        assert_eq!(tab.current_path, root.join("Alfa"));

        tab.path_input = Some("/no/existe".to_string());
        assert!(tab.handle_path_bar_key(key(KeyCode::Enter)).is_err());
        assert!(tab.path_input.is_some());
    }

    /// Type `text` in a fresh path bar and press Tab
    fn tab_complete(tab: &mut TabPage, text: &str) -> String {
        tab.path_input = Some(text.to_string());
        tab.path_completion = None;
        press(tab, crossterm::event::KeyCode::Tab)
    }

    fn press(tab: &mut TabPage, code: crossterm::event::KeyCode) -> String {
        use crossterm::event::{KeyEvent, KeyModifiers};
        let mods = if code == crossterm::event::KeyCode::BackTab { KeyModifiers::SHIFT } else { KeyModifiers::NONE };
        tab.handle_path_bar_key(KeyEvent::new(code, mods)).unwrap();
        tab.path_input.clone().unwrap()
    }

    fn completion_tree() -> (tempfile::TempDir, TabPage) {
        let dir = tempfile::tempdir().unwrap();
        for d in ["proyecto", "pruebas10", "pruebas2", "Música", "música vieja", ".config", "Año 2023", "Año 2024"] {
            fs::create_dir(dir.path().join(d)).unwrap();
        }
        fs::write(dir.path().join("proyecto.txt"), "x").unwrap();
        let tab = TabPage::new(dir.path().to_path_buf());
        (dir, tab)
    }

    #[test]
    fn test_path_completion_single_and_none() {
        let (dir, mut tab) = completion_tree();
        let root = format!("{}/", dir.path().display());
        // Files are not offered
        assert_eq!(tab_complete(&mut tab, &format!("{root}proy")), format!("{root}proyecto/"));
        assert!(tab.path_completion.is_none());
        assert_eq!(tab_complete(&mut tab, &format!("{root}zz")), format!("{root}zz"));
        assert!(tab.path_completion.is_none());
        // Relative to the current folder
        assert_eq!(tab_complete(&mut tab, "pro"), "proyecto/");
    }

    #[test]
    fn test_path_completion_common_prefix_and_cycle() {
        let (_dir, mut tab) = completion_tree();
        assert_eq!(tab_complete(&mut tab, "pru"), "pruebas");
        assert_eq!(press(&mut tab, crossterm::event::KeyCode::Tab), "pruebas2/");
        assert_eq!(press(&mut tab, crossterm::event::KeyCode::Tab), "pruebas10/");
        assert_eq!(press(&mut tab, crossterm::event::KeyCode::Tab), "pruebas2/");
        assert_eq!(press(&mut tab, crossterm::event::KeyCode::BackTab), "pruebas10/");
        assert_eq!(tab.path_completion.as_ref().unwrap().selected, Some(1));
        // Any other key ends the cycling
        press(&mut tab, crossterm::event::KeyCode::Char('x'));
        assert!(tab.path_completion.is_none());

        // Spaces and accents
        assert_eq!(tab_complete(&mut tab, "Añ"), "Año 202");
        assert_eq!(press(&mut tab, crossterm::event::KeyCode::BackTab), "Año 2024/");
    }

    #[test]
    fn test_path_completion_case_and_hidden() {
        let (_dir, mut tab) = completion_tree();
        // Case-sensitive match wins
        assert_eq!(tab_complete(&mut tab, "mú"), "música vieja/");
        // Otherwise case-insensitive; the typed text is kept if the common prefix is shorter
        assert_eq!(tab_complete(&mut tab, "MÚ"), "MÚ");
        assert_eq!(tab.path_completion.as_ref().unwrap().matches, ["Música", "música vieja"]);
        assert_eq!(tab_complete(&mut tab, "MÚSICA "), "música vieja/");

        assert_eq!(tab_complete(&mut tab, "con"), "con");
        assert_eq!(tab_complete(&mut tab, ".co"), ".config/");
        tab.show_hidden = true;
        assert_eq!(tab_complete(&mut tab, "co"), "co");
    }

    #[test]
    fn test_path_completion_home() {
        let (_dir, mut tab) = completion_tree();
        let Some(home) = dirs::home_dir() else { return };
        let names: Vec<String> = fs::read_dir(&home)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let expected = matching_dirs(&names, "", false);
        let text = tab_complete(&mut tab, "~/");
        match expected.len() {
            0 => assert_eq!(text, "~/"),
            1 => assert_eq!(text, format!("~/{}/", expected[0])),
            _ => assert_eq!(tab.path_completion.as_ref().unwrap().matches, expected),
        }
    }

    #[test]
    fn test_marks_and_operation_targets() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let dir = temp_tree();
        let mut tab = TabPage::new(dir.path().to_path_buf());
        // Without marks the cursor entry is the target
        assert_eq!(tab.operation_targets(), [dir.path().join("Alfa")]);

        tab.mark_and_move(1);
        tab.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)).unwrap();
        tab.mark_and_move(1);
        assert_eq!(tab.operation_targets(), [dir.path().join("Alfa"), dir.path().join("b2.txt")]);

        tab.toggle_mark_all();
        assert_eq!(tab.marked.len(), 4);
        tab.toggle_mark_all();
        assert!(tab.marked.is_empty());

        // Marks of entries that disappear are dropped on reload
        tab.toggle_mark();
        std::fs::remove_file(dir.path().join("b10.txt")).unwrap();
        tab.marked.insert(dir.path().join("b10.txt").to_string_lossy().to_string());
        tab.refresh(false).unwrap();
        assert!(!tab.marked.iter().any(|p| p.ends_with("b10.txt")));
    }

    #[test]
    fn test_page_navigation_clamps() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let dir = temp_tree();
        let mut tab = TabPage::new(dir.path().to_path_buf());
        tab.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE)).unwrap();
        assert_eq!(tab.selected_index, 3);
        tab.handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE)).unwrap();
        assert_eq!(tab.selected_index, 0);
        tab.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)).unwrap();
        assert_eq!(tab.selected_index, 0);
    }

    #[test]
    fn test_row_at_skips_header_and_follows_scroll() {
        let dir = temp_tree();
        let mut tab = TabPage::new(dir.path().to_path_buf());
        let list = Rect::new(5, 10, 40, 4);
        assert_eq!(tab.row_at(list, 10), None); // header
        assert_eq!(tab.row_at(list, 11), Some(0));
        assert_eq!(tab.row_at(list, 13), Some(2));
        assert_eq!(tab.row_at(list, 14), None); // below the list
        *tab.table_state.offset_mut() = 1;
        assert_eq!(tab.row_at(list, 11), Some(1));
        // Rows past the last of the 4 entries
        assert_eq!(tab.row_at(Rect::new(5, 10, 40, 40), 13), Some(3));
        assert_eq!(tab.row_at(Rect::new(5, 10, 40, 40), 14), None);
        tab.select_index(99);
        assert_eq!(tab.selected_index, tab.files.len() - 1);
    }
}
