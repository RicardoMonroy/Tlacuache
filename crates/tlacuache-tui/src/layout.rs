use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Tabs};
use ratatui::Frame;

use crate::app::{App, Panel};

/// Preview position relative to panel content
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewPosition {
    /// Preview at bottom of panel
    Bottom,
    /// Preview at right of panel
    Right,
}

impl Default for PreviewPosition {
    fn default() -> Self {
        Self::Bottom
    }
}

/// Focus area for keyboard navigation
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    /// Left panel has focus
    LeftPanel,
    /// Right panel has focus
    RightPanel,
    /// Sidebar has focus
    Sidebar,
    /// Path bar of the active panel is being edited
    PathBar,
    /// Terminal has focus
    Terminal,
}

impl Default for FocusArea {
    fn default() -> Self {
        Self::LeftPanel
    }
}

/// Calculate layout for the entire application
pub fn calculate_layout(app: &App, area: Rect) -> LayoutResult {
    let mut result = LayoutResult::default();

    // Header bar on top, everything else below
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(0)])
        .split(area);
    result.header = vertical[0];
    result.main_area = vertical[1];

    // Sidebar width: default 30% of the screen, min 20 columns, max 50%
    let sidebar_width = if app.sidebar_visible {
        (area.width as f32 * 0.3).clamp(20.0, (area.width as f32 * 0.5).max(20.0)) as u16
    } else {
        0
    };

    if sidebar_width > 0 && sidebar_width < result.main_area.width {
        let horizontal = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(sidebar_width), Constraint::Min(0)])
            .split(result.main_area);
        result.sidebar = Some(horizontal[0]);
        result.content_area = horizontal[1];
    } else {
        result.content_area = result.main_area;
    }

    // Left panel | right panel (if dual pane)
    if app.dual_pane && app.right_panel.is_some() {
        let panels = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(result.content_area);
        result.left_panel = panels[0];
        result.right_panel = Some(panels[1]);
    } else {
        result.left_panel = result.content_area;
    }

    result
}

/// Result of layout calculation
#[derive(Debug, Default)]
pub struct LayoutResult {
    /// Header bar area
    pub header: Rect,
    /// Panels area (right of the sidebar)
    pub content_area: Rect,
    /// Left panel area
    pub left_panel: Rect,
    /// Right panel area (if dual pane)
    pub right_panel: Option<Rect>,
    /// Sidebar area (if visible)
    pub sidebar: Option<Rect>,
    /// Everything below the header (sidebar + panels)
    pub main_area: Rect,
}

/// How a panel should be drawn
#[derive(Debug, Clone, Copy)]
pub struct PanelRenderOptions {
    /// Panel has keyboard focus (list or path bar)
    pub focused: bool,
    /// Path bar is being edited in this panel
    pub editing_path: bool,
    /// Preview area visible
    pub preview_visible: bool,
    /// Where the preview goes
    pub preview_position: PreviewPosition,
}

/// Render the main application layout
pub fn render_layout(app: &mut App, frame: &mut Frame) {
    let area = frame.area();
    let layout = calculate_layout(app, area);

    render_header(app, frame, layout.header);

    if let Some(sidebar_area) = layout.sidebar {
        app.sidebar.render(frame, sidebar_area, app.focus == FocusArea::Sidebar);
    }

    let panel_options = |index: usize| {
        let active = app.active_panel_index == index;
        PanelRenderOptions {
            focused: active
                && matches!(app.focus, FocusArea::LeftPanel | FocusArea::RightPanel | FocusArea::PathBar),
            editing_path: active && app.focus == FocusArea::PathBar,
            preview_visible: app.preview_visible,
            preview_position: app.preview_position,
        }
    };
    let left_options = panel_options(0);
    let right_options = panel_options(1);

    render_panel(frame, &mut app.left_panel, layout.left_panel, left_options);
    if let (Some(right_area), Some(right_panel)) = (layout.right_panel, app.right_panel.as_mut()) {
        render_panel(frame, right_panel, right_area, right_options);
    }

    if let Some(msg) = &app.status_message {
        render_status_message(frame, area, msg);
    }
}

