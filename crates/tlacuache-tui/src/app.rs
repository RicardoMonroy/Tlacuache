use anyhow::Result;
use crossterm::event::{KeyEvent, MouseEvent};
use ratatui::layout::{Position, Rect};
use std::path::PathBuf;
use tokio::sync::mpsc;
use tracing::debug;

use tlacuache_tui_core::{
    bulk_rename,
    clipboard::{self, FileClipboard, SystemTool},
    config::{Config, TerminalConfig, ViewMode},
    fs::ops_runner::{self, OpRequest},
    keymap::{Action, KeyMap},
    ops::ConflictInfo,
    sort::{SortBy, SortOrder},
    undo::{self, UndoStep},
};

use crate::event_handler::AppEvent;
use crate::keys;
use crate::layout::{
    FocusArea, LayoutResult, calculate_layout, panel_areas, panel_render_options, tab_at,
};
use crate::settings::{ConfigWatch, Settings};
use crate::ui::dialogs::{
    BulkRename, ConfirmAction, Dialog, DialogOutcome, InputPurpose, TextInput,
};
use crate::ui::help::HelpView;
use crate::ui::ops_panel::{self, OpsEvent, OpsPanel};
use crate::ui::sidebar::Sidebar;
use crate::ui::tab_page::count_label;
use crate::ui::tab_page::{ClickTarget, PathBarResult, TabPage};
use crate::ui::terminal::EmbeddedTerminal;

/// Narrowest sidebar, in columns
pub const SIDEBAR_MIN_WIDTH: u16 = 12;
/// Columns added or removed per resize key press
const SIDEBAR_STEP: u16 = 2;

/// Rows moved per mouse wheel step
const WHEEL_STEP: isize = 3;
/// Longest gap between the clicks of a double click
const DOUBLE_CLICK_TIME: std::time::Duration = std::time::Duration::from_millis(400);

/// Where the config puts the preview
fn preview_position(config: &Config) -> crate::layout::PreviewPosition {
    match config.preview.position {
        tlacuache_tui_core::config::PreviewPosition::Bottom => {
            crate::layout::PreviewPosition::Bottom
        }
        tlacuache_tui_core::config::PreviewPosition::Right => crate::layout::PreviewPosition::Right,
    }
}

/// Default time a status message stays visible
const STATUS_DURATION: std::time::Duration = std::time::Duration::from_secs(3);

/// Global application state
pub struct App {
    /// Application configuration
    pub config: Config,
    /// Keys for each action (defaults + `[keys]` of the config)
    pub keymap: KeyMap,
    /// Colors used by every render function (nord until `main` loads the configured one)
    pub theme: tlacuache_tui_core::theme::Theme,
    /// Left panel (always present)
    pub left_panel: Panel,
    /// Right panel (kept while hidden so its tabs survive F3)
    pub right_panel: Option<Panel>,
    /// Which panel currently has focus (0 = left, 1 = right)
    pub active_panel_index: usize,
    /// Sidebar state
    pub sidebar: Sidebar,
    /// Whether sidebar is visible
    pub sidebar_visible: bool,
    /// Sidebar width in columns (the layout limits it to half the screen)
    pub sidebar_width: u16,
    /// Preview position for panels
    pub preview_position: crate::layout::PreviewPosition,
    /// Whether preview is visible
    pub preview_visible: bool,
    /// Current focus area
    pub focus: FocusArea,
    /// Event sender for async operations
    pub event_tx: mpsc::UnboundedSender<AppEvent>,
    /// Whether the application should quit
    pub should_quit: bool,
    /// Whether we're in dual-pane mode
    pub dual_pane: bool,
    /// Window size
    pub size: Rect,
    /// Show hidden files
    pub show_hidden: bool,
    /// Status message to display
    pub status_message: Option<String>,
    /// Status message timestamp
    pub status_timestamp: Option<std::time::Instant>,
    /// How long the current status message stays visible
    status_duration: std::time::Duration,
    /// Modal dialog on top of everything, if any
    pub dialog: Option<Dialog>,
    /// Size calculation for the current permanent-delete confirmation
    delete_size: Option<std::sync::mpsc::Receiver<(u64, usize)>>,
    /// Help screen, if open
    pub help: Option<HelpView>,
    /// File operation queue
    pub ops: OpsPanel,
    /// Conflict waiting for the dialog to be free
    pending_conflict: Option<ConflictInfo>,
    /// Quit once the running operation has stopped
    quit_after_ops: bool,
    /// Area of the help or dialog drawn last; the mouse is ignored outside it
    pub modal_area: Option<Rect>,
    /// While dragging the sidebar border: column of the grab point
    /// relative to the border
    sidebar_drag: Option<i32>,
    /// Last click on a file list (time, panel, entry), to detect double clicks
    last_click: Option<(std::time::Instant, usize, usize)>,
    /// Reloads the config file when it changes (set by `watch_config`)
    config_watch: Option<ConfigWatch>,
    /// Finished operations that Ctrl+Z can revert, newest last
    undo: Vec<UndoStep>,
    /// Entries copied or cut with Ctrl+C / Ctrl+X, shared by every tab
    pub clipboard: Option<FileClipboard>,
    /// Paths of the cut entries, drawn dimmed
    pub cut_paths: std::collections::HashSet<String>,
    /// Tool that mirrors the clipboard to the system one, if any
    system_clipboard: Option<SystemTool>,
}

impl App {
    /// Create the application, applying `config` and `keymap`. Both panels
    /// open in `start_dir` (the home directory if `None`).
    pub fn new(
        config: Config,
        keymap: KeyMap,
        start_dir: Option<PathBuf>,
        event_tx: mpsc::UnboundedSender<AppEvent>,
    ) -> Result<Self> {
        let start_dir = start_dir
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        let show_hidden = config.general.show_hidden;

        let mut left_panel = Panel::new(start_dir.clone(), config.general.default_view)?;
        let mut right_panel = if config.general.dual_pane {
            Some(Panel::new(start_dir, config.general.default_view)?)
        } else {
            None
        };
        if show_hidden {
            left_panel.refresh(true)?;
            if let Some(panel) = right_panel.as_mut() {
                panel.refresh(true)?;
            }
        }
        let right_panel_present = right_panel.is_some();
        let sidebar_width = config.general.sidebar_width.max(SIDEBAR_MIN_WIDTH);

        let mut sidebar = Sidebar::new();
        sidebar.set_favorites(&config.favorites);

        let preview_position = preview_position(&config);

        Ok(Self {
            config,
            keymap,
            left_panel,
            right_panel,
            active_panel_index: 0,
            sidebar,
            sidebar_visible: true,
            sidebar_width,
            preview_position,
            preview_visible: true,
            focus: FocusArea::LeftPanel,
            event_tx,
            should_quit: false,
            dual_pane: right_panel_present,
            size: Rect::default(),
            show_hidden,
            status_message: None,
            theme: Default::default(),
            status_timestamp: None,
            status_duration: STATUS_DURATION,
            dialog: None,
            delete_size: None,
            help: None,
            ops: OpsPanel::new(),
            pending_conflict: None,
            quit_after_ops: false,
            modal_area: None,
            sidebar_drag: None,
            last_click: None,
            config_watch: None,
            undo: Vec::new(),
            clipboard: None,
            cut_paths: Default::default(),
            // Tests must never touch the user's real clipboard
            system_clipboard: if cfg!(test) {
                None
            } else {
                clipboard::system_tool()
            },
        })
    }

    /// Remember a finished operation so Ctrl+Z can revert it
    fn push_undo(&mut self, step: UndoStep) {
        const MAX_UNDO: usize = 50;
        if self.undo.len() == MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(step);
    }

    /// Ctrl+Z: revert the last operation, never overwriting anything
    fn undo_last(&mut self) {
        let Some(step) = self.undo.pop() else {
            self.set_status("Nada que deshacer".to_string());
            return;
        };
        let report = undo::undo(&step, &ops_runner::trash_path, &undo::trash_dirs_for);
        self.refresh_all();
        let mut message = format!("Deshecho: {}", step.describe());
        if !report.problems.is_empty() {
            message = if report.done == 0 {
                format!("No se pudo deshacer: {}", step.describe())
            } else {
                message
            };
            message.push_str(&format!(" · {}", report.problems.join(" · ")));
        }
        self.set_status_for(
            message,
            std::time::Duration::from_secs(if report.problems.is_empty() { 3 } else { 10 }),
        );
    }

    /// Reload the settings whenever `config_path` (or the active user theme
    /// file) changes on disk
    pub fn watch_config(&mut self, config_path: PathBuf) {
        self.config_watch = Some(ConfigWatch::new(config_path, self.config.effective_theme()));
    }

    fn reload_config_if_changed(&mut self) {
        let theme_name = self.config.effective_theme().to_string();
        let Some(watch) = self.config_watch.as_mut() else {
            return;
        };
        if !watch.changed(&theme_name) {
            return;
        }
        let path = watch.config_path().to_path_buf();
        match Settings::load(Some(&path)) {
            Ok(settings) => self.apply_settings(settings),
            Err(e) => self.set_status_for(
                format!("{} — se conserva la configuración anterior", e),
                std::time::Duration::from_secs(10),
            ),
        }
    }

    /// Apply reloaded settings. Hidden files, dual pane and sidebar width only
    /// change if their value in the file changed, so session toggles survive.
    pub fn apply_settings(&mut self, settings: Settings) {
        let Settings {
            config,
            keymap,
            theme,
            warnings,
        } = settings;
        let old = std::mem::replace(&mut self.config, config);
        let (old_general, general) = (&old.general, self.config.general.clone());
        self.keymap = keymap;
        self.theme = theme;
        self.sidebar.set_favorites(&self.config.favorites);
        self.preview_position = preview_position(&self.config);

        if general.show_hidden != old_general.show_hidden && general.show_hidden != self.show_hidden
        {
            self.show_hidden = general.show_hidden;
            self.refresh_all();
        }
        if general.dual_pane != old_general.dual_pane && general.dual_pane != self.dual_pane {
            self.toggle_dual_pane();
        }
        if general.sidebar_width != old_general.sidebar_width {
            self.set_sidebar_width(general.sidebar_width as i32);
        }
        if general.mouse != old_general.mouse {
            use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
            let mut stdout = std::io::stdout();
            let _ = if general.mouse {
                crossterm::execute!(stdout, EnableMouseCapture)
            } else {
                crossterm::execute!(stdout, DisableMouseCapture)
            };
        }
        if let Some(watch) = self.config_watch.as_mut() {
            watch.reset(self.config.effective_theme());
        }

        let mut message = "Configuración recargada".to_string();
        for warning in &warnings {
            message.push_str(" · ");
            message.push_str(warning);
        }
        let duration = if warnings.is_empty() {
            STATUS_DURATION
        } else {
            std::time::Duration::from_secs(10)
        };
        self.set_status_for(message, duration);
    }

    /// Get the currently active panel
    pub fn active_panel(&self) -> &Panel {
        if self.active_panel_index == 0 {
            &self.left_panel
        } else {
            self.right_panel
                .as_ref()
                .expect("Right panel should exist when active")
        }
    }

    /// Get mutable reference to the active panel
    pub fn active_panel_mut(&mut self) -> &mut Panel {
        if self.active_panel_index == 0 {
            &mut self.left_panel
        } else {
            self.right_panel
                .as_mut()
                .expect("Right panel should exist when active")
        }
    }

    /// Get the inactive panel (for copy/move operations)
    pub fn inactive_panel(&self) -> Option<&Panel> {
        if self.active_panel_index == 0 {
            self.right_panel.as_ref().filter(|_| self.dual_pane)
        } else {
            Some(&self.left_panel)
        }
    }

    /// Get mutable reference to the inactive panel
    pub fn inactive_panel_mut(&mut self) -> Option<&mut Panel> {
        if self.active_panel_index == 0 {
            if self.dual_pane {
                self.right_panel.as_mut()
            } else {
                None
            }
        } else {
            Some(&mut self.left_panel)
        }
    }

    /// Whether the right panel is currently shown
    fn right_panel_shown(&self) -> bool {
        self.dual_pane && self.right_panel.is_some()
    }

    /// Focus area corresponding to the active panel
    fn active_panel_focus(&self) -> FocusArea {
        if self.active_panel_index == 1 {
            FocusArea::RightPanel
        } else {
            FocusArea::LeftPanel
        }
    }

    /// Make the given panel (0 = left, 1 = right) active and focused
    fn focus_panel(&mut self, index: usize) {
        if index == 1 && !self.right_panel_shown() {
            return;
        }
        self.active_panel_index = index;
        self.focus = self.active_panel_focus();
    }

    /// Switch focus between panels
    pub fn toggle_panel_focus(&mut self) {
        if self.right_panel_shown() {
            self.focus_panel(1 - self.active_panel_index);
        }
    }

    /// Toggle dual-pane mode; the right panel keeps its tabs while hidden
    pub fn toggle_dual_pane(&mut self) {
        self.dual_pane = !self.dual_pane;
        if !self.dual_pane {
            if self.active_panel_index == 1 {
                self.focus_panel(0);
            }
        } else if self.right_panel.is_none() {
            let start = self.active_panel().active_tab().current_path.clone();
            if let Ok(mut panel) = Panel::new(start, self.config.general.default_view) {
                let _ = panel.refresh(self.show_hidden);
                self.right_panel = Some(panel);
            }
        }
    }

