//! Tlacuache TUI - Main entry point

use anyhow::Result;
use clap::Parser;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};

use tlacuache_tui::{
    app::App,
    event_handler::{EventHandler, AppEvent, process_event},
    init_terminal, restore_terminal,
};
use tlacuache_tui_core::{config::{Config, DEFAULT_CONFIG_TOML}, keymap::KeyMap, theme::Theme};

/// Gestor de archivos para la terminal
#[derive(Parser)]
#[command(name = "tlacuache-tui", version)]
struct Args {
    /// Archivo de configuración (por defecto ~/.config/tlacuache-tui/config.toml)
    #[arg(short, long, value_name = "RUTA")]
    config: Option<PathBuf>,

    /// Imprime la plantilla de configuración comentada y sale
    #[arg(long)]
    print_default_config: bool,

    /// Carpeta inicial (por defecto la carpeta personal)
    #[arg(value_name = "CARPETA")]
    dir: Option<PathBuf>,
}

/// Load the configuration, its keymap and its theme; on errors use the
/// defaults and return warnings for the status bar
fn load_config(path: Option<&PathBuf>) -> (Config, KeyMap, Theme, Vec<String>) {
    let result = match path {
        Some(path) => Config::load_from(path),
        None => Config::load(),
    };
    let (config, mut warnings) = match result {
        Ok(config) => (config, Vec::new()),
        Err(e) => (Config::default(), vec![format!("{} — se usan los valores por defecto", e)]),
    };
    let (keymap, key_warnings) = KeyMap::from_config(&config.keys);
    warnings.extend(key_warnings);
    let (theme, theme_warning) = Theme::load(config.effective_theme());
    warnings.extend(theme_warning);
    (config, keymap, theme, warnings)
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.print_default_config {
        print!("{}", DEFAULT_CONFIG_TOML.trim_start());
        return Ok(());
    }

    let start_dir = match &args.dir {
        Some(dir) if !dir.is_dir() => anyhow::bail!("No es una carpeta: {}", dir.display()),
        Some(dir) => Some(dir.canonicalize().unwrap_or_else(|_| dir.clone())),
        None => None,
    };
    let (config, keymap, theme, warnings) = load_config(args.config.as_ref());

    // Initialize logging
    tracing_subscriber::fmt::init();

    // Setup terminal
    let mut terminal = init_terminal(config.general.mouse)?;
    // Restore the terminal even when the app ends with an error
    let result = run(&mut terminal, config, keymap, theme, start_dir, warnings);
    restore_terminal(&mut terminal)?;
    result
}

/// Run the app until it quits
fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    config: Config,
    keymap: KeyMap,
    theme: Theme,
    start_dir: Option<PathBuf>,
    warnings: Vec<String>,
) -> Result<()> {
    // Create event channel
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    // Create app
    let mut app = App::new(config, keymap, start_dir, event_tx.clone())?;
    app.theme = theme;
    if !warnings.is_empty() {
        app.set_status_for(warnings.join(" · "), std::time::Duration::from_secs(10));
    }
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

    Ok(())
}
