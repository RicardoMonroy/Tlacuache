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
    io::{Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};
use tlacuache_tui_core::preview::text::sanitize_line;

pub struct EmbeddedTerminal {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    parser: Arc<Mutex<vt100::Parser>>,
    exited: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    size: (u16, u16),
}

impl EmbeddedTerminal {
    pub fn spawn(cwd: &Path, shell: &str, rows: u16, cols: u16) -> Result<Self> {
        let (rows, cols) = (rows.max(1), cols.max(1));
        let pair = native_pty_system().openpty(pty_size(rows, cols))?;
        let shell = if shell.is_empty() {
            std::env::var_os("SHELL")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "/bin/bash".into())
        } else {
            shell.into()
        };
        let mut command = CommandBuilder::new(shell);
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let fd = pair
            .master
            .as_raw_fd()
            .context("El PTY no permite leer su descriptor")?;
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);

        let mut terminal = Self {
            master: pair.master,
            writer,
            child,
            parser: Arc::new(Mutex::new(vt100::Parser::new(rows, cols, 1000))),
            exited: Arc::new(AtomicBool::new(false)),
            stopping: Arc::new(AtomicBool::new(false)),
            reader: None,
            size: (rows, cols),
        };
        let parser = Arc::clone(&terminal.parser);
        let exited = Arc::clone(&terminal.exited);
        let stopping = Arc::clone(&terminal.stopping);
        terminal.reader = Some(thread::Builder::new().name("terminal-reader".into()).spawn(move || {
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
                    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    break;
                }
                match reader.read(&mut bytes) {
                    Ok(0) => break,
                    Ok(len) => {
                        let Ok(mut parser) = parser.lock() else { break };
                        parser.process(&bytes[..len]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            exited.store(true, Ordering::Release);
        })?);
        Ok(terminal)
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.writer.write_all(bytes)?;
        self.writer.flush()?;
        Ok(())
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        let size = (rows.max(1), cols.max(1));
        if self.size != size {
            self.master.resize(pty_size(size.0, size.1))?;
            self.parser.lock().unwrap().screen_mut().set_size(size.0, size.1);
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
            let Some(cell) = screen.cell(row, col) else { continue };
            let mut style = Style::default().fg(color(cell.fgcolor())).bg(color(cell.bgcolor()));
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
            if !cell.is_wide_continuation() && !(cell.is_wide() && col + 1 >= area.width) && !cell.contents().is_empty()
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
                .any(|line| line == "hola")
        });
        terminal.write(b"printf 'cwd:%s\\n' \"$PWD\"\n").unwrap();
        let expected = format!("cwd:{}", dir.path().display());
        wait_for(|| terminal.parser.lock().unwrap().screen().contents().contains(&expected));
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
        wait_for(|| terminal.parser.lock().unwrap().screen().contents().contains("15 63"));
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
        assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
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
                .any(|l| l == "ready")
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
