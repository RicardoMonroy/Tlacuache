//! UI components for Tlacuache TUI

pub mod sidebar;
pub mod tab_page;
pub mod views;

use ratatui::{
    layout::Rect,
    Frame,
};

use crate::app::App;
use crate::layout::{render_header, render_panel, render_status_message};
use tlacuache_tui_core::{config::ViewMode, entry::FileEntry, history::History};

/// Render the UI for the application
pub fn render_ui(app: &mut App, frame: &mut Frame) {
    let area = frame.area();
    
    // Calculate layout
    let layout = crate::layout::calculate_layout(app, area);
    
    // Render header
    render_header(app, frame, layout.header);
    
    // Render sidebar
    if let Some(sidebar_area) = layout.sidebar {
        app.sidebar.render(frame, sidebar_area, app.focus == crate::layout::FocusArea::Sidebar);
    }
    
    // Render left panel
    {
        let left_panel = &mut app.left_panel;
        let preview_visible = app.preview_visible;
        let preview_position = app.preview_position;
        let app_focus = app.focus;
        render_panel(preview_visible, preview_position, app_focus, frame, left_panel, layout.left_panel, crate::layout::FocusArea::LeftPanel);
    }
    
    // Render right panel if dual pane
    if let (Some(right_area), Some(right_panel)) = (layout.right_panel, app.right_panel.as_mut()) {
        {
            let preview_visible = app.preview_visible;
            let preview_position = app.preview_position;
            let app_focus = app.focus;
            render_panel(preview_visible, preview_position, app_focus, frame, right_panel, right_area, crate::layout::FocusArea::RightPanel);
        }
    }
    
    // Render status message if any
    if let Some(msg) = &app.status_message {
        render_status_message(frame, area, msg);
    }
}