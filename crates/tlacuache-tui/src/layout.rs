use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Tabs};

use crate::app::{App, Panel};
use crate::ui::tab_page::PathCompletion;
use crate::ui::theme::{color, fg, pair};
use tlacuache_tui_core::keymap::Action;
use tlacuache_tui_core::preview::text::sanitize_line;
use tlacuache_tui_core::theme::Theme;

/// Preview position relative to panel content
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewPosition {
    /// Preview at bottom of panel
    #[default]
    Bottom,
    /// Preview at right of panel
    Right,
}

/// Focus area for keyboard navigation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FocusArea {
    /// Left panel has focus
    #[default]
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

/// Calculate layout for the entire application
pub fn calculate_layout(app: &App, area: Rect) -> LayoutResult {
    let mut result = LayoutResult::default();

    // Header bar on top, operation progress at the bottom while busy
    let footer_height = if app.ops.is_busy() { 1 } else { 0 };
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(footer_height),
        ])
        .split(area);
    result.header = vertical[0];
    result.main_area = vertical[1];
    result.footer = (footer_height > 0).then_some(vertical[2]);

    // Sidebar width: what the user chose, at most half the screen
    let sidebar_width = if app.sidebar_visible {
        app.sidebar_width
            .min(area.width / 2)
            .max(crate::app::SIDEBAR_MIN_WIDTH)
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
    /// Operation progress line (while an operation runs)
    pub footer: Option<Rect>,
}

/// How a panel should be drawn
#[derive(Debug, Clone, Copy)]
pub struct PanelRenderOptions {
    /// Panel has keyboard focus (list or path bar)
    pub focused: bool,
    /// Path bar is being edited in this panel
    pub editing_path: bool,
    /// Embedded terminal has keyboard focus
    pub terminal_focused: bool,
    /// Preview area visible
    pub preview_visible: bool,
    /// Where the preview goes
    pub preview_position: PreviewPosition,
    /// Maximum bytes read for text previews
    pub max_text_bytes: usize,
    /// Preview area limits from the config (0 = no limit)
    pub max_preview_width: u16,
    pub max_preview_height: u16,
}

/// How the panel `index` (0 = left, 1 = right) is drawn
pub fn panel_render_options(app: &App, index: usize) -> PanelRenderOptions {
    let active = app.active_panel_index == index;
    PanelRenderOptions {
        focused: active
            && matches!(
                app.focus,
                FocusArea::LeftPanel | FocusArea::RightPanel | FocusArea::PathBar
            ),
        editing_path: active && app.focus == FocusArea::PathBar,
        terminal_focused: active
            && app.focus == FocusArea::Terminal
            && app.dialog.is_none()
            && app.help.is_none(),
        preview_visible: app.preview_visible,
        preview_position: app.preview_position,
        max_text_bytes: app.config.preview.max_text_bytes,
        max_preview_width: app.config.preview.max_preview_width.min(u16::MAX as usize) as u16,
        max_preview_height: app.config.preview.max_preview_height.min(u16::MAX as usize) as u16,
    }
}

/// Areas inside a panel's border
#[derive(Debug, Clone, Copy)]
pub struct PanelAreas {
    /// Tab strip
    pub tab_bar: Rect,
    /// File list (its first row is the column header)
    pub list: Rect,
    /// One-line status under the list
    pub status: Rect,
    /// Preview and details, if shown
    pub preview: Option<Rect>,
    /// Embedded terminal (zero height when hidden)
    pub terminal: Rect,
}

