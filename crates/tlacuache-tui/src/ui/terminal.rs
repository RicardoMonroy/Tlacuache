//! A panel's PTY, terminal emulator and keyboard protocol.

use anyhow::{Context, Result};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use nix::libc;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};
use tlacuache_tui_core::{
    preview::text::sanitize_line,
    shell::{Shell, integration_scripts, parse_osc7},
};

struct DirectoryCallbacks {
    cwd: Arc<Mutex<VecDeque<PathBuf>>>,
    replies: Vec<u8>,
}

impl vt100::Callbacks for DirectoryCallbacks {
    fn unhandled_csi(
        &mut self,
        _: &mut vt100::Screen,
        i1: Option<u8>,
        i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        // Fish waits for primary device attributes before displaying its first prompt.
        if c == 'c' && i1.is_none() && i2.is_none() && (params.is_empty() || params == [&[0][..]]) {
            self.replies.extend_from_slice(b"\x1b[?1;2c");
        }
    }

    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        if params.first() != Some(&b"7".as_slice()) {
            return;
        }
        let payload = params[1..].join(&b';');
        if let Ok(payload) = std::str::from_utf8(&payload)
            && let Some(path) = parse_osc7(payload)
        {
            self.cwd.lock().unwrap().push_back(path);
        }
    }
}

pub struct EmbeddedTerminal {
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Box<dyn Child + Send + Sync>,
    parser: Arc<Mutex<vt100::Parser<DirectoryCallbacks>>>,
    cwd: Arc<Mutex<VecDeque<PathBuf>>>,
    shell: Shell,
    reports_cwd: bool,
    /// Startup files must outlive the shell (including its first prompt).
    _integration: tempfile::TempDir,
    exited: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    size: (u16, u16),
}

/// The terminal speaks UTF-8: without a UTF-8 character locale the shell's
/// line editor (zsh's ZLE) mangles non-ASCII input, so `cd` to a folder with
/// accents fails. True when no locale is set (makepkg, minimal SSH or
/// services); an explicit non-UTF-8 `LC_ALL` is the user's choice and kept.
fn needs_utf8_ctype(
    lc_all: Option<String>,
    lc_ctype: Option<String>,
    lang: Option<String>,
) -> bool {
    let set = |v: &Option<String>| v.as_deref().is_some_and(|v| !v.is_empty());
    if set(&lc_all) {
        return false;
    }
    let effective = if set(&lc_ctype) { lc_ctype } else { lang };
    !effective.is_some_and(|v| {
        let v = v.to_ascii_lowercase();
        v.contains("utf-8") || v.contains("utf8")
    })
}

