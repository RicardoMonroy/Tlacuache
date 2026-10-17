use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::Frame;

use crate::app::App;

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
    /// Filter input has focus
    Filter,
    /// Path bar has focus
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
    
    // Calculate sidebar width (min 20, max 50% of screen, default 30)
    let sidebar_width = if app.sidebar_visible {
        (area.width as f32 * 0.3).clamp(20.0, area.width as f32 * 0.5) as u16
    } else {
        0
    };
    
    // Split horizontally: sidebar | main area
    if app.sidebar_visible && sidebar_width > 0 {
        let horizontal = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(sidebar_width),
                Constraint::Min(0),
            ])
            .split(area);
        
        result.sidebar = Some(horizontal[0]);
        result.main_area = horizontal[1];
    } else {
        result.main_area = area;
    }
    
    // Split main area vertically: header | content
    let main_vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Header bar
            Constraint::Min(0),    // Content area
        ])
        .split(result.main_area);
    
    result.header = main_vertical[0];
    result.content_area = main_vertical[1];
    
    // Split content area: left panel | right panel (if dual pane)
    if app.dual_pane && app.right_panel.is_some() {
        let content_horizontal = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(50),
                Constraint::Percentage(50),
            ])
            .split(result.content_area);
        
        result.left_panel = content_horizontal[0];
        result.right_panel = Some(content_horizontal[1]);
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
    /// Main content area (below header)
    pub content_area: Rect,
    /// Left panel area
    pub left_panel: Rect,
    /// Right panel area (if dual pane)
    pub right_panel: Option<Rect>,
    /// Sidebar area (if visible)
    pub sidebar: Option<Rect>,
    /// Main area (content + sidebar)
    pub main_area: Rect,
}

/// Calculate layout for a single panel
pub fn calculate_panel_layout(panel_area: Rect, preview_visible: bool, preview_position: PreviewPosition, terminal_visible: bool, terminal_height_ratio: f32) -> PanelLayoutResult {
    let mut result = PanelLayoutResult::default();
    
    // Split vertically: tabs | content | terminal (if visible)
    let mut constraints = vec![
        Constraint::Length(1), // Tab bar
    ];
    
    let content_height = panel_area.height.saturating_sub(1); // Subtract tab bar
    
    if terminal_visible {
        let terminal_height = ((content_height as f32) * terminal_height_ratio).clamp(3.0, content_height as f32 * 0.5) as u16;
        constraints.push(Constraint::Length(content_height - terminal_height)); // Content
        constraints.push(Constraint::Length(terminal_height)); // Terminal
    } else {
        constraints.push(Constraint::Min(0)); // Content takes remaining space
    }
    
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(panel_area);
    
    result.tab_bar = vertical[0];
    
    if terminal_visible {
        result.content = vertical[1];
        result.terminal = Some(vertical[2]);
    } else {
        result.content = vertical[1];
    }
    
    // Split content area: file list | preview (if visible)
    if preview_visible {
        match preview_position {
            PreviewPosition::Bottom => {
                let preview_height = (result.content.height as f32 * 0.3).clamp(5.0, result.content.height as f32 * 0.5) as u16;
                let content_vertical = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(result.content.height - preview_height), // File list
                        Constraint::Length(preview_height), // Preview
                    ])
                    .split(result.content);
                
                result.file_list = content_vertical[0];
                result.preview = Some(content_vertical[1]);
            }
            PreviewPosition::Right => {
                let preview_width = (result.content.width as f32 * 0.4).clamp(20.0, result.content.width as f32 * 0.6) as u16;
                let content_horizontal = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([
                        Constraint::Length(result.content.width - preview_width), // File list
                        Constraint::Length(preview_width), // Preview
                    ])
                    .split(result.content);
                
                result.file_list = content_horizontal[0];
                result.preview = Some(content_horizontal[1]);
            }
        }
    } else {
        result.file_list = result.content;
    }
    
    result
}

/// Result of panel layout calculation
#[derive(Debug, Default)]
pub struct PanelLayoutResult {
    /// Tab bar area
    pub tab_bar: Rect,
    /// Content area (file list + preview)
    pub content: Rect,
    /// File list area
    pub file_list: Rect,
    /// Preview area (if visible)
    pub preview: Option<Rect>,
    /// Terminal area (if visible)
    pub terminal: Option<Rect>,
}

