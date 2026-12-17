//! File clipboard (Ctrl+C / Ctrl+X / Ctrl+V) and a best-effort bridge to the
//! system clipboard through `wl-copy`/`wl-paste`, `xclip` or `xsel`.
//!
//! Paths travel as `text/uri-list` (RFC 2483): one `file://` URI per line.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Entries copied or cut, waiting to be pasted
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileClipboard {
    pub paths: Vec<PathBuf>,
    /// Cut: pasting moves the entries and empties the clipboard
    pub cut: bool,
}

/// Command-line tool that reaches the system clipboard
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemTool {
    WlClipboard,
    Xclip,
    Xsel,
}

impl SystemTool {
    /// Program and arguments that read the clipboard contents from stdin
    fn copy_command(self) -> (&'static str, &'static [&'static str]) {
        match self {
            SystemTool::WlClipboard => ("wl-copy", &["--type", "text/uri-list"]),
            SystemTool::Xclip => (
                "xclip",
                &["-selection", "clipboard", "-t", "text/uri-list", "-i"],
            ),
            // xsel has no targets: the list goes as plain text
            SystemTool::Xsel => ("xsel", &["--clipboard", "--input"]),
        }
    }

    /// Program and arguments that print the clipboard contents
    fn paste_command(self) -> (&'static str, &'static [&'static str]) {
        match self {
            SystemTool::WlClipboard => ("wl-paste", &["--no-newline", "--type", "text/uri-list"]),
            SystemTool::Xclip => (
                "xclip",
                &["-selection", "clipboard", "-t", "text/uri-list", "-o"],
            ),
            SystemTool::Xsel => ("xsel", &["--clipboard", "--output"]),
        }
    }
}

/// Pick the tool for the session: Wayland first, then X11; `has` says
/// whether a program is installed
pub fn pick_tool(wayland: bool, x11: bool, has: impl Fn(&str) -> bool) -> Option<SystemTool> {
    if wayland && has("wl-copy") {
        Some(SystemTool::WlClipboard)
    } else if x11 && has("xclip") {
        Some(SystemTool::Xclip)
    } else if x11 && has("xsel") {
        Some(SystemTool::Xsel)
    } else {
        None
    }
}

/// The tool for this session, from `WAYLAND_DISPLAY`, `DISPLAY` and `PATH`
pub fn system_tool() -> Option<SystemTool> {
    let set = |var| std::env::var_os(var).is_some_and(|v| !v.is_empty());
    pick_tool(set("WAYLAND_DISPLAY"), set("DISPLAY"), in_path)
}

fn in_path(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            dir.join(program)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    })
}

/// Write `paths` to the system clipboard in a background thread
pub fn write_system(tool: SystemTool, paths: &[PathBuf]) {
    let text = to_uri_list(paths);
    let (program, args) = tool.copy_command();
    std::thread::spawn(move || {
        let child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    });
}

/// Existing local paths in the system clipboard; gives up after `timeout`
pub fn read_system(tool: SystemTool, timeout: Duration) -> Vec<PathBuf> {
    let (program, args) = tool.paste_command();
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    let Some(mut stdout) = child.stdout.take() else {
        return Vec::new();
    };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let text = rx.recv_timeout(timeout).unwrap_or_default();
    // Reap the child off the UI thread; kill it if it is still hanging
    std::thread::spawn(move || {
        let _ = child.kill();
        let _ = child.wait();
    });
    parse_uri_list(&text)
        .into_iter()
        .filter(|p| p.exists())
        .collect()
}

/// `paths` as a `text/uri-list` (CRLF line ends, percent-encoded)
pub fn to_uri_list(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| format!("file://{}\r\n", percent_encode(p)))
        .collect()
}

/// Local paths of the `file://` URIs in a `text/uri-list`; comments, other
/// schemes and remote hosts are ignored
pub fn parse_uri_list(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let rest = line.strip_prefix("file://")?;
            // file:///path, file://localhost/path
            let path = if rest.starts_with('/') {
                rest
            } else {
                rest.strip_prefix("localhost")?
            };
            path.starts_with('/').then(|| percent_decode(path))
        })
        .collect()
}

fn percent_encode(path: &Path) -> String {
    let mut out = String::new();
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn percent_decode(s: &str) -> PathBuf {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    PathBuf::from(OsString::from_vec(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_uri_list() {
        let text = "# copied by some app\r\nfile:///home/a%20b/%C3%B1.txt\r\n\
                    file://localhost/etc/hosts\nhttps://example.com/x\n\
                    file://otra-maquina/srv/x\nfile:///tmp/100%\n\n";
        assert_eq!(
            parse_uri_list(text),
            vec![
                PathBuf::from("/home/a b/ñ.txt"),
                PathBuf::from("/etc/hosts"),
                PathBuf::from("/tmp/100%")
            ]
        );
    }

    #[test]
    fn test_uri_list_round_trip() {
        let paths = vec![PathBuf::from("/tmp/a b/ñ#1.txt"), PathBuf::from("/x/100%")];
        let text = to_uri_list(&paths);
        assert!(text.starts_with("file:///tmp/a%20b/%C3%B1%231.txt\r\nfile:///x/100%25\r\n"));
        assert_eq!(parse_uri_list(&text), paths);
    }

    #[test]
    fn test_pick_tool() {
        let all = |_: &str| true;
        let only = |name: &'static str| move |p: &str| p == name;
        assert_eq!(pick_tool(true, true, all), Some(SystemTool::WlClipboard));
        assert_eq!(
            pick_tool(true, true, only("xclip")),
            Some(SystemTool::Xclip)
        );
        assert_eq!(pick_tool(false, true, all), Some(SystemTool::Xclip));
        assert_eq!(pick_tool(false, true, only("xsel")), Some(SystemTool::Xsel));
        assert_eq!(pick_tool(true, false, only("xclip")), None);
        assert_eq!(pick_tool(false, false, all), None);
        assert_eq!(pick_tool(true, true, |_| false), None);
    }
}