/// Split a panel drawn in `area` into its parts
pub fn panel_areas(panel: &Panel, area: Rect, opts: PanelRenderOptions) -> PanelAreas {
    let inner = Block::default().borders(Borders::ALL).inner(area);

    // Vertical split: tabs | body | terminal
    let terminal_height = if panel.terminal_visible {
        ((inner.height as f32 * panel.terminal_height_ratio) as u16)
            .max(3)
            .min(inner.height / 2)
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
    let (tab_bar, body, terminal) = (rows[0], rows[1], rows[2]);

    // Body: list + status, with the preview area below or to the right
    let preview_fits = match opts.preview_position {
        PreviewPosition::Bottom => body.height >= 14,
        PreviewPosition::Right => body.width >= 60,
    };
    let (list_column, preview) = if opts.preview_visible && preview_fits {
        match opts.preview_position {
            PreviewPosition::Bottom => {
                let mut height = (body.height * 2 / 5).max(8);
                if opts.max_preview_height > 0 {
                    // +1 for the separator line
                    height = height.min(opts.max_preview_height.saturating_add(1));
                }
                let split = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Min(0), Constraint::Length(height)])
                    .split(body);
                (split[0], Some(split[1]))
            }
            PreviewPosition::Right => {
                let split = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints(if opts.max_preview_width > 0 {
                        // +1 for the separator column
                        let width =
                            (body.width * 45 / 100).min(opts.max_preview_width.saturating_add(1));
                        [Constraint::Min(0), Constraint::Length(width)]
                    } else {
                        [Constraint::Percentage(55), Constraint::Percentage(45)]
                    })
                    .split(body);
                (split[0], Some(split[1]))
            }
        }
    } else {
        (body, None)
    };

    let list_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(list_column);

    PanelAreas {
        tab_bar,
        list: list_rows[0],
        status: list_rows[1],
        preview,
        terminal,
    }
}

/// Render the main application layout
pub fn render_layout(app: &mut App, frame: &mut Frame) {
    let area = frame.area();
    let layout = calculate_layout(app, area);
    let theme = &app.theme;
    frame.render_widget(
        Block::default().style(fg(theme.foreground).bg(color(theme.background))),
        area,
    );

    render_header(app, frame, layout.header);

    if let Some(sidebar_area) = layout.sidebar {
        app.sidebar.render(
            frame,
            sidebar_area,
            app.focus == FocusArea::Sidebar,
            &app.theme,
        );
    }

    let left_options = panel_render_options(app, 0);
    let right_options = panel_render_options(app, 1);

    render_panel(
        frame,
        &mut app.left_panel,
        layout.left_panel,
        left_options,
        &app.cut_paths,
        &app.theme,
    );
    if let (Some(right_area), Some(right_panel)) = (layout.right_panel, app.right_panel.as_mut()) {
        render_panel(
            frame,
            right_panel,
            right_area,
            right_options,
            &app.cut_paths,
            &app.theme,
        );
    }

    if let Some(footer) = layout.footer {
        app.ops.render(frame, footer, &app.theme);
    }

    if let Some(msg) = &app.status_message {
        render_status_message(frame, area, msg, &app.theme);
    }

    // The mouse only reaches what is inside the topmost modal
    app.modal_area = None;
    if let Some(help) = app.help.as_mut() {
        app.modal_area = Some(help.render(frame, area, &app.theme));
    }

    if let Some(dialog) = &app.dialog {
        app.modal_area = Some(dialog.render(frame, area, &app.theme));
    }
}