/// Render the main application layout
pub fn render_layout(app: &mut App, frame: &mut Frame) {
    let area = frame.area();
    let layout = calculate_layout(app, area);
    
    // Render header
    render_header(app, frame, layout.header);
    
    // Render sidebar
    if let Some(sidebar_area) = layout.sidebar {
        app.sidebar.render(frame, sidebar_area, app.focus == FocusArea::Sidebar);
    }
    
    // Render left panel
    render_panel(
        app.preview_visible,
        app.preview_position,
        app.focus,
        frame,
        &mut app.left_panel,
        layout.left_panel,
        FocusArea::LeftPanel,
    );
    
    // Render right panel if dual pane
    if let (Some(right_area), Some(right_panel)) = (layout.right_panel, app.right_panel.as_mut()) {
        render_panel(
            app.preview_visible,
            app.preview_position,
            app.focus,
            frame,
            right_panel,
            right_area,
            FocusArea::RightPanel,
        );
    }
    
    // Render status message if any
    if let Some(msg) = &app.status_message {
        render_status_message(frame, area, msg);
    }
}

/// Render header bar
pub fn render_header(app: &App, frame: &mut Frame, area: Rect) {
    use ratatui::style::{Color, Style};
    use ratatui::text::{Line, Span};
    use ratatui::widgets::{Block, Borders, Paragraph};
    
    let spans = vec![
        Span::styled(" Tlacuache ", Style::default().fg(Color::White).bg(Color::Blue)),
        Span::raw(" "),
        Span::raw("Menu"),
        Span::raw(" · "),
        Span::raw(if app.dual_pane { "2 paneles (F3)" } else { "1 panel (F3)" }),
        Span::raw(" · "),
        Span::raw("Filtro"),
        Span::raw(" · "),
        Span::raw("Buscar"),
        Span::raw(" · "),
        Span::raw("Ajustes"),
        Span::raw(" · "),
        Span::raw("?"),
    ];
    
    let header = Paragraph::new(Line::from(spans))
        .style(Style::default().bg(Color::DarkGray))
        .block(Block::default().borders(Borders::BOTTOM));
    
    frame.render_widget(header, area);
}

/// Render a panel
pub fn render_panel(preview_visible: bool, preview_position: PreviewPosition, app_focus: FocusArea, frame: &mut Frame, panel: &mut crate::app::Panel, area: Rect, panel_focus: FocusArea) {
    let panel_layout = calculate_panel_layout(
        area,
        preview_visible,
        preview_position,
        panel.terminal_visible,
        panel.terminal_height_ratio,
    );
    
    // Render tab bar
    render_tab_bar(panel, frame, panel_layout.tab_bar, panel_focus);
    
    // Render file list (content)
    let active_tab = panel.active_tab_mut();
    active_tab.render_file_list(frame, panel_layout.file_list, panel_focus);
    
    // Render preview if visible
    if let Some(preview_area) = panel_layout.preview {
        active_tab.render_preview(frame, preview_area);
    }
    
    // Render terminal if visible
    if let Some(terminal_area) = panel_layout.terminal {
        active_tab.render_terminal(frame, terminal_area);
    }
    
    // Render panel border if focused
    if app_focus == panel_focus {
        use ratatui::style::{Color, Style};
        use ratatui::widgets::{Block, Borders};
        let border = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Cyan));
        frame.render_widget(border, area);
    }
}

/// Render tab bar
fn render_tab_bar(panel: &crate::app::Panel, frame: &mut Frame, area: Rect, focus: FocusArea) {
    use ratatui::style::{Color, Modifier, Style};
    use ratatui::text::{Line, Span};
    use ratatui::widgets::{Tabs, Block, Borders};
    
    let titles: Vec<Line> = panel.tabs.iter().enumerate().map(|(i, tab)| {
        let style = if i == panel.active_tab_index {
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let title = if tab.current_path.file_name().is_some() {
            tab.current_path.file_name().unwrap().to_string_lossy().to_string()
        } else {
            "/".to_string()
        };
        Line::from(Span::styled(format!(" {} ", title), style))
    }).collect();
    
    let tabs = Tabs::new(titles)
        .block(Block::default().borders(Borders::BOTTOM).title(" Tabs "))
        .select(panel.active_tab_index)
        .highlight_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
        .divider(Span::raw("│"));
    
    frame.render_widget(tabs, area);
}

/// Render status message at bottom
pub fn render_status_message(frame: &mut Frame, area: Rect, message: &str) {
    use ratatui::style::{Color, Style};
    use ratatui::text::{Line, Span};
    use ratatui::widgets::{Paragraph, Block, Borders};
    
    let status_area = Rect::new(0, area.height.saturating_sub(1), area.width, 1);
    let paragraph = Paragraph::new(Line::from(Span::styled(
        format!(" {}", message),
        Style::default().fg(Color::Black).bg(Color::Yellow),
    )))
    .block(Block::default().borders(Borders::TOP));
    
    frame.render_widget(paragraph, status_area);
}