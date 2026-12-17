pub mod app;
pub mod event_handler;
pub mod keys;
pub mod launch;
pub mod layout;
pub mod settings;
pub mod ui;

use anyhow::Result;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io;

pub use app::App;
pub use event_handler::EventHandler;

/// Initialize the terminal for TUI mode, capturing the mouse if `mouse`
pub fn init_terminal(mouse: bool) -> Result<Terminal<CrosstermBackend<io::Stdout>>> {
    // Leave the terminal usable if we panic while it is in TUI mode
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        reset_terminal();
        default_hook(info);
    }));

    let setup = || -> Result<Terminal<CrosstermBackend<io::Stdout>>> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableBracketedPaste)?;
        if mouse {
            execute!(stdout, EnableMouseCapture)?;
        }
        Ok(Terminal::new(CrosstermBackend::new(stdout))?)
    };
    setup().inspect_err(|_| reset_terminal())
}

/// Restore the terminal to normal mode
pub fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    disable_raw_mode()?;
    // Disabling mouse capture when it wasn't enabled is harmless
    execute!(
        terminal.backend_mut(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen
    )?;
    terminal.show_cursor()?;
    Ok(())
}

/// Best-effort restore without a `Terminal` (for the panic hook)
fn reset_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
}
