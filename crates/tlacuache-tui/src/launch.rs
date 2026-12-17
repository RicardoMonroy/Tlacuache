//! Launching external programs (the default app for a file, a terminal
//! emulator) detached from the TUI

use std::io;
use std::path::Path;
use std::process::Command;

/// Terminal emulators tried, in order, when `$TERMINAL` is not set
const TERMINALS: &[&str] = &[
    "xdg-terminal-exec",
    "kitty",
    "alacritty",
    "foot",
    "ghostty",
    "wezterm",
    "gnome-terminal",
    "konsole",
    "xterm",
];

/// Open `path` with the desktop's default application
pub fn open_with_default_app(path: &Path) -> io::Result<()> {
    let mut command = Command::new("xdg-open");
    command.arg(path);
    spawn_detached(command)
}

/// Open the user's terminal emulator in `dir`
pub fn open_terminal_in(dir: &Path) -> Result<(), String> {
    let terminal_env = std::env::var("TERMINAL").ok();
    let program = terminal_program(terminal_env.as_deref(), in_path)
        .ok_or("No se encontró un emulador de terminal (define $TERMINAL)")?;
    let mut parts = program.split_whitespace();
    let mut command = Command::new(parts.next().unwrap_or_default());
    command.args(parts).current_dir(dir);
    spawn_detached(command).map_err(|e| format!("No se pudo abrir «{}»: {}", program, e))
}

/// `$TERMINAL` (it may include arguments) or the first known emulator for
/// which `exists` is true
pub fn terminal_program(
    terminal_env: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> Option<String> {
    terminal_env
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .or_else(|| {
            TERMINALS
                .iter()
                .find(|name| exists(name))
                .map(|name| name.to_string())
        })
}

fn in_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
}

/// Start `command` in its own process group with no stdio, so it outlives
/// the TUI and cannot draw over it; a thread reaps it to avoid zombies
#[cfg(not(test))]
fn spawn_detached(mut command: Command) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Tests never start programs: they only record what would run
#[cfg(test)]
fn spawn_detached(command: Command) -> io::Result<()> {
    let line = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|s| s.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    LAUNCHED.with(|l| l.borrow_mut().push(line));
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Commands "launched" by this test thread
    pub static LAUNCHED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_env_wins_and_may_have_arguments() {
        assert_eq!(
            terminal_program(Some("kitty -1"), |_| false).as_deref(),
            Some("kitty -1")
        );
        assert_eq!(
            terminal_program(Some("  "), |n| n == "foot").as_deref(),
            Some("foot")
        );
    }

    #[test]
    fn first_installed_emulator_is_used() {
        assert_eq!(
            terminal_program(None, |n| n == "foot" || n == "xterm").as_deref(),
            Some("foot")
        );
        assert_eq!(terminal_program(None, |_| false), None);
    }

    #[test]
    fn opening_records_the_command_instead_of_running_it() {
        open_with_default_app(Path::new("/tmp/a b.pdf")).unwrap();
        LAUNCHED.with(|l| assert_eq!(l.borrow().last().unwrap(), "xdg-open /tmp/a b.pdf"));
    }
}