/// Render header bar
pub fn render_header(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.theme;
    let key = fg(theme.accent);
    let text = fg(theme.header.foreground);
    let sep = Span::styled(" · ", fg(theme.foreground_inactive));
    let hints = [
        (Action::Help, "ayuda"),
        (Action::Rename, "renombrar"),
        (Action::CopyToPanel, "copiar"),
        (Action::MoveToPanel, "mover"),
        (Action::NewDirectory, "carpeta"),
        (Action::Trash, "papelera"),
        (Action::MarkDown, "marcar"),
        (
            Action::ToggleDualPane,
            if app.dual_pane {
                "1 panel"
            } else {
                "2 paneles"
            },
        ),
        (Action::FocusPathBar, "ruta"),
        (Action::ToggleHidden, "ocultos"),
        (Action::Quit, "salir"),
    ];
    // Actions left without keys in the config get no hint
    let hints: Vec<(String, &str)> = hints
        .iter()
        .filter_map(|(action, label)| Some((app.key_hint(*action)?, *label)))
        .collect();
    let mut spans = vec![
        Span::styled(
            " Tlacuache ",
            fg(theme.background)
                .bg(color(theme.accent))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];
    for (i, (k, label)) in hints.iter().enumerate() {
        if i > 0 {
            spans.push(sep.clone());
        }
        spans.push(Span::styled(k.as_str(), key));
        spans.push(Span::styled(format!(" {}", label), text));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(pair(theme.header)),
        area,
    );
}

/// Render a panel: one border around tab bar, file list, status line, preview and terminal;
/// `cut` entries are drawn dimmed
pub fn render_panel(
    frame: &mut Frame,
    panel: &mut Panel,
    area: Rect,
    opts: PanelRenderOptions,
    cut: &std::collections::HashSet<String>,
    theme: &Theme,
) {
    let border_color = if opts.focused {
        theme.border_focus()
    } else {
        theme.border_normal()
    };
    let tab = panel.active_tab();

    let title = if let (true, Some(input)) = (opts.editing_path, tab.path_input.as_ref()) {
        Line::from(vec![
            Span::styled(" Ruta: ", fg(theme.accent)),
            Span::styled(sanitize_line(input), pair(theme.focus)),
            Span::styled("█ ", fg(theme.accent)),
        ])
    } else {
        let style = if opts.focused {
            fg(theme.foreground).add_modifier(Modifier::BOLD)
        } else {
            fg(theme.foreground_inactive)
        };
        Line::from(Span::styled(format!(" {} ", tab.display_path()), style))
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(fg(border_color))
        .title(title);
    let areas = panel_areas(panel, area, opts);
    frame.render_widget(block, area);

    match (opts.editing_path, &panel.active_tab().path_completion) {
        (true, Some(completion)) => render_completion_bar(completion, frame, areas.tab_bar, theme),
        _ => render_tab_bar(panel, frame, areas.tab_bar, theme),
    }

    let tab = panel.active_tab_mut();
    tab.render_file_list(frame, areas.list, opts.focused, cut, theme);
    tab.render_status(frame, areas.status, theme);

    let separator = fg(theme.border_normal());
    if let Some(preview_area) = areas.preview {
        render_preview_area(frame, tab, preview_area, opts, separator, theme);
    }

    if areas.terminal.height > 0 {
        let title_style = if panel.terminal_desynced {
            fg(theme.colors.warning)
        } else if opts.terminal_focused {
            fg(theme.accent).add_modifier(Modifier::BOLD)
        } else {
            separator
        };
        let block = Block::default()
            .borders(Borders::TOP)
            .border_style(separator)
            .title(Span::styled(
                if panel.terminal_desynced {
                    " Terminal [↺] "
                } else {
                    " Terminal "
                },
                title_style,
            ));
        let inner = block.inner(areas.terminal);
        frame.render_widget(block, areas.terminal);
        if let Some(terminal) = panel.terminal.as_mut() {
            match terminal.resize(inner.height, inner.width) {
                Ok(()) => terminal.render(frame, inner, opts.terminal_focused),
                Err(_) => {
                    frame.render_widget(Paragraph::new("No se pudo ajustar la terminal"), inner)
                }
            }
        }
    }
}

/// Render "Vista previa" and "Detalles" side by side (bottom) or stacked (right).
/// When there is no room for both, only the preview is shown.
fn render_preview_area(
    frame: &mut Frame,
    tab: &mut crate::ui::tab_page::TabPage,
    area: Rect,
    opts: PanelRenderOptions,
    separator: Style,
    theme: &Theme,
) {
    const DETAILS_WIDTH: u16 = 34;
    const DETAILS_HEIGHT: u16 = 6;

    let (outer_border, direction, details_size, details_border, fits) = match opts.preview_position
    {
        PreviewPosition::Bottom => (
            Borders::TOP,
            Direction::Horizontal,
            DETAILS_WIDTH,
            Borders::TOP | Borders::LEFT,
            area.width >= DETAILS_WIDTH + 30,
        ),
        PreviewPosition::Right => (
            Borders::LEFT,
            Direction::Vertical,
            DETAILS_HEIGHT,
            Borders::TOP | Borders::LEFT,
            area.height >= DETAILS_HEIGHT + 6,
        ),
    };

    let (preview_rect, details_rect) = if fits {
        let split = Layout::default()
            .direction(direction)
            .constraints([Constraint::Min(0), Constraint::Length(details_size)])
            .split(area);
        (split[0], Some(split[1]))
    } else {
        (area, None)
    };

    let block = Block::default()
        .borders(outer_border)
        .border_style(separator)
        .title(Span::styled(" Vista previa ", separator));
    let inner = block.inner(preview_rect);
    frame.render_widget(block, preview_rect);
    tab.render_preview(frame, inner, opts.max_text_bytes, theme);

    if let Some(details_rect) = details_rect {
        let block = Block::default()
            .borders(details_border)
            .border_style(separator)
            .title(Span::styled(" Detalles ", separator));
        let inner = block.inner(details_rect);
        frame.render_widget(block, details_rect);
        tab.render_details(frame, inner, theme);
    }
}

/// Render the tab strip of a panel (one line, no border)
fn render_tab_bar(panel: &Panel, frame: &mut Frame, area: Rect, theme: &Theme) {
    let titles: Vec<Line> = panel
        .tabs
        .iter()
        .map(|tab| Line::from(tab_label(&tab.title)))
        .collect();

    let tabs = Tabs::new(titles)
        .select(panel.active_tab_index)
        .style(fg(theme.foreground_inactive))
        .highlight_style(fg(theme.accent).add_modifier(Modifier::BOLD))
        .divider(Span::styled("│", fg(theme.border_normal())))
        .padding("", "");

    frame.render_widget(tabs, area);
}

/// Path bar Tab-completion candidates, drawn over the tab strip while cycling
fn render_completion_bar(
    completion: &PathCompletion,
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
) {
    const MAX: usize = 8;
    let n = completion.matches.len();
    let selected = completion.selected.unwrap_or(0);
    // Window of MAX candidates that keeps the selected one visible
    let start = selected.saturating_sub(MAX - 1).min(n.saturating_sub(MAX));
    let mut spans = Vec::new();
    if start > 0 {
        spans.push(Span::styled("… ", fg(theme.foreground_inactive)));
    }
    for (i, name) in completion.matches.iter().enumerate().skip(start).take(MAX) {
        let style = if completion.selected == Some(i) {
            pair(theme.selection)
        } else {
            fg(theme.files.directory)
        };
        spans.push(Span::styled(format!(" {}/ ", sanitize_line(name)), style));
    }
    if start + MAX < n {
        spans.push(Span::styled(
            format!(" +{}", n - start - MAX),
            fg(theme.foreground_inactive),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Text of a tab in the tab strip
fn tab_label(title: &str) -> String {
    format!(" {} ", title)
}

/// Which tab is drawn at column `offset` of the tab strip (the `│`
/// dividers between tabs belong to none)
pub fn tab_at<'a>(titles: impl IntoIterator<Item = &'a str>, offset: u16) -> Option<usize> {
    let mut x = 0u16;
    for (i, title) in titles.into_iter().enumerate() {
        let width = Line::from(tab_label(title)).width() as u16;
        if offset < x + width {
            return Some(i);
        }
        // Skip the divider
        x += width + 1;
        if offset < x {
            return None;
        }
    }
    None
}

/// Render a transient status message on the last screen line
pub fn render_status_message(frame: &mut Frame, area: Rect, message: &str, theme: &Theme) {
    let status_area = Rect::new(area.x, area.bottom().saturating_sub(1), area.width, 1);
    let paragraph = Paragraph::new(Line::from(Span::styled(
        format!(" {} ", message),
        fg(theme.background).bg(color(theme.colors.warning)),
    )));
    frame.render_widget(paragraph, status_area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_at_maps_columns_to_tabs() {
        // " uno " (0..5) │ " ñandú " (6..13) │ " x " (14..17)
        let titles = ["uno", "ñandú", "x"];
        assert_eq!(tab_at(titles, 0), Some(0));
        assert_eq!(tab_at(titles, 4), Some(0));
        assert_eq!(tab_at(titles, 5), None);
        assert_eq!(tab_at(titles, 6), Some(1));
        assert_eq!(tab_at(titles, 12), Some(1));
        assert_eq!(tab_at(titles, 13), None);
        assert_eq!(tab_at(titles, 16), Some(2));
        assert_eq!(tab_at(titles, 17), None);
        assert_eq!(tab_at([], 0), None);
    }
}