impl EmbeddedTerminal {
    pub fn spawn(cwd: &Path, shell: &str, rows: u16, cols: u16) -> Result<Self> {
        let shell = if shell.is_empty() {
            std::env::var_os("SHELL")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "/bin/bash".into())
        } else {
            shell.into()
        };
        Self::spawn_command(cwd, CommandBuilder::new(shell), rows, cols)
    }

    pub(crate) fn spawn_command(
        cwd: &Path,
        mut command: CommandBuilder,
        rows: u16,
        cols: u16,
    ) -> Result<Self> {
        let (rows, cols) = (rows.max(1), cols.max(1));
        let pair = native_pty_system().openpty(pty_size(rows, cols))?;
        let executable = PathBuf::from(&command.get_argv()[0]);
        let shell = Shell::from_executable(&executable);
        let integration = tempfile::tempdir()?;
        let zdotdir = command.get_env("ZDOTDIR").map(Path::new);
        let scripts = integration_scripts(&executable, integration.path(), zdotdir);
        let reports_cwd = !scripts.is_empty();
        for (name, script) in scripts {
            std::fs::write(integration.path().join(name), script)?;
        }
        match executable.file_name().and_then(|name| name.to_str()) {
            Some("bash") => {
                command.arg("--rcfile");
                command.arg(integration.path().join("bashrc"));
                command.arg("-i");
            }
            Some("zsh") => {
                command.env("ZDOTDIR", integration.path());
                command.arg("-i");
            }
            Some("fish") => {
                command.arg("--init-command");
                command.arg(format!(
                    "source {}",
                    Shell::Fish.quote_path(integration.path().join("init.fish"))
                ));
                command.arg("-i");
            }
            _ => {}
        }
        command.cwd(cwd);
        let locale = |name: &str| {
            command
                .get_env(name)
                .map(|v| v.to_string_lossy().into_owned())
        };
        if needs_utf8_ctype(locale("LC_ALL"), locale("LC_CTYPE"), locale("LANG")) {
            command.env("LC_CTYPE", "C.UTF-8");
        }
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let mut reader = pair.master.try_clone_reader()?;
        let writer = Arc::new(Mutex::new(pair.master.take_writer()?));
        let fd = pair
            .master
            .as_raw_fd()
            .context("El PTY no permite leer su descriptor")?;
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);

        let cwd = Arc::new(Mutex::new(VecDeque::new()));
        let callbacks = DirectoryCallbacks {
            cwd: Arc::clone(&cwd),
            replies: Vec::new(),
        };
        let mut terminal = Self {
            master: pair.master,
            writer,
            child,
            parser: Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
                rows, cols, 1000, callbacks,
            ))),
            cwd,
            shell,
            reports_cwd,
            _integration: integration,
            exited: Arc::new(AtomicBool::new(false)),
            stopping: Arc::new(AtomicBool::new(false)),
            reader: None,
            size: (rows, cols),
        };
        let parser = Arc::clone(&terminal.parser);
        let reader_cwd = Arc::clone(&terminal.cwd);
        let exited = Arc::clone(&terminal.exited);
        let stopping = Arc::clone(&terminal.stopping);
        let writer = Arc::clone(&terminal.writer);
        terminal.reader = Some(
            thread::Builder::new()
                .name("terminal-reader".into())
                .spawn(move || {
                    let mut bytes = [0; 8192];
                    while !stopping.load(Ordering::Acquire) {
                        // Poll before reading so Drop can join even if a descendant keeps the slave open.
                        let mut pollfd = libc::pollfd {
                            fd,
                            events: libc::POLLIN,
                            revents: 0,
                        };
                        // SAFETY: fd stays open until this thread is joined; pollfd is valid for one entry.
                        let ready = unsafe { libc::poll(&mut pollfd, 1, 50) };
                        if ready == 0 {
                            continue;
                        }
                        if ready < 0 {
                            if std::io::Error::last_os_error().kind()
                                == std::io::ErrorKind::Interrupted
                            {
                                continue;
                            }
                            break;
                        }
                        match reader.read(&mut bytes) {
                            Ok(0) => break,
                            Ok(len) => {
                                let Ok(mut parser) = parser.lock() else { break };
                                // shortcut: vt100 0.16.2 can overflow in `Grid::col_wrap` on
                                // some wrap/scroll sequences; start a clean screen instead of
                                // losing the terminal. Drop when fixed upstream.
                                let processed =
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        parser.process(&bytes[..len])
                                    }));
                                if processed.is_err() {
                                    let (rows, cols) = parser.screen().size();
                                    *parser = vt100::Parser::new_with_callbacks(
                                        rows,
                                        cols,
                                        1000,
                                        DirectoryCallbacks {
                                            cwd: Arc::clone(&reader_cwd),
                                            replies: Vec::new(),
                                        },
                                    );
                                }
                                let replies = std::mem::take(&mut parser.callbacks_mut().replies);
                                drop(parser);
                                if !replies.is_empty() {
                                    let Ok(mut writer) = writer.lock() else { break };
                                    if writer
                                        .write_all(&replies)
                                        .and_then(|_| writer.flush())
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                        }
                    }
                    exited.store(true, Ordering::Release);
                })?,
        );
        Ok(terminal)
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let mut writer = self.writer.lock().unwrap();
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }

    /// Preserve prompt order so a user cd immediately after an injected cd is not lost.
    pub fn take_reported_cwd(&self) -> Option<PathBuf> {
        self.cwd.lock().unwrap().pop_front()
    }

    pub fn reports_cwd(&self) -> bool {
        self.reports_cwd
    }

    pub fn shell_in_foreground(&self) -> bool {
        match (self.master.process_group_leader(), self.child.process_id()) {
            (Some(group), Some(pid)) => group as u32 == pid,
            _ => false,
        }
    }

    pub fn sync_cd(&mut self, path: &Path) -> Result<()> {
        self.write(format!("\x05\x15{}\r", self.shell.sync_cd_command(path)).as_bytes())
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        let size = (rows.max(1), cols.max(1));
        if self.size != size {
            self.master.resize(pty_size(size.0, size.1))?;
            self.parser
                .lock()
                .unwrap()
                .screen_mut()
                .set_size(size.0, size.1);
            self.size = size;
        }
        Ok(())
    }

    pub fn has_exited(&mut self) -> bool {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            self.exited.store(true, Ordering::Release);
        }
        self.exited.load(Ordering::Acquire)
    }

    pub fn scroll(&mut self, up: bool) {
        let mut parser = self.parser.lock().unwrap();
        let screen = parser.screen_mut();
        let step = usize::from((self.size.0 / 2).max(1));
        let offset = if up {
            screen.scrollback().saturating_add(step)
        } else {
            screen.scrollback().saturating_sub(step)
        };
        screen.set_scrollback(offset);
    }

    pub fn scroll_to_bottom(&mut self) {
        self.parser.lock().unwrap().screen_mut().set_scrollback(0);
    }

    pub fn send_key(&mut self, key: KeyEvent) -> Result<()> {
        let bytes = {
            let mut parser = self.parser.lock().unwrap();
            parser.screen_mut().set_scrollback(0);
            encode_key(key, parser.screen().application_cursor())
        };
        self.write(&bytes)
    }

    pub fn paste(&mut self, text: &str) -> Result<()> {
        let bracketed = {
            let mut parser = self.parser.lock().unwrap();
            parser.screen_mut().set_scrollback(0);
            parser.screen().bracketed_paste()
        };
        if bracketed {
            self.write(b"\x1b[200~")?;
        }
        self.write(text.as_bytes())?;
        if bracketed {
            self.write(b"\x1b[201~")?;
        }
        Ok(())
    }

    pub fn render(&self, frame: &mut Frame, area: Rect, focused: bool) {
        render_screen(self.parser.lock().unwrap().screen(), frame, area, focused);
    }
}

