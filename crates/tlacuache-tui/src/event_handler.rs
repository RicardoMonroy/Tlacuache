use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::layout::Rect;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::trace;

use crate::app::App;

/// Events that can be sent to the application
#[derive(Debug, Clone)]
pub enum AppEvent {
    /// Terminal resize event
    Resize(Rect),
    /// Key press event
    Key(KeyEvent),
    /// Mouse event
    Mouse(MouseEvent),
    /// Text pasted into the focused terminal
    Paste(String),
    /// Tick event for periodic updates
    Tick,
    /// Refresh panel content
    Refresh,
    /// Navigate to path
    Navigate(std::path::PathBuf),
    /// Status message
    Status(String),
    /// Quit application
    Quit,
}

/// Event handler for processing Crossterm events
pub struct EventHandler {
    /// Event sender channel
    event_tx: mpsc::UnboundedSender<AppEvent>,
    /// Whether event handling is running
    running: bool,
}

impl EventHandler {
    /// Create a new event handler
    pub fn new(event_tx: mpsc::UnboundedSender<AppEvent>) -> Self {
        Self {
            event_tx,
            running: false,
        }
    }

    /// Start the event loop
    pub fn run(&mut self, app: Arc<tokio::sync::Mutex<App>>) -> Result<()> {
        self.running = true;

        // Spawn tick event sender using a standard thread with its own runtime
        let tick_tx = self.event_tx.clone();
        std::thread::spawn(move || {
            let mut last_tick = std::time::Instant::now();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(50));
                if last_tick.elapsed() >= std::time::Duration::from_millis(100) {
                    if tick_tx.send(AppEvent::Tick).is_err() {
                        break;
                    }
                    last_tick = std::time::Instant::now();
                }
            }
        });

        // Main event loop
        while self.running {
            // Poll for Crossterm events with timeout
            if event::poll(std::time::Duration::from_millis(50))? {
                match event::read()? {
                    Event::Key(key) => {
                        trace!("Key event: {:?}", key);
                        self.event_tx.send(AppEvent::Key(key))?;
                    }
                    Event::Mouse(mouse) => {
                        trace!("Mouse event: {:?}", mouse);
                        self.event_tx.send(AppEvent::Mouse(mouse))?;
                    }
                    Event::Resize(width, height) => {
                        let rect = Rect::new(0, 0, width, height);
                        trace!("Resize event: {:?}", rect);
                        self.event_tx.send(AppEvent::Resize(rect))?;
                    }
                    Event::FocusGained => {
                        trace!("Focus gained");
                    }
                    Event::FocusLost => {
                        trace!("Focus lost");
                    }
                    Event::Paste(data) => {
                        self.event_tx.send(AppEvent::Paste(data))?;
                    }
                }
            }

            // Check if app should quit
            {
                let app_guard = app.blocking_lock();
                if app_guard.should_quit {
                    self.running = false;
                    break;
                }
            }
        }

        Ok(())
    }

    /// Stop the event handler
    pub fn stop(&mut self) {
        self.running = false;
    }

    /// Process a single event and update the app
    pub fn process_event(&self, app: &mut App, event: AppEvent) -> Result<()> {
        match event {
            AppEvent::Resize(rect) => {
                app.set_size(rect);
            }
            AppEvent::Key(key) => {
                app.handle_key_event(key)?;
            }
            AppEvent::Mouse(mouse) => {
                app.handle_mouse_event(mouse)?;
            }
            AppEvent::Paste(text) => app.handle_paste(&text),
            AppEvent::Tick => {
                app.update()?;
            }
            AppEvent::Refresh => {
                app.refresh_active_panel()?;
            }
            AppEvent::Navigate(path) => {
                app.navigate_to(path)?;
            }
            AppEvent::Status(msg) => {
                app.set_status(msg);
            }
            AppEvent::Quit => {
                app.should_quit = true;
            }
        }
        Ok(())
    }
}

/// Process a single event and update the app (standalone function for use without EventHandler instance)
pub fn process_event(app: &mut App, event: AppEvent) -> Result<()> {
    match event {
        AppEvent::Resize(rect) => {
            app.set_size(rect);
        }
        AppEvent::Key(key) => {
            app.handle_key_event(key)?;
        }
        AppEvent::Mouse(mouse) => {
            app.handle_mouse_event(mouse)?;
        }
        AppEvent::Paste(text) => app.handle_paste(&text),
        AppEvent::Tick => {
            app.update()?;
        }
        AppEvent::Refresh => {
            app.refresh_active_panel()?;
        }
        AppEvent::Navigate(path) => {
            app.navigate_to(path)?;
        }
        AppEvent::Status(msg) => {
            app.set_status(msg);
        }
        AppEvent::Quit => {
            app.should_quit = true;
        }
    }
    Ok(())
}

