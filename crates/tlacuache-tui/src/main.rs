//! Tlacuache TUI - Main entry point

use anyhow::Result;
use crossterm::{
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};

use tlacuache_tui::{
    app::App,
    event_handler::{EventHandler, AppEvent, process_event},
    init_terminal, restore_terminal,
};

fn main() -> Result<()> {
    // Initialize logging
    tracing_subscriber::fmt::init();

    // Setup terminal
    let mut terminal = init_terminal()?;

    // Create event channel
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    // Create app
    let config = tlacuache_tui_core::config::Config::default();
    let app = App::new(config, event_tx.clone())?;
    let app_handle = Arc::new(Mutex::new(app));

    // Create event handler for background thread
    let mut event_handler = EventHandler::new(event_tx.clone());

    // Clone for event thread
    let event_app_handle = app_handle.clone();

    // Run event handler in background thread (reads crossterm events, sends to channel)
    let event_thread = std::thread::spawn(move || {
        if let Err(e) = event_handler.run(event_app_handle) {
            eprintln!("Event handler error: {}", e);
        }
    });

    // Main render loop
    let mut last_render = std::time::Instant::now();
    loop {
        // Process events from the event handler
        while let Ok(event) = event_rx.try_recv() {
            let mut app_guard = app_handle.blocking_lock();
            if let Err(e) = process_event(&mut *app_guard, event) {
                eprintln!("Event processing error: {}", e);
            }
        }

        // Check if should quit
        {
            let app_guard = app_handle.blocking_lock();
            if app_guard.should_quit {
                break;
            }
        }

        // Render at ~60fps
        if last_render.elapsed() >= std::time::Duration::from_millis(16) {
            let mut app_guard = app_handle.blocking_lock();
            terminal.draw(|frame| {
                app_guard.render(frame);
            })?;
            last_render = std::time::Instant::now();
        }

        // Small sleep to prevent busy loop
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    // Cleanup - signal event thread to stop
    let _ = event_tx.send(AppEvent::Quit);
    event_thread.join().unwrap();

    restore_terminal(&mut terminal)?;

    Ok(())
}