impl Drop for EmbeddedTerminal {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn pty_size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn color(color: vt100::Color) -> Color {
    match color {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

fn render_screen(screen: &vt100::Screen, frame: &mut Frame, area: Rect, focused: bool) {
    let area = area.intersection(frame.area());
    for row in 0..area.height {
        for col in 0..area.width {
            let target = &mut frame.buffer_mut()[(area.x + col, area.y + row)];
            target.reset();
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            let mut style = Style::default()
                .fg(color(cell.fgcolor()))
                .bg(color(cell.bgcolor()));
            for (enabled, modifier) in [
                (cell.bold(), Modifier::BOLD),
                (cell.italic(), Modifier::ITALIC),
                (cell.underline(), Modifier::UNDERLINED),
                (cell.inverse(), Modifier::REVERSED),
            ] {
                if enabled {
                    style = style.add_modifier(modifier);
                }
            }
            target.set_style(style);
            // Ratatui emits the leading wide cell and skips its continuation.
            if !cell.is_wide_continuation()
                && !(cell.is_wide() && col + 1 >= area.width)
                && !cell.contents().is_empty()
            {
                target.set_symbol(&sanitize_line(cell.contents()));
            }
        }
    }
    if screen.scrollback() > 0 && area.height > 0 {
        frame.buffer_mut().set_stringn(
            area.x,
            area.y,
            format!("↑ {}", screen.scrollback()),
            area.width as usize,
            Style::default().fg(Color::Yellow).bg(Color::Reset),
        );
    } else if focused && !screen.hide_cursor() {
        let (row, col) = screen.cursor_position();
        if row < area.height && col < area.width {
            frame.set_cursor_position((area.x + col, area.y + row));
        }
    }
}

/// Encode the xterm keyboard protocol, including application cursor mode.
pub fn encode_key(key: KeyEvent, application_cursor: bool) -> Vec<u8> {
    use KeyCode::*;
    let modifiers = key.modifiers;
    let parameter = 1
        + u8::from(modifiers.contains(KeyModifiers::SHIFT))
        + 2 * u8::from(modifiers.contains(KeyModifiers::ALT))
        + 4 * u8::from(modifiers.contains(KeyModifiers::CONTROL));
    let csi_final = |last: char, application: bool| {
        if parameter > 1 {
            format!("\x1b[1;{parameter}{last}")
        } else if application {
            format!("\x1bO{last}")
        } else {
            format!("\x1b[{last}")
        }
    };
    let tilde = |number| {
        if parameter > 1 {
            format!("\x1b[{number};{parameter}~")
        } else {
            format!("\x1b[{number}~")
        }
    };
    let sequence = match key.code {
        Up => csi_final('A', application_cursor),
        Down => csi_final('B', application_cursor),
        Right => csi_final('C', application_cursor),
        Left => csi_final('D', application_cursor),
        Home => csi_final('H', application_cursor),
        End => csi_final('F', application_cursor),
        Insert => tilde(2),
        Delete => tilde(3),
        PageUp => tilde(5),
        PageDown => tilde(6),
        F(n @ 1..=4) => csi_final(char::from(b'P' + n - 1), true),
        F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)]),
        BackTab => "\x1b[Z".into(),
        Tab if modifiers.contains(KeyModifiers::SHIFT) => "\x1b[Z".into(),
        _ => {
            let mut bytes = match key.code {
                Char(c) if modifiers.contains(KeyModifiers::CONTROL) => {
                    let control = match c {
                        ' ' | '@' | '2' => 0,
                        'a'..='z' => c as u8 - b'a' + 1,
                        'A'..='Z' => c as u8 - b'A' + 1,
                        '[' | '3' => 27,
                        '\\' | '4' => 28,
                        ']' | '5' => 29,
                        '^' | '6' => 30,
                        '_' | '7' | '/' => 31,
                        '?' | '8' => 127,
                        _ => return Vec::new(),
                    };
                    vec![control]
                }
                Char(c) => c.to_string().into_bytes(),
                Enter => vec![b'\r'],
                Backspace => vec![0x7f],
                Tab => vec![b'\t'],
                Esc => vec![0x1b],
                Null => vec![0],
                _ => return Vec::new(),
            };
            if modifiers.contains(KeyModifiers::ALT) {
                bytes.insert(0, 0x1b);
            }
            return bytes;
        }
    };
    sequence.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    use std::time::{Duration, Instant};

