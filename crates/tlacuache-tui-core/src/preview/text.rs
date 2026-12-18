//! Text preview with size limits, binary detection and sanitizing

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Bytes inspected to decide whether a file is binary
const SNIFF_BYTES: usize = 8192;
/// Tab stop width used when expanding tabs
const TAB_WIDTH: usize = 4;

/// Loaded text ready for display
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPreview {
    /// Sanitized lines (tabs expanded, control characters replaced)
    pub lines: Vec<String>,
    /// Whether the file has more content than was loaded
    pub truncated: bool,
}

/// What the preview pane should show for a path
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewContent {
    /// Text file contents
    Text(TextPreview),
    /// Zero-length file
    Empty,
    /// File that does not look like text
    Binary,
    /// Directory: number of entries and the first names (directories first)
    Directory {
        total: usize,
        sample: Vec<(String, bool)>,
    },
    /// Anything that could not be read
    Error(String),
}

/// Load a preview for `path`, reading at most `max_bytes` bytes and keeping at
/// most `max_lines` lines (or directory entries).
pub fn load_preview(
    path: &Path,
    max_bytes: usize,
    max_lines: usize,
    show_hidden: bool,
) -> PreviewContent {
    let metadata = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => return PreviewContent::Error(e.to_string()),
    };

    if metadata.is_dir() {
        return load_directory(path, max_lines, show_hidden);
    }
    if !metadata.is_file() {
        return PreviewContent::Binary;
    }
    if metadata.len() == 0 {
        return PreviewContent::Empty;
    }

    let mut bytes = Vec::with_capacity((metadata.len() as usize).min(max_bytes));
    let read = File::open(path).and_then(|f| f.take(max_bytes as u64).read_to_end(&mut bytes));
    if let Err(e) = read {
        return PreviewContent::Error(e.to_string());
    }

    if looks_binary(&bytes) {
        return PreviewContent::Binary;
    }

    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<String> = text
        .lines()
        .take(max_lines + 1)
        .map(sanitize_line)
        .collect();
    let truncated = lines.len() > max_lines || metadata.len() > bytes.len() as u64;
    lines.truncate(max_lines);

    PreviewContent::Text(TextPreview { lines, truncated })
}

/// A file is treated as binary if it has a NUL byte or too many invalid UTF-8
/// sequences in its first bytes.
pub(crate) fn looks_binary(bytes: &[u8]) -> bool {
    let sniff = &bytes[..bytes.len().min(SNIFF_BYTES)];
    if sniff.contains(&0) {
        return true;
    }
    let text = String::from_utf8_lossy(sniff);
    let total = text.chars().count().max(1);
    let invalid = text
        .chars()
        .filter(|&c| c == char::REPLACEMENT_CHARACTER)
        .count();
    // A cut multi-byte character at the end of the sample is not a sign of binary
    invalid > 1 && invalid * 10 > total
}

/// Expand tabs and replace control characters so the text cannot emit
/// terminal escape sequences or break the layout.
pub fn sanitize_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut column = 0;
    for c in line.chars() {
        match c {
            '\t' => {
                let spaces = TAB_WIDTH - column % TAB_WIDTH;
                out.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            }
            '\r' => {}
            c if c.is_control() => {
                out.push(char::REPLACEMENT_CHARACTER);
                column += 1;
            }
            c => {
                out.push(c);
                column += 1;
            }
        }
    }
    out
}

fn load_directory(path: &Path, max_entries: usize, show_hidden: bool) -> PreviewContent {
    let read_dir = match std::fs::read_dir(path) {
        Ok(r) => r,
        Err(e) => return PreviewContent::Error(e.to_string()),
    };

    let mut entries: Vec<(String, bool)> = read_dir
        .flatten()
        .map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let is_dir = e.path().is_dir();
            (name, is_dir)
        })
        .filter(|(name, _)| show_hidden || !name.starts_with('.'))
        .collect();

    let total = entries.len();
    entries.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| tlacuache_core::sort::natural_cmp(&a.0, &b.0))
    });
    entries.truncate(max_entries);
    let sample = entries
        .into_iter()
        .map(|(name, is_dir)| (sanitize_line(&name), is_dir))
        .collect();

    PreviewContent::Directory { total, sample }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_text_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        fs::write(&path, "uno\ndos\r\ntres").unwrap();
        let PreviewContent::Text(t) = load_preview(&path, 1024, 100, false) else {
            panic!()
        };
        assert_eq!(t.lines, ["uno", "dos", "tres"]);
        assert!(!t.truncated);
    }

    #[test]
    fn test_truncated_by_lines_and_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        fs::write(&path, "1\n2\n3\n4\n").unwrap();
        let PreviewContent::Text(t) = load_preview(&path, 1024, 2, false) else {
            panic!()
        };
        assert_eq!(t.lines, ["1", "2"]);
        assert!(t.truncated);

        let PreviewContent::Text(t) = load_preview(&path, 3, 100, false) else {
            panic!()
        };
        assert_eq!(t.lines, ["1", "2"]);
        assert!(t.truncated);
    }

    #[test]
    fn test_binary_and_empty() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("a.bin");
        fs::write(&bin, [0x7f, b'E', b'L', b'F', 0, 1, 2]).unwrap();
        assert_eq!(load_preview(&bin, 1024, 10, false), PreviewContent::Binary);

        let latin1 = dir.path().join("b.bin");
        fs::write(&latin1, [0xff, 0xfe, 0xfa, 0xfb, b'a', 0xfc, 0xfd]).unwrap();
        assert_eq!(
            load_preview(&latin1, 1024, 10, false),
            PreviewContent::Binary
        );

        let empty = dir.path().join("vacio");
        fs::write(&empty, "").unwrap();
        assert_eq!(load_preview(&empty, 1024, 10, false), PreviewContent::Empty);
    }

    #[test]
    fn test_utf8_cut_at_limit_is_still_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        fs::write(&path, "año").unwrap();
        // Cut in the middle of 'ñ'
        let PreviewContent::Text(t) = load_preview(&path, 2, 10, false) else {
            panic!()
        };
        assert!(t.truncated);
    }

    #[test]
    fn test_sanitize_line() {
        assert_eq!(sanitize_line("a\tb"), "a   b");
        assert_eq!(sanitize_line("\tx"), "    x");
        assert_eq!(sanitize_line("\x1b[31mrojo"), "\u{FFFD}[31mrojo");
    }

    #[test]
    fn test_directory() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("b10.txt"), "").unwrap();
        fs::write(dir.path().join("b2.txt"), "").unwrap();
        fs::write(dir.path().join(".oculto"), "").unwrap();
        fs::create_dir(dir.path().join("zeta")).unwrap();

        let PreviewContent::Directory { total, sample } = load_preview(dir.path(), 0, 10, false)
        else {
            panic!()
        };
        assert_eq!(total, 3);
        assert_eq!(
            sample,
            [
                ("zeta".to_string(), true),
                ("b2.txt".to_string(), false),
                ("b10.txt".to_string(), false)
            ]
        );

        let PreviewContent::Directory { total, sample } = load_preview(dir.path(), 0, 1, true)
        else {
            panic!()
        };
        assert_eq!(total, 4);
        assert_eq!(sample.len(), 1);
    }

    #[test]
    fn test_missing_file() {
        assert!(matches!(
            load_preview(Path::new("/no/existe/nada"), 10, 10, false),
            PreviewContent::Error(_)
        ));
    }
}