    /// Toggle sidebar visibility
    pub fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
        if !self.sidebar_visible && self.focus == FocusArea::Sidebar {
            self.focus = self.active_panel_focus();
        }
    }

    /// Change the sidebar width by `delta` columns, showing it if hidden
    pub fn resize_sidebar(&mut self, delta: i32) {
        // Start from the width actually drawn, which the layout may have limited
        let current = self.sidebar_width.min(self.max_sidebar_width());
        self.set_sidebar_width(current as i32 + delta);
    }

    /// Set the sidebar width, between `SIDEBAR_MIN_WIDTH` and half the screen, showing it if hidden
    pub fn set_sidebar_width(&mut self, width: i32) {
        self.sidebar_width =
            width.clamp(SIDEBAR_MIN_WIDTH as i32, self.max_sidebar_width() as i32) as u16;
        self.sidebar_visible = true;
    }

    /// Widest sidebar for the current screen
    fn max_sidebar_width(&self) -> u16 {
        // Size is unknown until the first resize event
        if self.size.width == 0 {
            u16::MAX
        } else {
            (self.size.width / 2).max(SIDEBAR_MIN_WIDTH)
        }
    }

    /// Toggle terminal visibility in the active panel
    pub fn toggle_terminal(&mut self) {
        if self.active_panel().terminal_visible && self.focus == FocusArea::Terminal {
            self.active_panel_mut().terminal_visible = false;
            self.focus = self.active_panel_focus();
            return;
        }
        if self.active_panel().terminal.is_none() {
            let cwd = self.active_panel().active_tab().current_path.clone();
            // Calculate the same content area used by the renderer before launching the shell.
            self.active_panel_mut().terminal_visible = true;
            let layout = calculate_layout(self, self.size);
            let area = if self.active_panel_index == 0 {
                layout.left_panel
            } else {
                layout.right_panel.unwrap_or_default()
            };
            let opts = panel_render_options(self, self.active_panel_index);
            let area = panel_areas(self.active_panel(), area, opts).terminal;
            match EmbeddedTerminal::spawn(
                &cwd,
                &self.config.terminal.shell,
                area.height.saturating_sub(1),
                area.width,
            ) {
                Ok(terminal) => {
                    let panel = self.active_panel_mut();
                    panel.shell_cwd = Some(cwd.clone());
                    panel.terminal_panel_cwd = Some(cwd);
                    panel.terminal_desynced = false;
                    panel.pending_shell_cd = None;
                    panel.failed_shell_cd = None;
                    panel.terminal = Some(terminal);
                }
                Err(e) => {
                    self.active_panel_mut().terminal_visible = false;
                    self.set_status(format!("No se pudo abrir la terminal: {e}"));
                    return;
                }
            }
        }
        self.active_panel_mut().terminal_visible = true;
        self.focus = FocusArea::Terminal;
    }

    /// Toggle preview visibility
    pub fn toggle_preview(&mut self) {
        self.preview_visible = !self.preview_visible;
    }

    /// Toggle hidden files in every tab of both panels
    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        let show_hidden = self.show_hidden;
        let _ = self.left_panel.refresh(show_hidden);
        if let Some(panel) = self.right_panel.as_mut() {
            let _ = panel.refresh(show_hidden);
        }
        self.set_status(
            if show_hidden {
                "Mostrando archivos ocultos"
            } else {
                "Ocultando archivos ocultos"
            }
            .to_string(),
        );
    }

    /// Set the window size
    pub fn set_size(&mut self, size: Rect) {
        self.size = size;
    }

    /// Handle a key event: dialogs and the path bar take every key; in the
    /// file list typed characters filter, the rest go through the keymap
    pub fn handle_key_event(&mut self, key: KeyEvent) -> Result<()> {
        let result = self.dispatch_key_event(key);
        self.sync_terminals();
        result
    }

    fn dispatch_key_event(&mut self, key: KeyEvent) -> Result<()> {
        debug!("Key event: {:?}", key);
        use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};

        if key.kind == KeyEventKind::Release {
            return Ok(());
        }

        if self.dialog.is_some() {
            self.handle_dialog_key(key);
            return Ok(());
        }

        if let Some(help) = self.help.as_mut() {
            if !help.handle_key(key) {
                self.help = None;
            }
            return Ok(());
        }

        let action = keys::key_from_event(&key).and_then(|k| self.keymap.action_for(&k));
        if self.focus == FocusArea::Terminal {
            if let Some(
                action @ (Action::ToggleTerminal
                | Action::LeaveTerminal
                | Action::FocusLeftPanel
                | Action::FocusRightPanel
                | Action::FocusSidebar),
            ) = action
            {
                if let Some(terminal) = self.active_panel_mut().terminal.as_mut() {
                    terminal.scroll_to_bottom();
                }
                if let Err(e) = self.run_action(action) {
                    self.set_status(e.to_string());
                }
            } else if let Some(terminal) = self.active_panel_mut().terminal.as_mut() {
                if key.modifiers == KeyModifiers::SHIFT
                    && matches!(key.code, KeyCode::PageUp | KeyCode::PageDown)
                {
                    terminal.scroll(key.code == KeyCode::PageUp);
                } else if let Err(e) = terminal.send_key(key) {
                    self.set_status(format!("Error de terminal: {e}"));
                }
            }
            return Ok(());
        }
        if action == Some(Action::Quit) {
            self.request_quit();
            return Ok(());
        }

        // The path bar captures every other key while it is being edited
        if self.focus == FocusArea::PathBar {
            return self.handle_path_bar_key(key);
        }

        let in_panel = matches!(self.focus, FocusArea::LeftPanel | FocusArea::RightPanel);
        if in_panel {
            // Quick filter: typing filters; while there is a filter, Space
            // and Backspace edit it instead of running their actions
            let tab = self.active_panel_mut().active_tab_mut();
            let filtering = !tab.filter_query.is_empty();
            if let Some(c) = keys::typed_char(&key)
                && (filtering || action.is_none())
            {
                tab.push_filter_char(c);
                return Ok(());
            }
            if filtering && (key.code, key.modifiers) == (KeyCode::Backspace, KeyModifiers::NONE) {
                tab.pop_filter_char();
                return Ok(());
            }
        }

        match action {
            Some(action) if in_panel || !action.is_panel_only() => {
                if let Err(e) = self.run_action(action) {
                    self.set_status(e.to_string());
                }
            }
            _ => match self.focus {
                FocusArea::LeftPanel | FocusArea::RightPanel => self.handle_panel_key(key),
                FocusArea::Sidebar => self.handle_sidebar_key(key)?,
                FocusArea::PathBar | FocusArea::Terminal => {}
            },
        }
        Ok(())
    }

    /// Run a keymap action
    fn run_action(&mut self, action: Action) -> Result<()> {
        let show_hidden = self.show_hidden;
        match action {
            Action::Quit => self.request_quit(),
            Action::GoUp => self.go_up()?,
            Action::HistoryBack => self.go_back()?,
            Action::HistoryForward => self.go_forward()?,
            Action::Search => self.dialog = Some(Dialog::search()),
            Action::MarkDown => self.active_panel_mut().active_tab_mut().mark_and_move(1),
            Action::MarkUp => self.active_panel_mut().active_tab_mut().mark_and_move(-1),
            Action::SelectAll => self.active_panel_mut().active_tab_mut().toggle_mark_all(),
            Action::InvertSelection => self.active_panel_mut().active_tab_mut().invert_marks(),
            Action::OpenExternalTerminal => {
                let dir = self.active_panel().active_tab().current_path.clone();
                if let Err(e) = crate::launch::open_terminal_in(&dir) {
                    self.set_status(e);
                }
            }
            Action::CopyToPanel => self.request_transfer(false),
            Action::MoveToPanel => self.request_transfer(true),
            Action::CopyFiles => self.copy_to_clipboard(false),
            Action::CutFiles => self.copy_to_clipboard(true),
            Action::PasteFiles => self.paste_clipboard(),
            Action::Rename => self.request_rename(),
            Action::NewDirectory => self.request_mkdir(),
            Action::NewFile => self.request_new_file(),
            Action::Trash => self.request_trash(),
            Action::Delete => self.request_delete(),
            Action::NewTab => self.active_panel_mut().new_tab(show_hidden),
            Action::CloseTab => self.active_panel_mut().close_current_tab(),
            Action::NextTab => self.active_panel_mut().next_tab(),
            Action::PrevTab => self.active_panel_mut().prev_tab(),
            Action::ToggleDualPane => self.toggle_dual_pane(),
            Action::ToggleTerminal => self.toggle_terminal(),
            Action::LeaveTerminal => {
                if self.focus == FocusArea::Terminal {
                    self.focus = self.active_panel_focus();
                }
            }
            Action::ToggleSidebar => self.toggle_sidebar(),
            Action::SidebarNarrower => self.resize_sidebar(-(SIDEBAR_STEP as i32)),
            Action::SidebarWider => self.resize_sidebar(SIDEBAR_STEP as i32),
            Action::Help => self.help = Some(HelpView::new(&self.keymap)),
            Action::TogglePreview => self.toggle_preview(),
            Action::ToggleHidden => self.toggle_hidden(),
            Action::ViewColumns => self.set_view_mode(ViewMode::Columns)?,
            Action::ViewList => self.set_view_mode(ViewMode::List)?,
            Action::ViewIcons => self.set_view_mode(ViewMode::Icons)?,
            Action::SwitchPanel => {
                if self.focus == FocusArea::Sidebar {
                    self.focus = self.active_panel_focus();
                } else {
                    self.toggle_panel_focus();
                }
            }
            Action::FocusLeftPanel => self.focus_panel(0),
            Action::FocusRightPanel => self.focus_panel(1),
            Action::FocusSidebar => {
                if self.sidebar_visible {
                    self.focus = FocusArea::Sidebar;
                }
            }
            Action::FocusPathBar => {
                self.focus = FocusArea::PathBar;
                self.active_panel_mut().active_tab_mut().start_path_edit();
            }
            Action::Undo => self.undo_last(),
            Action::Refresh => {
                self.sidebar.refresh_devices();
                self.refresh_active_panel()?
            }
        }
        self.sync_terminals();
        Ok(())
    }

    /// Paste belongs only to the focused shell; modals capture input first.
    pub fn handle_paste(&mut self, text: &str) {
        if self.focus == FocusArea::Terminal
            && self.dialog.is_none()
            && self.help.is_none()
            && let Some(terminal) = self.active_panel_mut().terminal.as_mut()
            && let Err(e) = terminal.paste(text)
        {
            self.set_status(format!("Error de terminal: {e}"));
        }
    }

    /// Quit, asking first if an operation is running
    fn request_quit(&mut self) {
        if self.ops.is_busy() {
            self.dialog = Some(Dialog::confirm(
                "Salir",
                vec![
                    "Hay una operación en curso.".into(),
                    "¿Cancelarla y salir?".into(),
                ],
                ConfirmAction::CancelAndQuit,
            ));
        } else {
            self.should_quit = true;
        }
    }

    /// First key bound to `action`, as shown to the user
    pub fn key_hint(&self, action: Action) -> Option<String> {
        self.keymap.first_key(action).map(|k| k.to_string())
    }

    /// Keys for the focused panel that aren't actions: Esc and list navigation
    fn handle_panel_key(&mut self, key: KeyEvent) {
        use crossterm::event::KeyCode;
        let tab = self.active_panel_mut().active_tab_mut();
        if key.code == KeyCode::Esc {
            if !tab.clear_filter()
                && !tab.cancel_search()
                && !tab.clear_marks()
                && self.ops.is_busy()
            {
                self.dialog = Some(Dialog::confirm(
                    "Cancelar operación",
                    vec!["¿Cancelar la operación en curso y las que están en cola?".into()],
                    ConfirmAction::CancelOperation,
                ));
            }
            return;
        }
        if let Err(e) = tab.handle_key(key) {
            self.set_status(e.to_string());
        }
    }

    /// Keys while a dialog is open
    fn handle_dialog_key(&mut self, key: KeyEvent) {
        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };
        match dialog.handle_key(key) {
            DialogOutcome::Pending => {}
            DialogOutcome::Close => self.dialog = None,
            DialogOutcome::Confirmed(action) => {
                self.dialog = None;
                match action {
                    ConfirmAction::Run(request) => {
                        self.active_panel_mut().active_tab_mut().clear_marks();
                        self.ops.enqueue(request);
                    }
                    ConfirmAction::CancelOperation => self.ops.cancel_all(),
                    ConfirmAction::CancelAndQuit => {
                        self.ops.cancel_all();
                        self.quit_after_ops = true;
                    }
                }
            }
            DialogOutcome::Submitted(purpose, name) => {
                let result = match &purpose {
                    InputPurpose::Rename(path) => ops_runner::rename_entry(path, &name),
                    InputPurpose::Mkdir(dir) => ops_runner::create_dir(dir, &name),
                    InputPurpose::NewFile(dir) => ops_runner::create_file(dir, &name),
                };
                match result {
                    Ok(target) => {
                        match &purpose {
                            InputPurpose::Rename(path) if *path != target => {
                                self.push_undo(UndoStep::Renamed(vec![(path.clone(), target)]))
                            }
                            InputPurpose::Rename(_) => {}
                            InputPurpose::Mkdir(_) | InputPurpose::NewFile(_) => {
                                self.push_undo(UndoStep::Created(vec![target]))
                            }
                        }
                        // Keep the dialog open on error so the name can be fixed
                        self.dialog = None;
                        self.refresh_all();
                        self.active_panel_mut().active_tab_mut().select_name(&name);
                    }
                    Err(e) => self.set_status(e),
                }
            }
            DialogOutcome::BulkRename(plan) => {
                let conflicts = plan.conflicts();
                if conflicts > 0 {
                    self.set_status(format!(
                        "Hay {} con conflicto; corrígelos para aplicar",
                        conflicts
                    ));
                    return;
                }
                self.dialog = None;
                let renames: Vec<(PathBuf, PathBuf)> = plan
                    .items
                    .iter()
                    .filter(|item| !item.unchanged())
                    .map(|item| {
                        (
                            item.source.clone(),
                            item.source.with_file_name(&item.new_name),
                        )
                    })
                    .collect();
                let result = bulk_rename::apply(&plan);
                if result.is_ok() && !renames.is_empty() {
                    self.push_undo(UndoStep::Renamed(renames));
                }
                self.active_panel_mut().active_tab_mut().clear_marks();
                self.refresh_all();
                match result {
                    Ok(paths) => {
                        if let Some(name) = paths.first().and_then(|p| p.file_name()) {
                            let name = name.to_string_lossy().to_string();
                            self.active_panel_mut().active_tab_mut().select_name(&name);
                        }
                        let n = paths.len();
                        self.set_status(match n {
                            0 => "Ningún nombre cambia".to_string(),
                            1 => "1 entrada renombrada".to_string(),
                            _ => format!("{} entradas renombradas", n),
                        });
                    }
                    Err(e) => self.set_status(format!("Error al renombrar: {}", e)),
                }
            }
            DialogOutcome::Resolved(resolution) => {
                self.dialog = None;
                self.ops.resolve(resolution);
            }
            DialogOutcome::CancelOperation => {
                self.dialog = None;
                self.ops.cancel_all();
            }
            DialogOutcome::Search(query, mode) => {
                if query.trim().is_empty() {
                    self.set_status("Escribe el texto a buscar".to_string());
                    return;
                }
                self.dialog = None;
                let show_hidden = self.show_hidden;
                let panel = self.active_panel_mut();
                panel.new_tab(show_hidden);
                panel.active_tab_mut().start_search(query, mode);
            }
        }
    }

    /// F5/F6: copy or move the marked entries (or the one under the cursor) to the other panel
    fn request_transfer(&mut self, is_move: bool) {
        let Some(dest_dir) = self
            .inactive_panel()
            .map(|p| p.active_tab().current_path.clone())
        else {
            self.set_status("Abre el segundo panel con F3 para elegir el destino".to_string());
            return;
        };
        let tab = self.active_panel().active_tab();
        let sources = tab.operation_targets();
        if sources.is_empty() {
            self.set_status("No hay nada seleccionado".to_string());
            return;
        }
        // Search results come from many folders; the queue skips those already there
        if is_move && tab.search.is_none() && tab.current_path == dest_dir {
            self.set_status("El destino es la misma carpeta".to_string());
            return;
        }

        let (verb, title) = if is_move {
            ("Mover", "Mover")
        } else {
            ("Copiar", "Copiar")
        };
        let what = describe_targets(&sources);
        let dest_label = display_path(&dest_dir);
        let request = if is_move {
            OpRequest::Move { sources, dest_dir }
        } else {
            OpRequest::Copy { sources, dest_dir }
        };
        self.dialog = Some(Dialog::confirm(
            title,
            vec![format!("{} {} a:", verb, what), dest_label],
            ConfirmAction::Run(request),
        ));
    }

    /// Ctrl+C / Ctrl+X: put the marked entries (or the one under the cursor)
    /// in the clipboard
    fn copy_to_clipboard(&mut self, cut: bool) {
        let tab = self.active_panel_mut().active_tab_mut();
        let paths = tab.operation_targets();
        if paths.is_empty() {
            self.set_status("No hay nada seleccionado".to_string());
            return;
        }
        tab.clear_marks();
        if let Some(tool) = self.system_clipboard {
            clipboard::write_system(tool, &paths);
        }
        let verb = match (cut, paths.len()) {
            (false, 1) => "copiado",
            (false, _) => "copiados",
            (true, 1) => "cortado",
            (true, _) => "cortados",
        };
        self.set_status(format!(
            "{} {} al portapapeles",
            count_label(paths.len()),
            verb
        ));
        self.set_clipboard(Some(FileClipboard { paths, cut }));
    }

    fn set_clipboard(&mut self, clipboard: Option<FileClipboard>) {
        self.cut_paths = match &clipboard {
            Some(FileClipboard { paths, cut: true }) => paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
            _ => Default::default(),
        };
        self.clipboard = clipboard;
    }

    /// Ctrl+V: copy or move the clipboard entries into the active tab's folder;
    /// with nothing copied here, take the files of the system clipboard
    fn paste_clipboard(&mut self) {
        let dest_dir = self.active_panel().active_tab().current_path.clone();
        let FileClipboard {
            paths: sources,
            cut,
        } = match (&self.clipboard, self.system_clipboard) {
            (Some(clipboard), _) => clipboard.clone(),
            (None, Some(tool)) => FileClipboard {
                paths: clipboard::read_system(tool, std::time::Duration::from_millis(200)),
                cut: false,
            },
            (None, None) => FileClipboard {
                paths: Vec::new(),
                cut: false,
            },
        };
        if sources.is_empty() {
            self.set_status("El portapapeles está vacío".to_string());
            return;
        }
        if cut
            && sources
                .iter()
                .all(|p| p.parent() == Some(dest_dir.as_path()))
        {
            self.set_status("El destino es la misma carpeta".to_string());
            return;
        }
        if cut {
            // A cut is pasted once: a second Ctrl+V must not queue another move
            self.clipboard = None;
            self.cut_paths.clear();
        }
        self.ops.enqueue(if cut {
            OpRequest::Move { sources, dest_dir }
        } else {
            OpRequest::Copy { sources, dest_dir }
        });
    }

    /// Shift+Supr always asks for explicit permanent-delete confirmation.
    fn request_delete(&mut self) {
        let sources = self.active_panel().active_tab().operation_targets();
        if sources.is_empty() {
            self.set_status("No hay nada seleccionado".into());
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let paths = sources.clone();
        std::thread::spawn(move || {
            let total = paths
                .iter()
                .map(|path| ops_runner::tree_size(path))
                .fold((0, 0), |(bytes, files), (b, f)| (bytes + b, files + f));
            let _ = tx.send(total);
        });
        self.delete_size = Some(rx);
        self.dialog = Some(Dialog::Delete {
            sources,
            total: None,
        });
    }

    fn poll_delete_size(&mut self) {
        if let Some(Dialog::Delete { total, .. }) = self.dialog.as_mut() {
            if let Some(rx) = &self.delete_size {
                match rx.try_recv() {
                    Ok(size) => {
                        *total = Some(size);
                        self.delete_size = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => self.delete_size = None,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        } else {
            self.delete_size = None;
        }
    }

    /// Supr: send the marked entries (or the one under the cursor) to the trash
    fn request_trash(&mut self) {
        let sources = self.active_panel().active_tab().operation_targets();
        if sources.is_empty() {
            self.set_status("No hay nada seleccionado".to_string());
            return;
        }
        let what = describe_targets(&sources);
        let request = OpRequest::Trash { sources };
        if self.config.general.confirm_trash {
            self.dialog = Some(Dialog::confirm(
                "Papelera",
                vec![format!("¿Enviar {} a la papelera?", what)],
                ConfirmAction::Run(request),
            ));
        } else {
            self.active_panel_mut().active_tab_mut().clear_marks();
            self.ops.enqueue(request);
        }
    }

    /// F7: ask for the name of a new directory in the current one
    fn request_mkdir(&mut self) {
        let dir = self.active_panel().active_tab().current_path.clone();
        self.dialog = Some(Dialog::input(
            "Nueva carpeta",
            format!("Nombre de la nueva carpeta en {}", display_path(&dir)),
            TextInput::new(""),
            InputPurpose::Mkdir(dir),
        ));
    }

    /// Ctrl+Alt+N: ask for the name of a new empty file in the current directory
    fn request_new_file(&mut self) {
        let dir = self.active_panel().active_tab().current_path.clone();
        self.dialog = Some(Dialog::input(
            "Nuevo archivo",
            format!("Nombre del nuevo archivo en {}", display_path(&dir)),
            TextInput::new(""),
            InputPurpose::NewFile(dir),
        ));
    }

    /// F2: ask for a new name for the entry under the cursor
    fn request_rename(&mut self) {
        let tab = self.active_panel().active_tab();
        if tab.marked.len() > 1 {
            self.dialog = Some(Dialog::BulkRename(BulkRename::new(tab.operation_targets())));
            return;
        }
        let Some(entry) = self.active_panel().active_tab().selected_entry() else {
            self.set_status("No hay nada seleccionado".to_string());
            return;
        };
        // Search results are named by their relative path
        let path = PathBuf::from(&entry.path);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut input = TextInput::new(&name);
        if !entry.file_type.is_dir() {
            input = input.cursor_before_extension();
        }
        self.dialog = Some(Dialog::input(
            "Renombrar",
            format!("Nuevo nombre para «{}»:", name),
            input,
            InputPurpose::Rename(path),
        ));
    }

    /// Re-read every tab of both panels (keeps the cursor on the same names)
    pub fn refresh_all(&mut self) {
        let show_hidden = self.show_hidden;
        let _ = self.left_panel.refresh(show_hidden);
        if let Some(panel) = self.right_panel.as_mut() {
            let _ = panel.refresh(show_hidden);
        }
    }

    /// React to the operation queue: conflicts open a dialog, completions refresh the panels
    fn poll_operations(&mut self) {
        for event in self.ops.poll() {
            match event {
                OpsEvent::Conflict(info) => self.pending_conflict = Some(info),
                OpsEvent::Finished(request, report) => {
                    let done = report.done_paths.clone();
                    if !done.is_empty() {
                        match &request {
                            OpRequest::Copy { .. } => self.push_undo(UndoStep::Created(
                                done.into_iter().map(|d| d.1).collect(),
                            )),
                            OpRequest::Move { .. } => self.push_undo(UndoStep::Moved(done)),
                            OpRequest::Trash { .. } => self.push_undo(UndoStep::Trashed(
                                done.into_iter().map(|d| d.0).collect(),
                            )),
                            OpRequest::Delete { .. } => {}
                        }
                    }
                    // A pasted cut empties the clipboard once the move is done
                    if let (
                        OpRequest::Move { sources, .. },
                        Some(FileClipboard { paths, cut: true }),
                    ) = (&request, &self.clipboard)
                        && sources == paths
                    {
                        self.set_clipboard(None);
                    }
                    self.refresh_all();
                    self.set_status(ops_panel::summarize(&request, &report));
                }
            }
        }
        if self.dialog.is_none()
            && let Some(info) = self.pending_conflict.take()
        {
            self.dialog = Some(Dialog::conflict(info));
        }
        if self.quit_after_ops && !self.ops.is_busy() {
            self.should_quit = true;
        }
    }

    /// Keys for the path bar being edited in the active tab
    fn handle_path_bar_key(&mut self, key: KeyEvent) -> Result<()> {
        match self
            .active_panel_mut()
            .active_tab_mut()
            .handle_path_bar_key(key)
        {
            Ok(PathBarResult::Continue) => {}
            Ok(PathBarResult::Close) => self.focus = self.active_panel_focus(),
            Err(e) => self.set_status(e.to_string()),
        }
        self.sync_terminals();
        Ok(())
    }

    /// Keys for the sidebar; Enter opens the selected place in the active panel
    fn handle_sidebar_key(&mut self, key: KeyEvent) -> Result<()> {
        use crossterm::event::KeyCode;
        if key.code == KeyCode::Esc {
            self.focus = self.active_panel_focus();
            return Ok(());
        }
        if let Some(path) = self.sidebar.handle_key(key)? {
            match self.navigate_to(path) {
                Ok(()) => self.focus = self.active_panel_focus(),
                Err(e) => self.set_status(e.to_string()),
            }
        }
        Ok(())
    }

    /// Handle a mouse event: click focuses and selects, double click opens,
    /// the wheel scrolls and the sidebar border can be dragged
    pub fn handle_mouse_event(&mut self, mouse: MouseEvent) -> Result<()> {
        let result = self.dispatch_mouse_event(mouse);
        self.sync_terminals();
        result
    }

    fn dispatch_mouse_event(&mut self, mouse: MouseEvent) -> Result<()> {
        use crossterm::event::{MouseButton, MouseEventKind};
        debug!("Mouse event: {:?}", mouse);
        let (x, y) = (mouse.column, mouse.row);

        // With a modal open only the wheel inside the help does something
        if self.dialog.is_some() || self.help.is_some() {
            self.sidebar_drag = None;
            let inside = self
                .modal_area
                .is_some_and(|a| a.contains(Position::new(x, y)));
            if let (true, Some(help)) = (inside, self.help.as_mut()) {
                match mouse.kind {
                    MouseEventKind::ScrollUp => help.scroll_by(-WHEEL_STEP),
                    MouseEventKind::ScrollDown => help.scroll_by(WHEEL_STEP),
                    _ => {}
                }
            }
            return Ok(());
        }

        let layout = calculate_layout(self, self.size);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => self.handle_click(&layout, x, y),
            MouseEventKind::Drag(MouseButton::Left) => {
                // Put the border under the pointer (keeping where it was grabbed)
                if let Some(grab) = self.sidebar_drag {
                    self.set_sidebar_width(x as i32 + grab + 1 - layout.main_area.x as i32);
                }
            }
            MouseEventKind::Up(MouseButton::Left) => self.sidebar_drag = None,
            MouseEventKind::ScrollUp => self.handle_wheel(&layout, x, y, -WHEEL_STEP),
            MouseEventKind::ScrollDown => self.handle_wheel(&layout, x, y, WHEEL_STEP),
            _ => {}
        }
        Ok(())
    }

    /// Panel (0 = left, 1 = right) drawn at (`x`, `y`), with its area
    fn panel_at(&self, layout: &LayoutResult, x: u16, y: u16) -> Option<(usize, Rect)> {
        let position = Position::new(x, y);
        if layout.left_panel.contains(position) {
            return Some((0, layout.left_panel));
        }
        layout
            .right_panel
            .filter(|r| r.contains(position))
            .map(|r| (1, r))
    }

    /// Mutable panel by index
    fn panel_mut(&mut self, index: usize) -> Option<&mut Panel> {
        if index == 0 {
            Some(&mut self.left_panel)
        } else {
            self.right_panel.as_mut()
        }
    }

    /// Stop editing the path bar, if it was being edited
    fn leave_path_bar(&mut self) {
        if self.focus == FocusArea::PathBar {
            self.active_panel_mut().active_tab_mut().path_input = None;
            self.focus = self.active_panel_focus();
        }
    }

    fn handle_click(&mut self, layout: &LayoutResult, x: u16, y: u16) {
        let position = Position::new(x, y);

        if let Some(sidebar) = layout.sidebar {
            // The sidebar's right border, or the panel border next to it, starts a resize
            let border = sidebar.right() - 1;
            if (x == border || x == border + 1) && y >= sidebar.y && y < sidebar.bottom() {
                self.sidebar_drag = Some(border as i32 - x as i32);
                return;
            }
            if sidebar.contains(position) {
                self.leave_path_bar();
                self.focus = FocusArea::Sidebar;
                if let Some(path) = self.sidebar.click(sidebar, x, y)
                    && let Err(e) = self.navigate_to(path)
                {
                    self.set_status(e.to_string());
                }
                return;
            }
        }

        let Some((index, area)) = self.panel_at(layout, x, y) else {
            return;
        };
        self.leave_path_bar();
        self.focus_panel(index);
        let opts = panel_render_options(self, index);
        let Some(panel) = self.panel_mut(index) else {
            return;
        };
        let areas = panel_areas(panel, area, opts);

        if areas.terminal.contains(position) {
            self.focus = FocusArea::Terminal;
            return;
        }

        if areas.tab_bar.contains(position) {
            if let Some(tab) = tab_at(
                panel.tabs.iter().map(|t| t.title.as_str()),
                x - areas.tab_bar.x,
            ) {
                panel.active_tab_index = tab;
            }
            return;
        }

        if areas.list.contains(position) {
            let tab = panel.active_tab_mut();
            let row = match tab.click_target(x, y) {
                Some(ClickTarget::Entry(row)) => row,
                Some(ClickTarget::Folder(dir)) => {
                    let result = tab.navigate_to(dir);
                    self.last_click = None;
                    if let Err(e) = result {
                        self.set_status(e.to_string());
                    }
                    return;
                }
                Some(ClickTarget::OpenSelected) => {
                    let result = tab.open_selected();
                    self.last_click = None;
                    if let Err(e) = result {
                        self.set_status(e.to_string());
                    }
                    return;
                }
                None => return,
            };
            tab.select_index(row);
            let now = std::time::Instant::now();
            let double = self.last_click.is_some_and(|(at, p, r)| {
                (p, r) == (index, row) && now.duration_since(at) <= DOUBLE_CLICK_TIME
            });
            if double {
                self.last_click = None;
                if let Err(e) = self.active_panel_mut().active_tab_mut().open_selected() {
                    self.set_status(e.to_string());
                }
            } else {
                self.last_click = Some((now, index, row));
            }
        }
    }

    /// Wheel over the sidebar or a panel moves its cursor without changing focus
    fn handle_wheel(&mut self, layout: &LayoutResult, x: u16, y: u16, delta: isize) {
        if layout
            .sidebar
            .is_some_and(|s| s.contains(Position::new(x, y)))
        {
            self.sidebar.move_selection(delta);
        } else if let Some((index, _)) = self.panel_at(layout, x, y)
            && let Some(panel) = self.panel_mut(index)
        {
            panel.active_tab_mut().move_selection(delta);
        }
    }

    /// Set view mode for active panel
    pub fn set_view_mode(&mut self, mode: ViewMode) -> Result<()> {
        self.active_panel_mut().set_view_mode(mode)?;
        Ok(())
    }

    /// Re-read the active panel's directory
    pub fn refresh_active_panel(&mut self) -> Result<()> {
        let show_hidden = self.show_hidden;
        self.active_panel_mut()
            .active_tab_mut()
            .refresh(show_hidden)
    }

    /// Navigate to a path in the active panel
    pub fn navigate_to(&mut self, path: PathBuf) -> Result<()> {
        self.active_panel_mut().navigate_to(path)?;
        self.sync_terminals();
        Ok(())
    }

    /// Go up one directory level
    pub fn go_up(&mut self) -> Result<()> {
        self.active_panel_mut().go_up()?;
        self.sync_terminals();
        Ok(())
    }

    /// Go back in history
    pub fn go_back(&mut self) -> Result<()> {
        self.active_panel_mut().go_back()?;
        self.sync_terminals();
        Ok(())
    }

    /// Go forward in history
    pub fn go_forward(&mut self) -> Result<()> {
        self.active_panel_mut().go_forward()?;
        self.sync_terminals();
        Ok(())
    }

    /// Set status message
    pub fn set_status(&mut self, message: String) {
        self.set_status_for(message, STATUS_DURATION);
    }

    /// Set a status message that stays visible for `duration`
    pub fn set_status_for(&mut self, message: String, duration: std::time::Duration) {
        self.status_message = Some(message);
        self.status_timestamp = Some(std::time::Instant::now());
        self.status_duration = duration;
    }

    /// Clear status message once it has expired
    pub fn update_status(&mut self) {
        if let Some(ts) = self.status_timestamp
            && ts.elapsed() > self.status_duration
        {
            self.status_message = None;
            self.status_timestamp = None;
        }
    }

    /// Synchronize both shells, including terminals in hidden panels.
    fn sync_terminals(&mut self) {
        let config = self.config.terminal.clone();
        for index in 0..2 {
            let Some(panel) = self.panel_mut(index) else {
                continue;
            };
            match panel.sync_terminal(&config) {
                Ok(Some(path)) => self.set_status(format!(
                    "No se pudo sincronizar la terminal con {}",
                    display_path(&path)
                )),
                Ok(None) => {}
                Err(e) => self.set_status(format!("Error de sincronización de terminal: {e}")),
            }
        }
    }

    /// Handle application update (called each frame)
    pub fn update(&mut self) -> Result<()> {
        self.reload_config_if_changed();
        self.poll_delete_size();
        self.poll_operations();
        self.update_status();
        for index in 0..2 {
            let Some(panel) = self.panel_mut(index) else {
                continue;
            };
            if panel
                .terminal
                .as_mut()
                .is_some_and(EmbeddedTerminal::has_exited)
            {
                panel.terminal = None;
                panel.terminal_visible = false;
                panel.shell_cwd = None;
                panel.terminal_panel_cwd = None;
                panel.terminal_desynced = false;
                panel.pending_shell_cd = None;
                panel.failed_shell_cd = None;
                if self.active_panel_index == index && self.focus == FocusArea::Terminal {
                    self.focus = self.active_panel_focus();
                }
                self.set_status("La terminal terminó".to_string());
            }
        }
        for index in 0..2 {
            if let Some(panel) = self.panel_mut(index) {
                panel.tabs.iter_mut().for_each(TabPage::poll_search);
            }
        }
        self.sync_terminals();
        // Update active panel
        self.active_panel_mut().update()?;
        Ok(())
    }

    /// Render the application
    pub fn render(&mut self, frame: &mut ratatui::Frame) {
        use crate::layout::render_layout;
        // Mouse coordinates are mapped with the size actually drawn
        self.size = frame.area();
        render_layout(self, frame);
    }
}

/// "«nombre»" for one path, "N elementos" for several
pub(crate) fn describe_targets(paths: &[PathBuf]) -> String {
    match paths {
        [one] => format!(
            "«{}»",
            one.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default()
        ),
        _ => count_label(paths.len()),
    }
}

/// Path with `$HOME` shortened to `~`
fn display_path(path: &std::path::Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

/// Panel state containing tabs and current view
pub struct Panel {
    /// Tabs in this panel
    pub tabs: Vec<TabPage>,
    /// Index of currently active tab
    pub active_tab_index: usize,
    /// View mode for this panel
    pub view_mode: ViewMode,
    /// Sort criteria
    pub sort_by: SortBy,
    /// Sort order
    pub sort_order: SortOrder,
    /// Whether terminal is visible in this panel
    pub terminal_visible: bool,
    /// One shell shared by all tabs of this panel
    pub terminal: Option<EmbeddedTerminal>,
    /// Last known shell directory, including injected changes.
    pub shell_cwd: Option<PathBuf>,
    /// A panel change is waiting for the shell to regain the foreground.
    pub terminal_desynced: bool,
    terminal_panel_cwd: Option<PathBuf>,
    /// Wait for the injected cd's prompt before sending another cd.
    pending_shell_cd: Option<PathBuf>,
    /// Do not retry a failed target until the panel changes directory.
    failed_shell_cd: Option<PathBuf>,
    /// Terminal height ratio
    pub terminal_height_ratio: f32,
}

impl Panel {
    /// Create a new panel with an initial tab at the given path
    pub fn new(initial_path: PathBuf, view_mode: ViewMode) -> Result<Self> {
        let mut tab = TabPage::new(initial_path);
        tab.view_mode = view_mode;
        Ok(Self {
            tabs: vec![tab],
            active_tab_index: 0,
            view_mode,
            sort_by: SortBy::Name,
            sort_order: SortOrder::Ascending,
            terminal_visible: false,
            terminal: None,
            shell_cwd: None,
            terminal_desynced: false,
            terminal_panel_cwd: None,
            pending_shell_cd: None,
            failed_shell_cd: None,
            terminal_height_ratio: 0.3,
        })
    }

    fn sync_terminal(&mut self, config: &TerminalConfig) -> Result<Option<PathBuf>> {
        if self.terminal.is_none() {
            return Ok(None);
        }
        let panel_changed =
            self.terminal_panel_cwd.as_ref() != Some(&self.active_tab().current_path);
        if panel_changed {
            self.failed_shell_cd = None;
        }
        let mut failure = None;
        while let Some(reported) = self
            .terminal
            .as_ref()
            .and_then(EmbeddedTerminal::take_reported_cwd)
        {
            // Every prompt completes the attempt, even when cd left the shell in its old directory.
            let pending = self.pending_shell_cd.take();
            let awaiting_cd = pending.is_some();
            if let Some(expected) = pending
                && expected != reported
            {
                self.failed_shell_cd = Some(expected.clone());
                self.terminal_desynced = true;
                failure = Some(expected);
            }
            self.shell_cwd = Some(reported.clone());
            // A pending panel navigation wins over the old prompt after a foreground job.
            if config.sync_terminal_to_panel
                && !panel_changed
                && !self.terminal_desynced
                && !awaiting_cd
                && reported.is_dir()
                && reported != self.active_tab().current_path
            {
                let path = reported.canonicalize().unwrap_or(reported);
                self.shell_cwd = Some(path.clone());
                self.navigate_to(path)?;
            }
        }
        let target = self.active_tab().current_path.clone();
        self.terminal_panel_cwd = Some(target.clone());
        self.terminal_desynced =
            config.sync_panel_to_terminal && self.shell_cwd.as_ref() != Some(&target);
        if self.failed_shell_cd.as_ref() != Some(&target) {
            self.failed_shell_cd = None;
        }
        if self.terminal_desynced
            && self.pending_shell_cd.is_none()
            && self.failed_shell_cd.is_none()
        {
            let terminal = self.terminal.as_mut().unwrap();
            if terminal.shell_in_foreground() {
                terminal.sync_cd(&target)?;
                if terminal.reports_cwd() {
                    self.pending_shell_cd = Some(target.clone());
                }
                self.shell_cwd = Some(target);
                self.terminal_desynced = false;
            }
        }
        Ok(failure)
    }

    /// Get the active tab
    pub fn active_tab(&self) -> &TabPage {
        &self.tabs[self.active_tab_index]
    }

    /// Get mutable reference to the active tab
    pub fn active_tab_mut(&mut self) -> &mut TabPage {
        &mut self.tabs[self.active_tab_index]
    }

    /// Open a new tab at the current tab's directory
    pub fn new_tab(&mut self, show_hidden: bool) {
        let current_path = self.active_tab().current_path.clone();
        let mut tab = TabPage::new(current_path);
        tab.view_mode = self.active_tab().view_mode;
        if show_hidden {
            let _ = tab.refresh(true);
        }
        self.tabs.push(tab);
        self.active_tab_index = self.tabs.len() - 1;
    }

    /// Close the current tab
    pub fn close_current_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.tabs.remove(self.active_tab_index);
            if self.active_tab_index >= self.tabs.len() {
                self.active_tab_index = self.tabs.len() - 1;
            }
        }
    }

    /// Switch to next tab
    pub fn next_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.active_tab_index = (self.active_tab_index + 1) % self.tabs.len();
        }
    }

    /// Switch to previous tab
    pub fn prev_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.active_tab_index = if self.active_tab_index == 0 {
                self.tabs.len() - 1
            } else {
                self.active_tab_index - 1
            };
        }
    }

    /// Set view mode
    pub fn set_view_mode(&mut self, mode: ViewMode) -> Result<()> {
        self.view_mode = mode;
        self.active_tab_mut().set_view_mode(mode)?;
        Ok(())
    }

    /// Navigate to a path
    pub fn navigate_to(&mut self, path: PathBuf) -> Result<()> {
        self.active_tab_mut().navigate_to(path)
    }

    /// Go up one directory
    pub fn go_up(&mut self) -> Result<()> {
        self.active_tab_mut().go_up()
    }

    /// Go back in history
    pub fn go_back(&mut self) -> Result<()> {
        self.active_tab_mut().go_back()
    }

    /// Go forward in history
    pub fn go_forward(&mut self) -> Result<()> {
        self.active_tab_mut().go_forward()
    }

    /// Re-read every tab with the given hidden-file setting
    pub fn refresh(&mut self, show_hidden: bool) -> Result<()> {
        for tab in &mut self.tabs {
            let _ = tab.refresh(show_hidden);
        }
        Ok(())
    }

    /// Update panel state
    pub fn update(&mut self) -> Result<()> {
        self.active_tab_mut().update()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};
    use tlacuache_tui_core::config::{KeySpec, KeysConfig};

    fn app_with(keys: &[(&str, &str)]) -> (App, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::create_dir(dir.path().join("sub/carpeta")).unwrap();
        std::fs::write(dir.path().join("sub/nota.txt"), "").unwrap();
        std::fs::write(dir.path().join("a b.txt"), "").unwrap();
        let keys = KeysConfig {
            bindings: keys
                .iter()
                .map(|(a, k)| (a.to_string(), KeySpec::One(k.to_string())))
                .collect(),
        };
        let (keymap, warnings) = KeyMap::from_config(&keys);
        assert!(warnings.is_empty(), "{:?}", warnings);
        let (tx, _rx) = mpsc::unbounded_channel();
        let app = App::new(Config::default(), keymap, Some(dir.path().join("sub")), tx).unwrap();
        (app, dir)
    }

    fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
        app.handle_key_event(KeyEvent::new(code, modifiers))
            .unwrap();
    }

    /// Draw on a 100×30 screen: sidebar columns 0..22, left panel 22..61
    /// (first file row y = 4), right panel 61..100
    fn draw(app: &mut App) {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
    }

    #[test]
    fn render_uses_theme_colors() {
        use crate::ui::theme::color;
        let (mut app, _dir) = app_with(&[]);
        let (theme, warning) = tlacuache_tui_core::theme::Theme::load_from("claro", None);
        assert_eq!(warning, None);
        app.theme = theme;
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        let theme = &app.theme;
        // Focused left panel border, base background and no leftover fixed colors
        assert!(
            buffer
                .content
                .iter()
                .any(|c| c.symbol() == "┌" && c.fg == color(theme.border_focus()))
        );
        assert_eq!(buffer[(50, 20)].bg, color(theme.background));
        assert!(buffer.content.iter().all(|c| c.fg != ratatui::style::Color::Cyan && c.bg != ratatui::style::Color::Cyan));
    }

    fn mouse(app: &mut App, kind: crossterm::event::MouseEventKind, column: u16, row: u16) {
        let event = MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        app.handle_mouse_event(event).unwrap();
    }

    fn click(app: &mut App, column: u16, row: u16) {
        use crossterm::event::{MouseButton, MouseEventKind};
        mouse(app, MouseEventKind::Down(MouseButton::Left), column, row);
        mouse(app, MouseEventKind::Up(MouseButton::Left), column, row);
    }

    fn filter(app: &App) -> &str {
        &app.active_panel().active_tab().filter_query
    }

    fn wait_for_app(app: &mut App, mut condition: impl FnMut(&App) -> bool) {
        let start = std::time::Instant::now();
        loop {
            app.update().unwrap();
            if condition(app) {
                break;
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "Terminal sync timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn start_sync_terminal(panel: &mut Panel, home: &std::path::Path) {
        std::fs::write(
            home.join(".bashrc"),
            "PS1='test> '\nPROMPT_COMMAND='printf x >> \"$HOME/prompts\"'\n",
        )
        .unwrap();
        let cwd = panel.active_tab().current_path.clone();
        let mut command = portable_pty::CommandBuilder::new("bash");
        command.env("HOME", home);
        let terminal = EmbeddedTerminal::spawn_command(&cwd, command, 10, 200).unwrap();
        let start = std::time::Instant::now();
        while terminal.take_reported_cwd().as_ref() != Some(&cwd) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "Shell startup timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panel.shell_cwd = Some(cwd.clone());
        panel.terminal_panel_cwd = Some(cwd);
        panel.terminal = Some(terminal);
        panel.terminal_visible = true;
    }

    fn assert_shell_directory(app: &mut App, expected: &std::path::Path) {
        let marker = expected.join("sync-marker");
        let _ = std::fs::remove_file(&marker);
        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(b"printf ok > sync-marker\r")
            .unwrap();
        wait_for_app(app, |_| {
            std::fs::read_to_string(&marker).ok().as_deref() == Some("ok")
        });
    }

    #[test]
    fn panel_navigation_and_tab_changes_sync_shell_and_clear_prompt_input() {
        let (mut app, dir) = app_with(&[]);
        let home = tempfile::tempdir().unwrap();
        start_sync_terminal(&mut app.left_panel, home.path());
        app.focus = FocusArea::LeftPanel;
        // A partially typed command must be discarded before injecting the cd.
        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(b"touch stray")
            .unwrap();
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            app.left_panel.active_tab().current_path,
            dir.path().join("sub/carpeta")
        );
        assert_shell_directory(&mut app, &dir.path().join("sub/carpeta"));
        assert!(!dir.path().join("sub/stray").exists());

        let difficult = dir.path().join("-México's $carpeta;100%");
        std::fs::create_dir(&difficult).unwrap();
        app.navigate_to(difficult.clone()).unwrap();
        assert_shell_directory(&mut app, &difficult);
        app.go_up().unwrap();
        assert_shell_directory(&mut app, dir.path());
        app.go_back().unwrap();
        assert_shell_directory(&mut app, &difficult);
        app.go_forward().unwrap();
        assert_shell_directory(&mut app, dir.path());

        app.run_action(Action::NewTab).unwrap();
        app.navigate_to(dir.path().join("sub/carpeta")).unwrap();
        assert_shell_directory(&mut app, &dir.path().join("sub/carpeta"));
        app.run_action(Action::PrevTab).unwrap();
        assert_shell_directory(&mut app, dir.path());
        app.run_action(Action::NextTab).unwrap();
        assert_shell_directory(&mut app, &dir.path().join("sub/carpeta"));
        app.run_action(Action::CloseTab).unwrap();
        assert_shell_directory(&mut app, dir.path());

        app.run_action(Action::FocusPathBar).unwrap();
        app.left_panel.active_tab_mut().path_input = Some(difficult.to_string_lossy().into_owned());
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_shell_directory(&mut app, &difficult);
        press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
        assert_shell_directory(&mut app, dir.path());
    }

    #[test]
    fn foreground_job_defers_cd_and_displays_yellow_indicator_until_it_finishes() {
        let (mut app, dir) = app_with(&[]);
        let home = tempfile::tempdir().unwrap();
        start_sync_terminal(&mut app.left_panel, home.path());
        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(b"sleep 2\r")
            .unwrap();
        wait_for_app(&mut app, |app| {
            !app.left_panel
                .terminal
                .as_ref()
                .unwrap()
                .shell_in_foreground()
        });
        let target = dir.path().join("sub/carpeta");
        app.navigate_to(target.clone()).unwrap();
        assert!(app.left_panel.terminal_desynced);
        assert_eq!(
            app.left_panel.shell_cwd.as_ref(),
            Some(&dir.path().join("sub"))
        );
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(buffer.content.iter().any(|cell| cell.symbol() == "↺"
            && cell.fg == crate::ui::theme::color(app.theme.colors.warning)));
        // Repeated updates must leave the cd pending while sleep owns the foreground.
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(200) {
            app.update().unwrap();
            assert!(app.left_panel.terminal_desynced);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        wait_for_app(&mut app, |app| !app.left_panel.terminal_desynced);
        assert_eq!(app.left_panel.active_tab().current_path, target);
        assert_shell_directory(&mut app, &target);
        assert!(!app.left_panel.terminal_desynced);
    }

    #[test]
    fn osc7_navigates_only_active_tab_with_history_and_without_cd_feedback() {
        let (mut app, dir) = app_with(&[]);
        let home = tempfile::tempdir().unwrap();
        start_sync_terminal(&mut app.left_panel, home.path());
        app.left_panel.new_tab(false);
        let target = dir.path().join("sub/carpeta");
        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(
                format!(
                    "cd -- {}\r",
                    tlacuache_tui_core::shell::Shell::Posix.quote_path(&target)
                )
                .as_bytes(),
            )
            .unwrap();
        wait_for_app(&mut app, |app| {
            app.left_panel.active_tab().current_path == target
        });
        assert_eq!(app.left_panel.tabs[0].current_path, dir.path().join("sub"));
        assert_eq!(app.left_panel.active_tab().history.entries().len(), 2);
        assert_eq!(app.left_panel.shell_cwd.as_ref(), Some(&target));
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(200) {
            app.update().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            std::fs::read_to_string(home.path().join("prompts")).unwrap(),
            "xx"
        );
        app.go_back().unwrap();
        assert_shell_directory(&mut app, &dir.path().join("sub"));
    }

    #[test]
    fn shell_can_return_to_previous_directory_before_app_reads_injected_cd_prompt() {
        let (mut app, dir) = app_with(&[]);
        let home = tempfile::tempdir().unwrap();
        start_sync_terminal(&mut app.left_panel, home.path());
        let original = dir.path().join("sub");
        app.navigate_to(original.join("carpeta")).unwrap();
        // Both the injected cd and a subsequent user cd can complete between frames.
        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(
                format!(
                    "cd -- {}; printf done > {}\r",
                    tlacuache_tui_core::shell::Shell::Posix.quote_path(&original),
                    tlacuache_tui_core::shell::Shell::Posix
                        .quote_path(home.path().join("completed"))
                )
                .as_bytes(),
            )
            .unwrap();
        let start = std::time::Instant::now();
        while !home.path().join("completed").exists() {
            assert!(start.elapsed() < std::time::Duration::from_secs(5));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        wait_for_app(&mut app, |app| {
            app.left_panel.active_tab().current_path == original
        });
        assert_eq!(app.left_panel.shell_cwd.as_ref(), Some(&original));
    }

    #[test]
    fn failed_cd_does_not_retry_until_panel_changes_directory() {
        use std::os::unix::fs::PermissionsExt;

        struct RestorePermissions {
            path: PathBuf,
            permissions: std::fs::Permissions,
        }
        impl Drop for RestorePermissions {
            fn drop(&mut self) {
                std::fs::set_permissions(&self.path, self.permissions.clone()).unwrap();
            }
        }

        let (mut app, dir) = app_with(&[]);
        let home = tempfile::tempdir().unwrap();
        start_sync_terminal(&mut app.left_panel, home.path());
        let original = dir.path().join("sub");
        let denied = dir.path().join("sin permisos");
        std::fs::create_dir(&denied).unwrap();
        let restore = RestorePermissions {
            path: denied.clone(),
            permissions: std::fs::metadata(&denied).unwrap().permissions(),
        };
        std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o000)).unwrap();
        // As root (CI containers) permissions don't stop the cd: nothing to test
        if std::fs::read_dir(&denied).is_ok() {
            return;
        }
        app.navigate_to(denied.clone()).unwrap();
        wait_for_app(&mut app, |app| {
            app.left_panel.pending_shell_cd.is_none()
                && app.left_panel.shell_cwd.as_ref() == Some(&original)
        });
        assert_eq!(app.left_panel.active_tab().current_path, denied);
        assert!(app.left_panel.terminal_desynced);
        assert_eq!(app.left_panel.failed_shell_cd.as_ref(), Some(&denied));
        let message = format!(
            "No se pudo sincronizar la terminal con {}",
            display_path(&denied)
        );
        assert_eq!(app.status_message.as_ref(), Some(&message));
        // The initial prompt and the failed cd produce exactly two prompt executions.
        assert_eq!(
            std::fs::read_to_string(home.path().join("prompts")).unwrap(),
            "xx"
        );
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(200) {
            app.update().unwrap();
            assert!(app.left_panel.pending_shell_cd.is_none());
            assert!(app.left_panel.terminal_desynced);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            std::fs::read_to_string(home.path().join("prompts")).unwrap(),
            "xx"
        );

        let valid = original.join("carpeta");
        app.navigate_to(valid.clone()).unwrap();
        wait_for_app(&mut app, |app| {
            app.left_panel.pending_shell_cd.is_none()
                && app.left_panel.shell_cwd.as_ref() == Some(&valid)
        });
        assert!(!app.left_panel.terminal_desynced);
        assert!(app.left_panel.failed_shell_cd.is_none());
        assert_shell_directory(&mut app, &valid);

        // Leaving the failed target also allows a later visit after its permissions are fixed.
        drop(restore);
        app.navigate_to(denied.clone()).unwrap();
        wait_for_app(&mut app, |app| {
            app.left_panel.pending_shell_cd.is_none()
                && app.left_panel.shell_cwd.as_ref() == Some(&denied)
        });
        assert_shell_directory(&mut app, &denied);
    }

    #[test]
    fn sync_directions_can_be_disabled_independently() {
        let (mut app, dir) = app_with(&[]);
        let home = tempfile::tempdir().unwrap();
        start_sync_terminal(&mut app.left_panel, home.path());
        app.config.terminal.sync_panel_to_terminal = false;
        app.navigate_to(dir.path().join("sub/carpeta")).unwrap();
        assert!(!app.left_panel.terminal_desynced);
        assert_shell_directory(&mut app, &dir.path().join("sub"));

        app.config.terminal.sync_terminal_to_panel = false;
        app.navigate_to(dir.path().join("sub/carpeta")).unwrap();
        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(
                format!(
                    "cd -- {}\r",
                    tlacuache_tui_core::shell::Shell::Posix.quote_path(dir.path())
                )
                .as_bytes(),
            )
            .unwrap();
        wait_for_app(&mut app, |app| {
            app.left_panel.shell_cwd.as_deref() == Some(dir.path())
        });
        assert_eq!(
            app.left_panel.active_tab().current_path,
            dir.path().join("sub/carpeta")
        );
        app.config.terminal.sync_panel_to_terminal = true;
        app.update().unwrap();
        assert_shell_directory(&mut app, &dir.path().join("sub/carpeta"));
    }

    #[test]
    fn hidden_terminals_on_both_panels_continue_syncing() {
        let (mut app, dir) = app_with(&[]);
        let left_home = tempfile::tempdir().unwrap();
        let right_home = tempfile::tempdir().unwrap();
        start_sync_terminal(&mut app.left_panel, left_home.path());
        start_sync_terminal(app.right_panel.as_mut().unwrap(), right_home.path());
        app.left_panel.terminal_visible = false;
        app.dual_pane = false;
        let target = dir.path().join("sub/carpeta");
        app.right_panel
            .as_mut()
            .unwrap()
            .terminal
            .as_mut()
            .unwrap()
            .write(
                format!(
                    "cd -- {}\r",
                    tlacuache_tui_core::shell::Shell::Posix.quote_path(&target)
                )
                .as_bytes(),
            )
            .unwrap();
        wait_for_app(&mut app, |app| {
            app.right_panel.as_ref().unwrap().active_tab().current_path == target
        });
        assert_eq!(
            app.left_panel.active_tab().current_path,
            dir.path().join("sub")
        );
        app.navigate_to(dir.path().to_path_buf()).unwrap();
        assert_shell_directory(&mut app, dir.path());
    }

    #[test]
    fn terminal_visibility_and_focus_follow_f4_and_leave_terminal() {
        let (mut app, dir) = app_with(&[]);
        app.config.terminal.shell = "/bin/sh".to_string();
        draw(&mut app);
        assert!(app.left_panel.terminal.is_none());
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        assert!(app.left_panel.terminal_visible);
        assert!(app.left_panel.terminal.is_some());
        assert_eq!(app.focus, FocusArea::Terminal);
        press(
            &mut app,
            KeyCode::BackTab,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        );
        assert_eq!(app.focus, FocusArea::LeftPanel);
        assert!(app.left_panel.terminal_visible);
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        assert_eq!(app.focus, FocusArea::Terminal);
        assert!(app.left_panel.terminal_visible);
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        assert_eq!(app.focus, FocusArea::LeftPanel);
        assert!(!app.left_panel.terminal_visible);
        assert!(app.left_panel.terminal.is_some());

        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(b"KEEP=retained; printf ready > ready\n")
            .unwrap();
        wait_for_app(&mut app, |_| dir.path().join("sub/ready").exists());
        app.left_panel.new_tab(false);
        app.navigate_to(dir.path().join("sub/carpeta")).unwrap();
        wait_for_app(&mut app, |app| !app.left_panel.terminal_desynced);
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        app.handle_paste("printf '%s' \"$KEEP\" > retained\n");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        let marker = dir.path().join("sub/carpeta/retained");
        let start = std::time::Instant::now();
        while std::fs::read_to_string(&marker).ok().as_deref() != Some("retained") {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "Shell persistence timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!dir.path().join("sub/retained").exists());
    }

    #[test]
    fn terminal_keys_bypass_app_actions_and_mouse_can_restore_focus() {
        let (mut app, _dir) = app_with(&[]);
        app.config.terminal.shell = "/bin/sh".to_string();
        draw(&mut app);
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        for (code, modifiers) in [
            (KeyCode::Tab, KeyModifiers::NONE),
            (KeyCode::Char('q'), KeyModifiers::CONTROL),
            (KeyCode::Char('t'), KeyModifiers::CONTROL),
            (KeyCode::F(1), KeyModifiers::NONE),
            (KeyCode::F(3), KeyModifiers::NONE),
            (KeyCode::Char('x'), KeyModifiers::NONE),
        ] {
            press(&mut app, code, modifiers);
        }
        assert!(!app.should_quit);
        assert!(app.help.is_none());
        assert_eq!(app.left_panel.tabs.len(), 1);
        assert_eq!(app.active_panel_index, 0);
        assert_eq!(filter(&app), "");
        assert_eq!(app.focus, FocusArea::Terminal);
        press(&mut app, KeyCode::Char('r'), KeyModifiers::ALT);
        assert_eq!(app.focus, FocusArea::RightPanel);
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        assert!(app.right_panel.as_ref().unwrap().terminal_visible);
        assert!(app.left_panel.terminal_visible);
        assert_eq!(app.focus, FocusArea::Terminal);
        press(&mut app, KeyCode::Char('d'), KeyModifiers::ALT);
        assert_eq!(app.focus, FocusArea::Sidebar);
        let layout = calculate_layout(&app, app.size);
        let areas = panel_areas(
            &app.left_panel,
            layout.left_panel,
            panel_render_options(&app, 0),
        );
        click(&mut app, areas.terminal.x + 1, areas.terminal.y + 1);
        assert_eq!(app.active_panel_index, 0);
        assert_eq!(app.focus, FocusArea::Terminal);
        press(&mut app, KeyCode::Char('l'), KeyModifiers::ALT);
        assert_eq!(app.focus, FocusArea::LeftPanel);
    }

    #[test]
    fn terminal_exit_is_discarded_and_f4_restarts_in_current_directory() {
        let (mut app, dir) = app_with(&[]);
        app.config.terminal.shell = "/bin/sh".to_string();
        draw(&mut app);
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(b"exit\n")
            .unwrap();
        let start = std::time::Instant::now();
        while app.left_panel.terminal.is_some() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "Shell exit timed out"
            );
            app.update().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!app.left_panel.terminal_visible);
        assert_eq!(app.focus, FocusArea::LeftPanel);
        assert_eq!(app.status_message.as_deref(), Some("La terminal terminó"));
        app.navigate_to(dir.path().join("sub/carpeta")).unwrap();
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        // A relative redirection verifies the replacement shell's working directory.
        app.handle_paste("printf restarted > marker\n");
        let marker = dir.path().join("sub/carpeta/marker");
        let start = std::time::Instant::now();
        while !marker.exists() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "Paste timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn terminal_spawn_failure_leaves_the_panel_usable() {
        let (mut app, dir) = app_with(&[]);
        app.config.terminal.shell = dir
            .path()
            .join("missing-shell")
            .to_string_lossy()
            .into_owned();
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        assert!(!app.left_panel.terminal_visible);
        assert!(app.left_panel.terminal.is_none());
        assert_eq!(app.focus, FocusArea::LeftPanel);
        assert!(
            app.status_message
                .as_ref()
                .unwrap()
                .starts_with("No se pudo abrir la terminal:")
        );
    }

    #[test]
    fn terminal_focus_shortcuts_can_be_remapped() {
        let (mut app, _dir) = app_with(&[
            ("toggle_terminal", "Ctrl+F4"),
            ("leave_terminal", "Ctrl+F5"),
        ]);
        app.config.terminal.shell = "/bin/sh".to_string();
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        assert!(app.left_panel.terminal.is_none());
        press(&mut app, KeyCode::F(4), KeyModifiers::CONTROL);
        assert_eq!(app.focus, FocusArea::Terminal);
        press(&mut app, KeyCode::F(5), KeyModifiers::CONTROL);
        assert_eq!(app.focus, FocusArea::LeftPanel);
        assert!(app.left_panel.terminal_visible);
    }

    #[test]
    fn an_inactive_shell_exit_preserves_the_focused_terminal() {
        let (mut app, _dir) = app_with(&[]);
        app.config.terminal.shell = "/bin/sh".to_string();
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        app.left_panel
            .terminal
            .as_mut()
            .unwrap()
            .write(b"exit\n")
            .unwrap();
        press(&mut app, KeyCode::Char('r'), KeyModifiers::ALT);
        press(&mut app, KeyCode::F(4), KeyModifiers::NONE);
        let start = std::time::Instant::now();
        while app.left_panel.terminal.is_some() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "Shell exit timed out"
            );
            app.update().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(app.active_panel_index, 1);
        assert_eq!(app.focus, FocusArea::Terminal);
        assert!(app.right_panel.as_ref().unwrap().terminal.is_some());
        assert!(app.right_panel.as_ref().unwrap().terminal_visible);
        // Very small windows must not panic while dividing space for a visible terminal.
        for (width, height) in [(0, 0), (1, 1), (10, 5)] {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| app.render(frame)).unwrap();
        }
    }

    #[test]
    fn delete_shortcut_always_confirms_and_refreshes() {
        for confirm_trash in [false, true] {
            let (mut app, dir) = app_with(&[]);
            app.config.general.confirm_trash = confirm_trash;
            let path = dir.path().join("sub/nota.txt");
            std::fs::write(&path, "abc").unwrap();
            app.active_panel_mut()
                .active_tab_mut()
                .select_name("nota.txt");
            for code in [KeyCode::Enter, KeyCode::Esc, KeyCode::Char('n')] {
                press(&mut app, KeyCode::Delete, KeyModifiers::SHIFT);
                assert!(matches!(
                    app.dialog,
                    Some(Dialog::Delete { total: None, .. })
                ));
                assert!(!app.ops.is_busy());
                press(&mut app, code, KeyModifiers::NONE);
                assert!(app.dialog.is_none());
                assert!(path.exists());
            }
            press(&mut app, KeyCode::Delete, KeyModifiers::SHIFT);
            wait_for_app(&mut app, |app| {
                matches!(
                    app.dialog,
                    Some(Dialog::Delete {
                        total: Some((3, 1)),
                        ..
                    })
                )
            });
            press(&mut app, KeyCode::Char('s'), KeyModifiers::NONE);
            wait_for_app(&mut app, |app| !app.ops.is_busy());
            assert!(!path.exists());
            assert!(
                !app.active_panel()
                    .active_tab()
                    .operation_targets()
                    .contains(&path)
            );
            assert_eq!(app.status_message.as_deref(), Some("Borrados: 1 elemento"));
        }
    }

    #[test]
    fn f2_with_several_marks_opens_bulk_rename_and_applies() {
        let (mut app, dir) = app_with(&[]);
        std::fs::write(dir.path().join("sub/otra.txt"), "").unwrap();
        app.refresh_all();
        let type_text = |app: &mut App, text: &str| {
            for c in text.chars() {
                press(app, KeyCode::Char(c), KeyModifiers::NONE);
            }
        };
        // One mark: simple rename
        let tab = app.active_panel_mut().active_tab_mut();
        tab.select_name("nota.txt");
        tab.toggle_mark();
        press(&mut app, KeyCode::F(2), KeyModifiers::NONE);
        assert!(matches!(app.dialog, Some(Dialog::Input { .. })));
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

        let tab = app.active_panel_mut().active_tab_mut();
        tab.select_name("otra.txt");
        tab.toggle_mark();
        press(&mut app, KeyCode::F(2), KeyModifiers::NONE);
        assert!(matches!(app.dialog, Some(Dialog::BulkRename(_))));
        // Conflict (both → "x"): Enter keeps the dialog open
        press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
        type_text(&mut app, "x");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(matches!(app.dialog, Some(Dialog::BulkRename(_))));
        assert!(app.status_message.as_deref().unwrap().contains("conflicto"));

        press(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
        type_text(&mut app, "{n:2}-$1");
        press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
        type_text(&mut app, r"(\w+)\.txt");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(app.dialog.is_none());
        // List order: nota.txt, otra.txt
        assert!(dir.path().join("sub/01-nota").is_file());
        assert!(dir.path().join("sub/02-otra").is_file());
        let tab = app.active_panel_mut().active_tab_mut();
        assert_eq!(tab.selected_entry().unwrap().name, "01-nota");
        assert!(!tab.clear_marks());
        assert_eq!(
            app.status_message.as_deref(),
            Some("2 entradas renombradas")
        );
    }

    #[test]
    fn delete_can_confirm_before_size_arrives_and_clears_marks() {
        let (mut app, dir) = app_with(&[]);
        let tab = app.active_panel_mut().active_tab_mut();
        tab.select_name("nota.txt");
        tab.toggle_mark();
        tab.select_name("carpeta");
        tab.toggle_mark();
        assert_eq!(tab.operation_targets().len(), 2);
        press(&mut app, KeyCode::Delete, KeyModifiers::SHIFT);
        assert!(matches!(
            app.dialog,
            Some(Dialog::Delete { total: None, .. })
        ));
        press(&mut app, KeyCode::Char('S'), KeyModifiers::SHIFT);
        assert!(app.dialog.is_none());
        assert!(!app.active_panel_mut().active_tab_mut().clear_marks());
        wait_for_app(&mut app, |app| !app.ops.is_busy());
        assert!(!dir.path().join("sub/nota.txt").exists());
        assert!(!dir.path().join("sub/carpeta").exists());
    }

    #[test]
    fn delete_size_updates_only_the_current_confirmation() {
        let (mut app, _dir) = app_with(&[]);
        app.active_panel_mut()
            .active_tab_mut()
            .select_name("nota.txt");
        press(&mut app, KeyCode::Delete, KeyModifiers::SHIFT);
        // Hold the result to exercise a pending calculation without timing assumptions.
        let old_result = app.delete_size.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        app.delete_size = Some(rx);
        app.update().unwrap();
        assert!(matches!(
            app.dialog,
            Some(Dialog::Delete { total: None, .. })
        ));
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        press(&mut app, KeyCode::Delete, KeyModifiers::SHIFT);
        assert!(tx.send((999, 999)).is_err());
        wait_for_app(&mut app, |app| {
            matches!(
                app.dialog,
                Some(Dialog::Delete {
                    total: Some((0, 1)),
                    ..
                })
            )
        });
        drop(old_result);
    }

    fn search_running(app: &App) -> bool {
        app.active_panel()
            .active_tab()
            .search
            .as_ref()
            .is_some_and(|s| s.is_running())
    }

    #[test]
    fn search_opens_results_tab_copies_from_several_folders_and_enter_opens() {
        let (mut app, dir) = app_with(&[]);
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join("sub/carpeta/Nóta2.txt"), "").unwrap();
        press(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
        assert!(matches!(app.dialog, Some(Dialog::Search { .. })));
        // An empty query keeps the dialog open
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(app.dialog.is_some());
        for c in "nota".chars() {
            press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
        }
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(app.dialog.is_none());
        assert_eq!(app.active_panel().tabs.len(), 2);
        assert_eq!(app.active_panel().active_tab().title, "Buscar: nota");
        wait_for_app(&mut app, |app| !search_running(app));
        let names: Vec<_> = app
            .active_panel()
            .active_tab()
            .files
            .iter()
            .map(|e| e.name.clone())
            .collect();
        assert_eq!(names, ["carpeta/Nóta2.txt", "nota.txt"]);

        // F5 copies marked results from two folders
        if !app.dual_pane {
            app.run_action(Action::ToggleDualPane).unwrap();
        }
        app.inactive_panel_mut()
            .unwrap()
            .navigate_to(root.clone())
            .unwrap();
        app.run_action(Action::SelectAll).unwrap();
        app.run_action(Action::CopyToPanel).unwrap();
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        wait_for_app(&mut app, |app| !app.ops.is_busy());
        assert!(root.join("Nóta2.txt").is_file() && root.join("nota.txt").is_file());
        assert!(app.active_panel().active_tab().marked.is_empty());

        // Enter on a file opens its folder in the same tab with it selected
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        let tab = app.active_panel().active_tab();
        assert_eq!(tab.current_path, root.join("sub/carpeta"));
        assert_eq!(tab.selected_entry().unwrap().name, "Nóta2.txt");
        assert!(tab.search.is_none());

        // Esc stops a running search; closing the tab drops it
        press(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.active_panel().tabs.len(), 3);
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        wait_for_app(&mut app, |app| !search_running(app));
        press(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
        assert_eq!(app.active_panel().tabs.len(), 2);
    }

    #[test]
    fn new_file_shortcut_creates_and_selects_empty_file() {
        let (mut app, dir) = app_with(&[]);
        press(
            &mut app,
            KeyCode::Char('n'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        );
        match app.dialog.as_ref().unwrap() {
            Dialog::Input {
                title,
                prompt,
                purpose,
                ..
            } => {
                assert_eq!(title, "Nuevo archivo");
                assert_eq!(
                    prompt,
                    &format!(
                        "Nombre del nuevo archivo en {}",
                        display_path(&dir.path().join("sub"))
                    )
                );
                assert_eq!(purpose, &InputPurpose::NewFile(dir.path().join("sub")));
            }
            _ => panic!("expected a text input dialog"),
        }
        for c in "notas.txt".chars() {
            press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
        }
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(app.dialog.is_none());
        let path = dir.path().join("sub/notas.txt");
        assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        assert_eq!(
            app.active_panel()
                .active_tab()
                .selected_entry()
                .unwrap()
                .name,
            "notas.txt"
        );
    }

    #[test]
    fn new_file_errors_keep_dialog_open_for_correction() {
        for name in ["", ".", "..", "x/y", "nota.txt", "carpeta"] {
            let (mut app, dir) = app_with(&[]);
            press(
                &mut app,
                KeyCode::Char('n'),
                KeyModifiers::CONTROL | KeyModifiers::ALT,
            );
            for c in name.chars() {
                press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
            }
            press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
            match app.dialog.as_ref().unwrap() {
                Dialog::Input { input, .. } => assert_eq!(input.text(), name),
                _ => panic!("expected the text input dialog to stay open"),
            }
            assert!(app.status_message.is_some());
            press(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
            for c in "nuevo.txt".chars() {
                press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
            }
            press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
            assert!(app.dialog.is_none());
            assert!(dir.path().join("sub/nuevo.txt").is_file());
        }
    }

    #[test]
    fn typing_filters_and_space_backspace_follow_the_filter() {
        let (mut app, dir) = app_with(&[]);
        // No filter: Space toggles the preview, Backspace goes up
        press(&mut app, KeyCode::Char(' '), KeyModifiers::NONE);
        assert!(!app.preview_visible);
        press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(app.active_panel().active_tab().current_path, dir.path());

        // With a filter, they edit it
        press(&mut app, KeyCode::Char('a'), KeyModifiers::NONE);
        press(&mut app, KeyCode::Char(' '), KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('B'), KeyModifiers::SHIFT);
        assert_eq!(filter(&app), "a B");
        assert!(!app.preview_visible);
        press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(filter(&app), "a ");
        assert_eq!(app.active_panel().active_tab().current_path, dir.path());
    }

    #[test]
    fn remapped_action_uses_the_new_key_only() {
        let (mut app, _dir) = app_with(&[("new_tab", "Ctrl+N")]);
        press(&mut app, KeyCode::Char('t'), KeyModifiers::CONTROL);
        assert_eq!(app.active_panel().tabs.len(), 1);
        press(&mut app, KeyCode::Char('n'), KeyModifiers::CONTROL);
        assert_eq!(app.active_panel().tabs.len(), 2);
        assert_eq!(app.key_hint(Action::NewTab).as_deref(), Some("Ctrl+N"));
    }

    #[test]
    fn help_opens_and_swallows_keys_until_closed() {
        let (mut app, _dir) = app_with(&[]);
        press(&mut app, KeyCode::F(1), KeyModifiers::NONE);
        assert!(app.help.is_some());
        press(&mut app, KeyCode::Char('t'), KeyModifiers::CONTROL);
        assert_eq!(app.active_panel().tabs.len(), 1);
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        assert!(app.help.is_none());
    }

    #[test]
    fn sidebar_resizes_within_limits() {
        let (mut app, _dir) = app_with(&[]);
        app.set_size(Rect::new(0, 0, 100, 30));
        assert_eq!(app.sidebar_width, 22);
        press(
            &mut app,
            KeyCode::Right,
            KeyModifiers::ALT | KeyModifiers::SHIFT,
        );
        assert_eq!(app.sidebar_width, 24);
        for _ in 0..40 {
            press(
                &mut app,
                KeyCode::Right,
                KeyModifiers::ALT | KeyModifiers::SHIFT,
            );
        }
        assert_eq!(app.sidebar_width, 50);
        for _ in 0..40 {
            press(
                &mut app,
                KeyCode::Left,
                KeyModifiers::ALT | KeyModifiers::SHIFT,
            );
        }
        assert_eq!(app.sidebar_width, SIDEBAR_MIN_WIDTH);
    }

    #[test]
    fn path_bar_and_sidebar_keep_their_keys() {
        let (mut app, _dir) = app_with(&[]);
        press(&mut app, KeyCode::Char('l'), KeyModifiers::CONTROL);
        assert_eq!(app.focus, FocusArea::PathBar);
        // F9 is typed into nothing while editing the path: still editing
        press(&mut app, KeyCode::F(9), KeyModifiers::NONE);
        assert!(app.sidebar_visible);
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        assert_eq!(app.focus, FocusArea::LeftPanel);

        press(&mut app, KeyCode::Char('d'), KeyModifiers::ALT);
        assert_eq!(app.focus, FocusArea::Sidebar);
        // Letters don't filter the panel and panel-only actions don't run
        press(&mut app, KeyCode::Char('j'), KeyModifiers::NONE);
        press(&mut app, KeyCode::Char(' '), KeyModifiers::NONE);
        assert_eq!(filter(&app), "");
        assert!(app.preview_visible);
        // Global actions still work
        press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(app.focus, FocusArea::LeftPanel);
    }

    /// Use `mode` in every tab of both panels
    fn set_view_everywhere(app: &mut App, mode: ViewMode) {
        for panel in std::iter::once(&mut app.left_panel).chain(app.right_panel.as_mut()) {
            for tab in &mut panel.tabs {
                tab.view_mode = mode;
            }
        }
    }

    /// Write `text` to `path` with an mtime in the future, so the watch sees it
    /// change even within the same second
    fn write_config(path: &std::path::Path, text: &str, seconds_ahead: u64) {
        std::fs::write(path, text).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(seconds_ahead);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(later)
            .unwrap();
    }

    fn check_config(app: &mut App) {
        app.config_watch.as_mut().unwrap().force_check();
        app.update().unwrap();
    }

    #[test]
    fn config_reload_applies_keys_and_theme_and_keeps_old_config_on_errors() {
        let (mut app, _dir) = app_with(&[]);
        let cfg = tempfile::tempdir().unwrap();
        let path = cfg.path().join("config.toml");
        write_config(&path, "", 1);
        app.watch_config(path.clone());

        write_config(
            &path,
            "[keys]\nnew_tab = \"Ctrl+N\"\n[theme]\nname = \"claro\"\n",
            2,
        );
        check_config(&mut app);
        assert_eq!(
            app.status_message.as_deref(),
            Some("Configuración recargada")
        );
        assert_eq!(app.theme.name, "claro");
        press(&mut app, KeyCode::Char('n'), KeyModifiers::CONTROL);
        assert_eq!(app.left_panel.tabs.len(), 2);

        // A broken file keeps everything as it was
        write_config(&path, "[keys\n", 3);
        check_config(&mut app);
        assert!(
            app.status_message
                .as_deref()
                .unwrap()
                .contains("se conserva la configuración anterior")
        );
        assert_eq!(app.theme.name, "claro");
        press(&mut app, KeyCode::Char('n'), KeyModifiers::CONTROL);
        assert_eq!(app.left_panel.tabs.len(), 3);
    }

    #[test]
    fn config_reload_changes_hidden_files_only_when_the_file_changes_it() {
        let (mut app, _dir) = app_with(&[]);
        let cfg = tempfile::tempdir().unwrap();
        let path = cfg.path().join("config.toml");
        write_config(&path, "", 1);
        app.watch_config(path.clone());

        // The user shows hidden files during the session…
        app.toggle_hidden();
        assert!(app.show_hidden);
        // …an unrelated edit must not hide them again
        write_config(&path, "[general]\nconfirm_trash = true\n", 2);
        check_config(&mut app);
        assert!(app.config.general.confirm_trash);
        assert!(app.show_hidden);
        // Changing show_hidden in the file does apply
        write_config(&path, "[general]\nshow_hidden = true\n", 3);
        check_config(&mut app);
        app.toggle_hidden();
        write_config(&path, "[general]\nshow_hidden = false\n", 4);
        app.toggle_hidden();
        check_config(&mut app);
        assert!(!app.show_hidden);
    }

    #[test]
    fn ctrl_z_reverts_renames_and_moves_in_reverse_order() {
        let (mut app, dir) = app_with(&[]);
        press(&mut app, KeyCode::Char('z'), KeyModifiers::CONTROL);
        assert_eq!(app.status_message.as_deref(), Some("Nada que deshacer"));

        // Rename nota.txt → otra.txt with F2
        app.active_panel_mut()
            .active_tab_mut()
            .select_name("nota.txt");
        press(&mut app, KeyCode::F(2), KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
        for c in "otra".chars() {
            press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
        }
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(dir.path().join("sub/otra.txt").exists());

        // Then move it to the parent folder through the queue
        app.ops.enqueue(OpRequest::Move {
            sources: vec![dir.path().join("sub/otra.txt")],
            dest_dir: dir.path().to_path_buf(),
        });
        let start = std::time::Instant::now();
        while app.ops.is_busy() || app.undo.len() < 2 {
            assert!(start.elapsed() < std::time::Duration::from_secs(5));
            app.update().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(dir.path().join("otra.txt").exists());

        press(&mut app, KeyCode::Char('z'), KeyModifiers::CONTROL);
        assert!(
            dir.path().join("sub/otra.txt").exists(),
            "{:?}",
            app.status_message
        );
        assert!(
            app.status_message
                .as_deref()
                .unwrap()
                .starts_with("Deshecho: mover")
        );
        press(&mut app, KeyCode::Char('z'), KeyModifiers::CONTROL);
        assert!(dir.path().join("sub/nota.txt").exists());
        assert_eq!(
            app.status_message.as_deref(),
            Some("Deshecho: renombrar «otra.txt» → «nota.txt»")
        );
    }

    #[test]
    fn enter_on_a_file_opens_it_and_invert_flips_the_marks() {
        let (mut app, dir) = app_with(&[]);
        app.active_panel_mut()
            .active_tab_mut()
            .select_name("nota.txt");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        let expected = format!("xdg-open {}", dir.path().join("sub/nota.txt").display());
        crate::launch::LAUNCHED.with(|l| assert_eq!(l.borrow().last(), Some(&expected)));
        assert_eq!(
            app.active_panel().active_tab().current_path,
            dir.path().join("sub")
        );

        // carpeta marked → invert → only nota.txt marked
        let tab = app.active_panel_mut().active_tab_mut();
        tab.select_name("carpeta");
        tab.toggle_mark();
        press(&mut app, KeyCode::Char('i'), KeyModifiers::ALT);
        let marked: Vec<String> = app
            .active_panel()
            .active_tab()
            .marked
            .iter()
            .cloned()
            .collect();
        assert_eq!(
            marked,
            [dir.path()
                .join("sub/nota.txt")
                .to_string_lossy()
                .to_string()]
        );
    }

    #[test]
    fn ctrl_alt_t_opens_a_terminal_in_the_panel_folder() {
        let (mut app, _dir) = app_with(&[]);
        let before = crate::launch::LAUNCHED.with(|l| l.borrow().len());
        press(
            &mut app,
            KeyCode::Char('t'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        );
        let after = crate::launch::LAUNCHED.with(|l| l.borrow().len());
        // Either an emulator was "launched" or none is installed and the status says so
        assert!(
            after == before + 1
                || app
                    .status_message
                    .as_deref()
                    .is_some_and(|m| m.contains("emulador"))
        );
    }

    #[test]
    fn default_view_comes_from_config_and_new_tabs_inherit_the_mode() {
        let (app, _dir) = app_with(&[]);
        assert_eq!(app.left_panel.active_tab().view_mode, ViewMode::Columns);
        let (mut app, _dir) = app_with(&[]);
        press(&mut app, KeyCode::Char('3'), KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Char('t'), KeyModifiers::CONTROL);
        assert_eq!(app.left_panel.active_tab().view_mode, ViewMode::Icons);
    }

    #[test]
    fn miller_view_clicks_and_arrows() {
        let (mut app, dir) = app_with(&[]);
        draw(&mut app);
        // Left panel 22..61: one ancestor column (23..39) and the current folder (39..60),
        // with entries from y = 3 (no header): carpeta, nota.txt
        click(&mut app, 45, 4);
        assert_eq!(
            app.active_panel()
                .active_tab()
                .selected_entry()
                .unwrap()
                .name,
            "nota.txt"
        );
        click(&mut app, 45, 3);
        click(&mut app, 45, 3);
        assert_eq!(
            app.active_panel().active_tab().current_path,
            dir.path().join("sub/carpeta")
        );
        // Clicking an ancestor column opens that folder
        draw(&mut app);
        click(&mut app, 25, 3);
        assert_eq!(
            app.active_panel().active_tab().current_path,
            dir.path().join("sub")
        );
        // ← goes up keeping the folder selected, → enters it
        press(&mut app, KeyCode::Left, KeyModifiers::NONE);
        assert_eq!(app.active_panel().active_tab().current_path, dir.path());
        assert_eq!(
            app.active_panel()
                .active_tab()
                .selected_entry()
                .unwrap()
                .name,
            "sub"
        );
        press(&mut app, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(
            app.active_panel().active_tab().current_path,
            dir.path().join("sub")
        );
    }

    #[test]
    fn icons_view_clicks_and_arrows() {
        let (mut app, dir) = app_with(&[]);
        for name in ["b", "c", "d"] {
            std::fs::write(dir.path().join("sub").join(name), "").unwrap();
        }
        app.refresh_all();
        set_view_everywhere(&mut app, ViewMode::Icons);
        draw(&mut app);
        // 37 columns → 2 cells of 16 per row: [carpeta b] [c d] [nota.txt]
        click(&mut app, 23 + 17, 4);
        assert_eq!(app.active_panel().active_tab().selected_index, 1);
        press(&mut app, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(app.active_panel().active_tab().selected_index, 3);
        press(&mut app, KeyCode::Left, KeyModifiers::NONE);
        assert_eq!(app.active_panel().active_tab().selected_index, 2);
        press(&mut app, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(
            app.active_panel()
                .active_tab()
                .selected_entry()
                .unwrap()
                .name,
            "nota.txt"
        );
        // Double click on the folder cell opens it
        draw(&mut app);
        click(&mut app, 24, 3);
        click(&mut app, 24, 3);
        assert_eq!(
            app.active_panel().active_tab().current_path,
            dir.path().join("sub/carpeta")
        );
    }

    #[test]
    fn click_focuses_panel_selects_row_and_double_click_opens() {
        let (mut app, dir) = app_with(&[]);
        set_view_everywhere(&mut app, ViewMode::List);
        draw(&mut app);
        click(&mut app, 70, 5);
        assert_eq!(app.focus, FocusArea::RightPanel);
        assert_eq!(app.active_panel().active_tab().selected_index, 1);

        // Single clicks on different rows don't open anything
        click(&mut app, 30, 5);
        click(&mut app, 30, 4);
        assert_eq!(app.focus, FocusArea::LeftPanel);
        assert_eq!(app.active_panel().active_tab().selected_index, 0);
        assert_eq!(
            app.active_panel().active_tab().current_path,
            dir.path().join("sub")
        );
        // Second click on the same row: open the folder
        click(&mut app, 30, 4);
        assert_eq!(
            app.active_panel().active_tab().current_path,
            dir.path().join("sub/carpeta")
        );
        // Clicks on the header row or below the entries do nothing
        app.go_back().unwrap();
        draw(&mut app);
        click(&mut app, 30, 3);
        click(&mut app, 30, 12);
        assert_eq!(
            app.active_panel().active_tab().current_path,
            dir.path().join("sub")
        );
    }

    #[test]
    fn click_on_tab_strip_activates_tab() {
        let (mut app, _dir) = app_with(&[]);
        press(&mut app, KeyCode::Char('t'), KeyModifiers::CONTROL);
        draw(&mut app);
        assert_eq!(app.left_panel.active_tab_index, 1);
        // " sub " at columns 23..28, divider at 28, second tab from 29
        click(&mut app, 24, 2);
        assert_eq!(app.left_panel.active_tab_index, 0);
        click(&mut app, 28, 2);
        assert_eq!(app.left_panel.active_tab_index, 0);
        click(&mut app, 30, 2);
        assert_eq!(app.left_panel.active_tab_index, 1);
    }

    #[test]
    fn wheel_moves_cursor_without_changing_focus() {
        use crossterm::event::MouseEventKind;
        let (mut app, _dir) = app_with(&[]);
        draw(&mut app);
        mouse(&mut app, MouseEventKind::ScrollDown, 70, 10);
        assert_eq!(app.focus, FocusArea::LeftPanel);
        assert_eq!(
            app.right_panel
                .as_ref()
                .unwrap()
                .active_tab()
                .selected_index,
            1
        );
        mouse(&mut app, MouseEventKind::ScrollUp, 70, 10);
        assert_eq!(
            app.right_panel
                .as_ref()
                .unwrap()
                .active_tab()
                .selected_index,
            0
        );
    }

    #[test]
    fn dragging_sidebar_border_resizes_within_limits() {
        use crossterm::event::{MouseButton, MouseEventKind};
        let (mut app, _dir) = app_with(&[]);
        draw(&mut app);
        // Border at column 21
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), 21, 10);
        mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), 30, 10);
        assert_eq!(app.sidebar_width, 31);
        mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), 90, 10);
        assert_eq!(app.sidebar_width, 50);
        mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), 2, 10);
        assert_eq!(app.sidebar_width, SIDEBAR_MIN_WIDTH);
        mouse(&mut app, MouseEventKind::Up(MouseButton::Left), 2, 10);
        mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), 40, 10);
        assert_eq!(app.sidebar_width, SIDEBAR_MIN_WIDTH);
        assert_eq!(app.focus, FocusArea::LeftPanel);

        // Grabbing the panel border next to it keeps the grab offset
        draw(&mut app);
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), 12, 10);
        mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), 20, 10);
        assert_eq!(app.sidebar_width, 20);
    }

    #[test]
    fn click_on_sidebar_focuses_it_and_opens_place() {
        let (mut app, _dir) = app_with(&[]);
        press(&mut app, KeyCode::Char('l'), KeyModifiers::CONTROL);
        draw(&mut app);
        let first = app.sidebar.selected_entry().unwrap().path.clone();
        // Row 2 is the «Lugares» header; the first place is right below
        click(&mut app, 5, 3);
        assert_eq!(app.focus, FocusArea::Sidebar);
        // The path bar edit was abandoned
        assert!(app.active_panel().active_tab().path_input.is_none());
        assert_eq!(app.active_panel().active_tab().current_path, first);
    }

    #[test]
    fn mouse_outside_modal_is_ignored() {
        use crossterm::event::MouseEventKind;
        let (mut app, _dir) = app_with(&[]);
        press(&mut app, KeyCode::F(1), KeyModifiers::NONE);
        draw(&mut app);
        let modal = app.modal_area.unwrap();
        // Bottom-right corner of the right panel lies outside the help
        assert!(!modal.contains(Position::new(98, 28)));
        click(&mut app, 98, 4);
        click(&mut app, 30, 5);
        mouse(&mut app, MouseEventKind::ScrollDown, 98, 28);
        assert_eq!(app.focus, FocusArea::LeftPanel);
        assert_eq!(
            app.right_panel
                .as_ref()
                .unwrap()
                .active_tab()
                .selected_index,
            0
        );
        assert!(app.help.is_some());

        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        draw(&mut app);
        assert!(app.modal_area.is_none());
    }

    #[test]
    fn clipboard_copy_paste_and_paste_in_place() {
        let (mut app, dir) = app_with(&[]);
        let sub = dir.path().join("sub");
        std::fs::write(sub.join("nota.txt"), "abc").unwrap();
        app.active_panel_mut()
            .active_tab_mut()
            .select_name("nota.txt");
        press(&mut app, KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(
            app.status_message.as_deref(),
            Some("1 elemento copiado al portapapeles")
        );
        assert!(app.cut_paths.is_empty());

        app.navigate_to(sub.join("carpeta")).unwrap();
        press(&mut app, KeyCode::Char('v'), KeyModifiers::CONTROL);
        wait_for_app(&mut app, |app| !app.ops.is_busy());
        assert_eq!(
            std::fs::read_to_string(sub.join("carpeta/nota.txt")).unwrap(),
            "abc"
        );
        assert!(sub.join("nota.txt").exists());
        assert!(app.clipboard.is_some(), "a copy can be pasted again");

        // Pasting where the original is makes a renamed copy without asking
        app.navigate_to(sub.clone()).unwrap();
        press(&mut app, KeyCode::Char('v'), KeyModifiers::CONTROL);
        wait_for_app(&mut app, |app| !app.ops.is_busy());
        assert!(app.dialog.is_none());
        assert_eq!(
            std::fs::read_to_string(sub.join("nota (2).txt")).unwrap(),
            "abc"
        );
    }

    #[test]
    fn clipboard_cut_dims_entries_and_paste_moves_and_empties_it() {
        use crate::ui::theme::color;
        let (mut app, dir) = app_with(&[]);
        let sub = dir.path().join("sub");
        let tab = app.active_panel_mut().active_tab_mut();
        tab.select_name("nota.txt");
        tab.toggle_mark();
        tab.select_name("carpeta");
        tab.toggle_mark();
        press(&mut app, KeyCode::Char('x'), KeyModifiers::CONTROL);
        assert_eq!(
            app.status_message.as_deref(),
            Some("2 elementos cortados al portapapeles")
        );
        assert!(!app.active_panel_mut().active_tab_mut().clear_marks());
        assert_eq!(app.cut_paths.len(), 2);

        // The cut entry off the cursor is drawn dimmed
        app.active_panel_mut()
            .active_tab_mut()
            .select_name("carpeta");
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let cells = &terminal.backend().buffer().content;
        let start = cells
            .windows(8)
            .position(|w| w.iter().map(|c| c.symbol()).collect::<String>() == "nota.txt")
            .unwrap();
        assert_eq!(cells[start].fg, color(app.theme.foreground_inactive));

        // Same folder: nothing to do
        press(&mut app, KeyCode::Char('v'), KeyModifiers::CONTROL);
        assert_eq!(
            app.status_message.as_deref(),
            Some("El destino es la misma carpeta")
        );
        assert!(!app.ops.is_busy());

        app.navigate_to(dir.path().to_path_buf()).unwrap();
        press(&mut app, KeyCode::Char('v'), KeyModifiers::CONTROL);
        wait_for_app(&mut app, |app| {
            !app.ops.is_busy() && app.clipboard.is_none()
        });
        assert!(dir.path().join("nota.txt").exists() && dir.path().join("carpeta").is_dir());
        assert!(!sub.join("nota.txt").exists() && !sub.join("carpeta").exists());
        assert!(app.cut_paths.is_empty());
    }

    #[test]
    fn clipboard_empty_paste_and_terminal_keeps_ctrl_keys() {
        let (mut app, _dir) = app_with(&[]);
        press(&mut app, KeyCode::Char('v'), KeyModifiers::CONTROL);
        assert_eq!(
            app.status_message.as_deref(),
            Some("El portapapeles está vacío")
        );
        assert!(!app.ops.is_busy());

        // With the embedded terminal focused Ctrl+C belongs to the shell
        app.active_panel_mut()
            .active_tab_mut()
            .select_name("nota.txt");
        app.focus = FocusArea::Terminal;
        press(&mut app, KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(app.clipboard.is_none());
    }
}