    #[test]
    fn osc7_callbacks_handle_both_terminators_and_semicolons() {
        let cwd = Arc::new(Mutex::new(VecDeque::new()));
        let mut parser = vt100::Parser::new_with_callbacks(
            4,
            80,
            0,
            DirectoryCallbacks {
                cwd: Arc::clone(&cwd),
                replies: Vec::new(),
            },
        );
        for terminator in [b"\x07".as_slice(), b"\x1b\\".as_slice()] {
            parser.process(b"\x1b]7;file://localhost/a%20b");
            parser.process(terminator);
            assert_eq!(cwd.lock().unwrap().pop_front(), Some(PathBuf::from("/a b")));
        }
        parser.process("\x1b]7;file:///á;a;b\x07".as_bytes());
        assert_eq!(
            cwd.lock().unwrap().pop_front(),
            Some(PathBuf::from("/á;a;b"))
        );
        parser.process(b"\x1b]9;file:///ignored\x07\x1b]7;file://remote.invalid/tmp\x07");
        assert!(cwd.lock().unwrap().is_empty());
        parser.process(b"\x1b[0c");
        assert_eq!(parser.callbacks().replies, b"\x1b[?1;2c");
    }

    #[test]
    fn utf8_ctype_only_when_no_utf8_locale_is_set() {
        let some = |v: &str| Some(v.to_string());
        assert!(needs_utf8_ctype(None, None, None));
        assert!(needs_utf8_ctype(None, None, some("")));
        assert!(needs_utf8_ctype(None, None, some("C")));
        assert!(!needs_utf8_ctype(None, None, some("es_MX.UTF-8")));
        assert!(!needs_utf8_ctype(None, some("en_US.utf8"), some("C")));
        assert!(needs_utf8_ctype(None, some("C"), some("es_MX.UTF-8")));
        // An explicit LC_ALL wins and is respected
        assert!(!needs_utf8_ctype(some("C"), None, None));
    }