/// Key binding helper for parsing key combinations
pub fn parse_key_binding(s: &str) -> Result<(KeyCode, KeyModifiers)> {
    let parts: Vec<&str> = s.split('+').collect();
    let mut modifiers = KeyModifiers::empty();
    let mut key_code = None;

    for part in parts {
        let part = part.trim().to_lowercase();
        match part.as_str() {
            "ctrl" | "control" => modifiers |= KeyModifiers::CONTROL,
            "alt" => modifiers |= KeyModifiers::ALT,
            "shift" => modifiers |= KeyModifiers::SHIFT,
            "meta" | "super" | "cmd" | "command" => modifiers |= KeyModifiers::META,
            "f1" => key_code = Some(KeyCode::F(1)),
            "f2" => key_code = Some(KeyCode::F(2)),
            "f3" => key_code = Some(KeyCode::F(3)),
            "f4" => key_code = Some(KeyCode::F(4)),
            "f5" => key_code = Some(KeyCode::F(5)),
            "f6" => key_code = Some(KeyCode::F(6)),
            "f7" => key_code = Some(KeyCode::F(7)),
            "f8" => key_code = Some(KeyCode::F(8)),
            "f9" => key_code = Some(KeyCode::F(9)),
            "f10" => key_code = Some(KeyCode::F(10)),
            "f11" => key_code = Some(KeyCode::F(11)),
            "f12" => key_code = Some(KeyCode::F(12)),
            "tab" => key_code = Some(KeyCode::Tab),
            "backtab" | "shift+tab" => key_code = Some(KeyCode::BackTab),
            "enter" => key_code = Some(KeyCode::Enter),
            "esc" | "escape" => key_code = Some(KeyCode::Esc),
            "space" => key_code = Some(KeyCode::Char(' ')),
            "backspace" => key_code = Some(KeyCode::Backspace),
            "delete" | "del" => key_code = Some(KeyCode::Delete),
            "up" => key_code = Some(KeyCode::Up),
            "down" => key_code = Some(KeyCode::Down),
            "left" => key_code = Some(KeyCode::Left),
            "right" => key_code = Some(KeyCode::Right),
            "home" => key_code = Some(KeyCode::Home),
            "end" => key_code = Some(KeyCode::End),
            "pageup" => key_code = Some(KeyCode::PageUp),
            "pagedown" => key_code = Some(KeyCode::PageDown),
            "insert" => key_code = Some(KeyCode::Insert),
            c if c.len() == 1 => {
                let ch = c.chars().next().unwrap();
                key_code = Some(KeyCode::Char(ch));
            }
            _ => {
                return Err(anyhow::anyhow!("Unknown key: {}", part));
            }
        }
    }

    key_code
        .map(|kc| (kc, modifiers))
        .ok_or_else(|| anyhow::anyhow!("No key code found in: {}", s))
}

/// Format a key binding for display
pub fn format_key_binding(key: KeyCode, modifiers: KeyModifiers) -> String {
    let mut parts = Vec::new();

    if modifiers.contains(KeyModifiers::CONTROL) {
        parts.push("Ctrl");
    }
    if modifiers.contains(KeyModifiers::ALT) {
        parts.push("Alt");
    }
    if modifiers.contains(KeyModifiers::SHIFT) {
        parts.push("Shift");
    }
    if modifiers.contains(KeyModifiers::META) {
        parts.push("Meta");
    }

    let key_str = match key {
        KeyCode::F(n) => format!("F{}", n),
        KeyCode::Tab => "Tab".to_string(),
        KeyCode::BackTab => "Shift+Tab".to_string(),
        KeyCode::Enter => "Enter".to_string(),
        KeyCode::Esc => "Esc".to_string(),
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Backspace => "Backspace".to_string(),
        KeyCode::Delete => "Del".to_string(),
        KeyCode::Up => "Up".to_string(),
        KeyCode::Down => "Down".to_string(),
        KeyCode::Left => "Left".to_string(),
        KeyCode::Right => "Right".to_string(),
        KeyCode::Home => "Home".to_string(),
        KeyCode::End => "End".to_string(),
        KeyCode::PageUp => "PgUp".to_string(),
        KeyCode::PageDown => "PgDn".to_string(),
        KeyCode::Insert => "Ins".to_string(),
        KeyCode::Char(c) => c.to_uppercase().to_string(),
        _ => format!("{:?}", key),
    };

    parts.push(&key_str);
    parts.join("+")
}