/// Render header bar
pub fn render_header(app: &App, frame: &mut Frame, area: Rect) {
    let key = Style::default().fg(Color::Cyan);
    let text = Style::default().fg(Color::Gray);
    let sep = Span::styled(" · ", Style::default().fg(Color::DarkGray));
    let spans = vec![
        Span::styled(" Tlacuache ", Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)),
        Span::raw(" "),
        Span::styled(if app.dual_pane { "2 paneles " } else { "1 panel " }, text),
        Span::styled("F3", key),
        sep.clone(),
        Span::styled("barra lateral ", text),
        Span::styled("F9", key),
        sep.clone(),
        Span::styled("ruta ", text),
        Span::styled("Ctrl+L", key),
        sep.clone(),
        Span::styled("ocultos ", text),
        Span::styled("Ctrl+H", key),
        sep,
        Span::styled("salir ", text),
        Span::styled("Ctrl+Q", key),
    ];
    frame.render_widget(Paragraph::new(Line::from(spans)).style(Style::default().bg(Color::Black)), area);
}

/// Render a panel: one border around tab bar, file list, status line, preview and terminal
pub fn render_panel(frame: &mut Frame, panel: &mut Panel, area: Rect, opts: PanelRenderOptions) {
    let border_color = if opts.focused { Color::Cyan } else { Color::DarkGray };
    let tab = panel.active_tab();

    let title = if let (true, Some(input)) = (opts.editing_path, tab.path_input.as_ref()) {
        Line::from(vec![
            Span::styled(" Ruta: ", Style::default().fg(Color::Yellow)),
            Span::styled(input.clone(), Style::default().fg(Color::White)),
            Span::styled("█ ", Style::default().fg(Color::Yellow)),
        ])
    } else {
        let style = if opts.focused {
            Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        Line::from(Span::styled(format!(" {} ", tab.display_path()), style))
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Vertical split: tabs | body | terminal
    let terminal_height = if panel.terminal_visible {
        ((inner.height as f32 * panel.terminal_height_ratio) as u16).clamp(3, inner.height / 2)
    } else {
        0
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(terminal_height),
        ])
        .split(inner);
    let (tab_bar_area, body, terminal_area) = (rows[0], rows[1], rows[2]);

    render_tab_bar(panel, frame, tab_bar_area);

    // Body: list + status, with the preview below or to the right
    let preview_fits = match opts.preview_position {
        PreviewPosition::Bottom => body.height >= 14,
        PreviewPosition::Right => body.width >= 60,
    };
    let (list_column, preview_area, preview_borders) = if opts.preview_visible && preview_fits {
        match opts.preview_position {
            PreviewPosition::Bottom => {
                let split = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Min(0), Constraint::Length(6)])
                    .split(body);
                (split[0], Some(split[1]), Borders::TOP)
            }
            PreviewPosition::Right => {
                let split = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
                    .split(body);
                (split[0], Some(split[1]), Borders::LEFT)
            }
        }
    } else {
        (body, None, Borders::NONE)
    };

    let list_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(list_column);

    let tab = panel.active_tab_mut();
    tab.render_file_list(frame, list_rows[0], opts.focused);
    tab.render_status(frame, list_rows[1]);

    let separator = Style::default().fg(Color::DarkGray);
    if let Some(preview_area) = preview_area {
        let block = Block::default()
            .borders(preview_borders)
            .border_style(separator)
            .title(Span::styled(" Detalles ", separator));
        let inner = block.inner(preview_area);
        frame.render_widget(block, preview_area);
        tab.render_preview(frame, inner);
    }

    if terminal_height > 0 {
        let block = Block::default()
            .borders(Borders::TOP)
            .border_style(separator)
            .title(Span::styled(" Terminal ", separator));
        let inner = block.inner(terminal_area);
        frame.render_widget(block, terminal_area);
        tab.render_terminal(frame, inner);
    }
}

/// Render the tab strip of a panel (one line, no border)
fn render_tab_bar(panel: &Panel, frame: &mut Frame, area: Rect) {
    let titles: Vec<Line> = panel
        .tabs
        .iter()
        .map(|tab| Line::from(format!(" {} ", tab.title)))
        .collect();

    let tabs = Tabs::new(titles)
        .select(panel.active_tab_index)
        .style(Style::default().fg(Color::DarkGray))
        .highlight_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
        .divider(Span::styled("│", Style::default().fg(Color::DarkGray)))
        .padding("", "");

    frame.render_widget(tabs, area);
}

/// Render a transient status message on the last screen line
pub fn render_status_message(frame: &mut Frame, area: Rect, message: &str) {
    let status_area = Rect::new(area.x, area.bottom().saturating_sub(1), area.width, 1);
    let paragraph = Paragraph::new(Line::from(Span::styled(
        format!(" {} ", message),
        Style::default().fg(Color::Black).bg(Color::Yellow),
    )));
    frame.render_widget(paragraph, status_area);
}