    fn wait_for_cwd(terminal: &EmbeddedTerminal, expected: &Path) {
        let start = Instant::now();
        let mut reported = None;
        loop {
            if let Some(path) = terminal.take_reported_cwd() {
                if path == expected {
                    return;
                }
                reported = Some(path);
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "Expected {expected:?}, got {reported:?}; screen: {:?}",
                terminal.parser.lock().unwrap().screen().contents()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn check_shell_integration(shell: &str, bash_array: bool, custom_zdotdir: bool) {
        // HOME is per child; parallel tests never mutate the process environment.
        if shell != "bash"
            && !std::process::Command::new(shell)
                .arg("--version")
                .output()
                .is_ok_and(|s| s.status.success())
        {
            eprintln!("Skipping unavailable shell: {shell}");
            return;
        }
        let home = tempfile::tempdir().unwrap();
        let rc_dir = if custom_zdotdir {
            let path = home.path().join("z dot's");
            std::fs::create_dir(&path).unwrap();
            path
        } else {
            home.path().to_path_buf()
        };
        let rc = match shell {
            "bash" => {
                if bash_array {
                    "export TLACUACHE_MARKER=loaded\nPS1='test> '\nPROMPT_COMMAND=('printf array >> hooks')\n"
                } else {
                    "export TLACUACHE_MARKER=loaded\nPS1='test> '\nPROMPT_COMMAND='printf string >> hooks'\n"
                }
            }
            "zsh" => {
                "export TLACUACHE_MARKER=$TLACUACHE_ENV_MARKER\nPROMPT='test> '\nprecmd() { printf zsh >> hooks; }\n"
            }
            _ => concat!(
                "set -gx TLACUACHE_MARKER loaded\nfunction fish_prompt; printf 'test> '; end\n",
                // Simulate a missing hostname command and record accidental calls to it.
                "function hostname; printf called > \"$HOME/hostname-called\"; return 127; end\n",
            ),
        };
        if shell == "zsh" {
            std::fs::write(
                rc_dir.join(".zshenv"),
                "export TLACUACHE_ENV_MARKER=loaded\n",
            )
            .unwrap();
        }
        let rc_file = match shell {
            "bash" => rc_dir.join(".bashrc"),
            "zsh" => rc_dir.join(".zshrc"),
            _ => {
                let config = home.path().join(".config/fish");
                std::fs::create_dir_all(&config).unwrap();
                config.join("config.fish")
            }
        };
        std::fs::write(&rc_file, rc).unwrap();
        let control_path = home.path().join("control\n\x07\x1b");
        std::fs::create_dir(&control_path).unwrap();
        let mut command = CommandBuilder::new(shell);
        command.env("TLACUACHE_CONTROL_PATH", &control_path);
        command.env("HOME", home.path());
        command.env("XDG_CONFIG_HOME", home.path().join(".config"));
        command.env_remove("ZDOTDIR");
        if custom_zdotdir {
            command.env("ZDOTDIR", &rc_dir);
        }
        let mut terminal = EmbeddedTerminal::spawn_command(home.path(), command, 12, 200).unwrap();
        wait_for_cwd(&terminal, home.path());
        assert!(terminal.shell_in_foreground());
        terminal
            .write(b"printf '%s' \"$TLACUACHE_MARKER\" > marker\r")
            .unwrap();
        let start = Instant::now();
        while std::fs::read_to_string(home.path().join("marker"))
            .ok()
            .as_deref()
            != Some("loaded")
        {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{shell}: marker {:?}, screen {:?}",
                std::fs::read_to_string(home.path().join("marker")),
                terminal.parser.lock().unwrap().screen().contents()
            );
            thread::sleep(Duration::from_millis(10));
        }
        let paths = [
            "a b",
            "comilla's",
            "$dólar;por%ciento",
            "-inicial",
            "México",
        ];
        for name in paths {
            let target = home.path().join(name);
            std::fs::create_dir(&target).unwrap();
            terminal.sync_cd(&target).unwrap();
            wait_for_cwd(&terminal, &target);
        }
        // Controls travel through a variable so readline never interprets them as input.
        terminal.write(b"cd \"$TLACUACHE_CONTROL_PATH\"\r").unwrap();
        wait_for_cwd(&terminal, &control_path);
        assert_eq!(std::fs::read_to_string(rc_file).unwrap(), rc);
        if shell == "fish" {
            assert!(!home.path().join("hostname-called").exists());
        }
        if shell != "fish" {
            let expected = if shell == "zsh" {
                "zsh"
            } else if bash_array {
                "array"
            } else {
                "string"
            };
            assert!(
                std::fs::read_to_string(home.path().join("hooks"))
                    .unwrap()
                    .contains(expected)
            );
        }
        let integration = terminal._integration.path().to_path_buf();
        assert!(integration.exists());
        drop(terminal);
        assert!(!integration.exists());
    }

    #[test]
    fn bash_integration_loads_rc_and_preserves_string_prompt_command() {
        check_shell_integration("bash", false, false);
    }

    #[test]
    fn bash_integration_preserves_array_prompt_command() {
        check_shell_integration("bash", true, false);
    }

    #[test]
    fn zsh_integration_loads_user_rc_and_prompt_hooks() {
        check_shell_integration("zsh", false, false);
    }

    #[test]
    fn zsh_integration_restores_custom_zdotdir() {
        check_shell_integration("zsh", false, true);
    }

    #[test]
    fn fish_integration_loads_config_and_reports_cwd() {
        check_shell_integration("fish", false, false);
    }

    #[test]
    fn encodes_xterm_keys() {
        use KeyCode::*;
        let none = KeyModifiers::NONE;
        let ctrl = KeyModifiers::CONTROL;
        let alt = KeyModifiers::ALT;
        let shift = KeyModifiers::SHIFT;
        let cases: &[(KeyCode, KeyModifiers, bool, &[u8])] = &[
            (Char('ñ'), none, false, "ñ".as_bytes()),
            (Char('界'), none, false, "界".as_bytes()),
            (Char('A'), shift, false, b"A"),
            (Char('c'), ctrl, false, b"\x03"),
            (Char('Q'), ctrl | shift, false, b"\x11"),
            (Char(' '), ctrl, false, b"\0"),
            (Char('x'), alt, false, b"\x1bx"),
            (Char('ñ'), alt, false, "\x1bñ".as_bytes()),
            (Char('c'), ctrl | alt, false, b"\x1b\x03"),
            (Char('['), ctrl, false, b"\x1b"),
            (Enter, none, false, b"\r"),
            (Backspace, none, false, b"\x7f"),
            (Tab, none, false, b"\t"),
            (Tab, shift, false, b"\x1b[Z"),
            (BackTab, shift, false, b"\x1b[Z"),
            (Esc, none, false, b"\x1b"),
            (Up, none, false, b"\x1b[A"),
            (Down, none, false, b"\x1b[B"),
            (Right, none, false, b"\x1b[C"),
            (Left, none, false, b"\x1b[D"),
            (Up, none, true, b"\x1bOA"),
            (Down, none, true, b"\x1bOB"),
            (Right, none, true, b"\x1bOC"),
            (Left, none, true, b"\x1bOD"),
            (Right, ctrl, false, b"\x1b[1;5C"),
            (Up, ctrl, true, b"\x1b[1;5A"),
            (Left, alt, true, b"\x1b[1;3D"),
            (Down, shift, false, b"\x1b[1;2B"),
            (Right, ctrl | alt | shift, true, b"\x1b[1;8C"),
            (Home, none, false, b"\x1b[H"),
            (End, none, false, b"\x1b[F"),
            (Home, none, true, b"\x1bOH"),
            (End, ctrl, true, b"\x1b[1;5F"),
            (PageUp, none, false, b"\x1b[5~"),
            (PageDown, none, false, b"\x1b[6~"),
            (Delete, none, false, b"\x1b[3~"),
            (Insert, none, false, b"\x1b[2~"),
            (Delete, shift, false, b"\x1b[3;2~"),
            (F(1), none, false, b"\x1bOP"),
            (F(2), none, false, b"\x1bOQ"),
            (F(3), none, false, b"\x1bOR"),
            (F(4), none, false, b"\x1bOS"),
            (F(5), none, false, b"\x1b[15~"),
            (F(6), none, false, b"\x1b[17~"),
            (F(7), none, false, b"\x1b[18~"),
            (F(8), none, false, b"\x1b[19~"),
            (F(9), none, false, b"\x1b[20~"),
            (F(10), none, false, b"\x1b[21~"),
            (F(11), none, false, b"\x1b[23~"),
            (F(12), none, false, b"\x1b[24~"),
            (F(1), ctrl, false, b"\x1b[1;5P"),
            (F(12), alt, false, b"\x1b[24;3~"),
        ];
        for &(code, modifiers, application, expected) in cases {
            assert_eq!(
                encode_key(KeyEvent::new(code, modifiers), application),
                expected,
                "{code:?} {modifiers:?}"
            );
        }
    }

    fn wait_for(mut condition: impl FnMut() -> bool) {
        let start = Instant::now();
        while !condition() {
            assert!(start.elapsed() < Duration::from_secs(5), "PTY timed out");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn real_pty_runs_shell_in_cwd_resizes_and_exits() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminal = EmbeddedTerminal::spawn(dir.path(), "/bin/sh", 12, 80).unwrap();
        terminal.write(b"echo hola\n").unwrap();
        wait_for(|| {
            terminal
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .lines()
                // dash may print its prompt before the output ("$ hola")
                .any(|line| line.ends_with("hola") && !line.contains("echo"))
        });
        terminal.write(b"printf 'cwd:%s\\n' \"$PWD\"\n").unwrap();
        let expected = format!("cwd:{}", dir.path().display());
        wait_for(|| {
            terminal
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .contains(&expected)
        });
        terminal
            .write(b"printf 'env:%s:%s\\n' \"$TERM\" \"$COLORTERM\"\n")
            .unwrap();
        wait_for(|| {
            terminal
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .contains("env:xterm-256color:truecolor")
        });

        terminal.resize(15, 63).unwrap();
        terminal.resize(15, 63).unwrap();
        assert_eq!(terminal.master.get_size().unwrap().cols, 63);
        assert_eq!(terminal.parser.lock().unwrap().screen().size(), (15, 63));
        terminal.write(b"stty size\n").unwrap();
        wait_for(|| {
            terminal
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .contains("15 63")
        });
        terminal.write(b"exit\n").unwrap();
        wait_for(|| terminal.has_exited());
        assert!(terminal.child.try_wait().unwrap().is_some());
    }

    #[test]
    fn drop_kills_and_reaps_the_shell_with_a_bounded_reader_shutdown() {
        let dir = tempfile::tempdir().unwrap();
        let terminal = EmbeddedTerminal::spawn(dir.path(), "/bin/sh", 4, 40).unwrap();
        let pid = terminal.child.process_id().unwrap() as i32;
        let start = Instant::now();
        drop(terminal);
        assert!(start.elapsed() < Duration::from_secs(2));
        // SAFETY: kill with signal 0 only checks whether this process still exists.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
    }

    #[test]
    fn paste_uses_the_shells_bracketed_paste_mode() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminal = EmbeddedTerminal::spawn(dir.path(), "/bin/sh", 8, 100).unwrap();
        terminal
            .write(b"stty -echo -icanon min 1 time 0; printf '\\033[?2004h'; od -An -tx1 -N 16\n")
            .unwrap();
        wait_for(|| terminal.parser.lock().unwrap().screen().bracketed_paste());
        terminal.paste("hola").unwrap();
        wait_for(|| {
            terminal
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .contains("1b 5b 32 30 30 7e 68 6f 6c 61 1b 5b 32 30 31 7e")
        });
    }

    #[test]
    fn drop_does_not_wait_for_eof_when_another_handle_keeps_the_slave_open() {
        use std::os::unix::fs::OpenOptionsExt;

        let dir = tempfile::tempdir().unwrap();
        let terminal = EmbeddedTerminal::spawn(dir.path(), "/bin/sh", 8, 80).unwrap();
        // Model an inherited slave descriptor without leaving an orphan process in the test.
        let slave = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY)
            .open(terminal.master.tty_name().unwrap())
            .unwrap();
        let start = Instant::now();
        drop(terminal);
        assert!(start.elapsed() < Duration::from_secs(2));
        drop(slave);
    }

    #[test]
    fn renders_colors_attributes_wide_cells_and_clips_output() {
        let mut parser = vt100::Parser::new(3, 12, 1000);
        parser.process(b"\x1b[31;44;1;3;4;7mX\x1b[0m\x1b[38;2;1;2;3;48;5;200mY\x1b[0m");
        parser.process("界e\u{301}".as_bytes());
        let mut terminal = Terminal::new(TestBackend::new(16, 7)).unwrap();
        terminal
            .draw(|frame| render_screen(parser.screen(), frame, Rect::new(2, 2, 12, 3), true))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let first = &buffer[(2, 2)];
        assert_eq!(first.symbol(), "X");
        assert_eq!(first.fg, Color::Indexed(1));
        assert_eq!(first.bg, Color::Indexed(4));
        assert_eq!(
            first.modifier,
            Modifier::BOLD | Modifier::ITALIC | Modifier::UNDERLINED | Modifier::REVERSED
        );
        assert_eq!(buffer[(3, 2)].fg, Color::Rgb(1, 2, 3));
        assert_eq!(buffer[(3, 2)].bg, Color::Indexed(200));
        assert_eq!(buffer[(4, 2)].symbol(), "界");
        assert_eq!(buffer[(6, 2)].symbol(), "e\u{301}");
        assert_eq!(buffer[(6, 2)].fg, Color::Reset);
        assert_eq!(terminal.get_cursor_position().unwrap(), (7, 2).into());

        parser.process(b"\x1b[2J\x1b[999;999HOUTSIDE\x1b]0;title\x07");
        terminal
            .draw(|frame| render_screen(parser.screen(), frame, Rect::new(2, 2, 5, 2), false))
            .unwrap();
        for y in 0..7 {
            for x in 0..16 {
                if !Rect::new(2, 2, 5, 2).contains((x, y).into()) {
                    assert_eq!(terminal.backend().buffer()[(x, y)].symbol(), " ");
                }
            }
        }
        // A clipped wide glyph must never overwrite the panel next to the terminal.
        let mut wide = vt100::Parser::new(1, 4, 0);
        wide.process("ab界".as_bytes());
        terminal
            .draw(|frame| render_screen(wide.screen(), frame, Rect::new(2, 2, 3, 1), true))
            .unwrap();
        assert_eq!(terminal.backend().buffer()[(4, 2)].symbol(), " ");
        assert_eq!(terminal.backend().buffer()[(5, 2)].symbol(), " ");
        use ratatui::backend::Backend;
        terminal.backend_mut().set_cursor_position((15, 6)).unwrap();
        wide.process(b"\x1b[?25l");
        terminal
            .draw(|frame| render_screen(wide.screen(), frame, Rect::new(2, 2, 4, 1), true))
            .unwrap();
        assert_eq!(terminal.get_cursor_position().unwrap(), (15, 6).into());
        terminal
            .draw(|frame| render_screen(parser.screen(), frame, Rect::new(0, 0, 0, 0), true))
            .unwrap();
    }

    #[test]
    fn scrollback_and_alternate_screen_preserve_terminal_modes() {
        let dir = tempfile::tempdir().unwrap();
        let mut terminal = EmbeddedTerminal::spawn(dir.path(), "/bin/sh", 4, 40).unwrap();
        terminal.write(b"printf 'ready\\n'\n").unwrap();
        wait_for(|| {
            terminal
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .lines()
                // dash (Debian's /bin/sh) prints its prompt after echoing the
                // typed-ahead command, so the output reads "# ready"
                .any(|l| l.ends_with("ready"))
        });
        {
            let mut parser = terminal.parser.lock().unwrap();
            parser.process(b"\x1b[2J\x1b[Hone\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\n");
        }
        terminal.scroll(true);
        assert_eq!(terminal.parser.lock().unwrap().screen().scrollback(), 2);
        let mut backend = Terminal::new(TestBackend::new(40, 4)).unwrap();
        let frame = backend
            .draw(|frame| terminal.render(frame, frame.area(), true))
            .unwrap();
        assert!(frame.buffer[(0, 0)].symbol().contains('↑'));
        terminal.scroll(false);
        assert_eq!(terminal.parser.lock().unwrap().screen().scrollback(), 0);
        terminal.scroll(true);
        terminal
            .send_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE))
            .unwrap();
        assert_eq!(terminal.parser.lock().unwrap().screen().scrollback(), 0);
        let mut parser = terminal.parser.lock().unwrap();
        let original = parser.screen().contents();
        parser.process(b"\x1b[?1049h\x1b[Halternate\x1b[?1h\x1b[?2004h\x1b[?25l");
        assert!(parser.screen().contents().contains("alternate"));
        assert!(parser.screen().application_cursor());
        assert!(parser.screen().bracketed_paste());
        assert!(parser.screen().hide_cursor());
        parser.process(b"\x1b[?1049l");
        assert_eq!(parser.screen().contents(), original);
    }
}
