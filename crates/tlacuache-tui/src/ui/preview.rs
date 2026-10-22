//! Preview pane: loads the selected entry in a background thread (debounced)
//! and renders text with syntax highlighting.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};
use syntect::easy::HighlightLines;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::SyntaxSet;
use crate::ui::tab_page::count_label;
use crate::ui::theme::fg;
use tlacuache_tui_core::theme::Theme as UiTheme;
use tlacuache_tui_core::entry::FileType;
use tlacuache_tui_core::fs::format_bytes;
use tlacuache_tui_core::preview::{load_preview, PreviewContent};

/// Wait this long after the selection changes before loading
const DEBOUNCE: Duration = Duration::from_millis(120);
/// Maximum lines (or directory entries) kept for display
const MAX_LINES: usize = 500;
/// Theme used until preview colors are derived from the UI theme
const SYNTAX_THEME: &str = "base16-ocean.dark";

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_nonewlines)
}

fn syntax_theme() -> &'static Theme {
    static THEME: OnceLock<Theme> = OnceLock::new();
    THEME.get_or_init(|| {
        let mut themes = ThemeSet::load_defaults().themes;
        themes.remove(SYNTAX_THEME).unwrap_or_default()
    })
}

/// Preview ready to draw
#[derive(Clone)]
struct Rendered {
    lines: Vec<Line<'static>>,
    /// Shown at the end, e.g. "[truncado]"
    footer: Option<String>,
    /// Syntax name, e.g. "Rust"
    syntax: Option<String>,
}

struct LoadResult {
    generation: u64,
    path: PathBuf,
    rendered: Rendered,
}

/// What a request is for: the path and whether hidden entries count
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    path: PathBuf,
    show_hidden: bool,
}

/// Preview state of a tab
pub struct PreviewPane {
    /// Entry currently selected
    target: Option<Target>,
    /// When `target` last changed
    changed_at: Instant,
    /// Target whose load was started
    requested: Option<Target>,
    /// Incremented per request; stale results are dropped
    generation: u64,
    rx: Option<Receiver<LoadResult>>,
    current: Option<(PathBuf, Rendered)>,
    /// Latest `generation`, read by workers to stop a stale folder-size walk
    latest: Arc<AtomicU64>,
}

impl Default for PreviewPane {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewPane {
    pub fn new() -> Self {
        Self {
            target: None,
            changed_at: Instant::now(),
            requested: None,
            generation: 0,
            rx: None,
            current: None,
            latest: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Forget loaded content so the selection is loaded again (e.g. after a reload)
    pub fn invalidate(&mut self) {
        self.requested = None;
    }

    /// Set the selected entry, poll the background load and start a new one when due
    fn update(&mut self, path: Option<&Path>, show_hidden: bool, max_bytes: usize, theme: &UiTheme) {
        let target = path.map(|p| Target { path: p.to_path_buf(), show_hidden });
        if target != self.target {
            self.target = target;
            self.changed_at = Instant::now();
        }

        if let Some(rx) = &self.rx {
            while let Ok(result) = rx.try_recv() {
                if result.generation == self.generation {
                    self.current = Some((result.path, result.rendered));
                }
            }
        }

        let due = self.changed_at.elapsed() >= DEBOUNCE;
        if due && self.target.is_some() && self.target != self.requested {
            let target = self.target.clone().unwrap();
            self.generation += 1;
            let generation = self.generation;
            self.latest.store(generation, Ordering::Relaxed);
            let latest = Arc::clone(&self.latest);
            let (tx, rx) = mpsc::channel();
            let theme = theme.clone();
            self.rx = Some(rx);
            self.requested = Some(target.clone());
            std::thread::spawn(move || {
                let content = load_preview(&target.path, max_bytes, MAX_LINES, target.show_hidden);
                let is_dir = matches!(content, PreviewContent::Directory { .. });
                let rendered = render_content(&target.path, content, &theme);
                if !is_dir {
                    let _ = tx.send(LoadResult { generation, path: target.path, rendered });
                    return;
                }
                // Show the listing at once, then the total size when the walk ends
                let with_footer = |extra: &str| {
                    let mut r = rendered.clone();
                    r.footer = Some(format!("{} · {}", r.footer.as_deref().unwrap_or_default(), extra));
                    r
                };
                let calculating = with_footer("calculando tamaño…");
                if tx.send(LoadResult { generation, path: target.path.clone(), rendered: calculating }).is_err() {
                    return;
                }
                let stale = || latest.load(Ordering::Relaxed) != generation;
                if let Some((bytes, files)) = folder_size(&target.path, &stale) {
                    let label = if files == 1 { "1 archivo".to_string() } else { format!("{} archivos", files) };
                    let rendered = with_footer(&format!("{} · {}", label, format_bytes(bytes)));
                    let _ = tx.send(LoadResult { generation, path: target.path, rendered });
                }
            });
        }
    }

    /// Draw the preview of `path` (the selected entry)
    pub fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        path: Option<&Path>,
        show_hidden: bool,
        max_bytes: usize,
        theme: &UiTheme,
    ) {
        self.update(path, show_hidden, max_bytes, theme);
        let dim = fg(theme.foreground_inactive);

        let Some(path) = path else {
            frame.render_widget(Paragraph::new(Span::styled("Nada seleccionado", dim)), area);
            return;
        };
        let Some((_, rendered)) = self.current.as_ref().filter(|(p, _)| p == path) else {
            // Still debouncing or loading: show nothing rather than the previous file
            return;
        };

        let mut lines: Vec<Line> = rendered.lines.iter().take(area.height as usize).cloned().collect();
        let footer = match (&rendered.syntax, &rendered.footer) {
            (Some(s), Some(f)) => Some(format!("{} · {}", s, f)),
            (Some(s), None) => Some(s.clone()),
            (None, f) => f.clone(),
        };
        // Reserve the last row for the footer when the content fills the area
        if let Some(footer) = footer {
            if lines.len() >= area.height as usize && area.height > 1 {
                lines.truncate(area.height as usize - 1);
            }
            if lines.len() < area.height as usize {
                lines.push(Line::from(Span::styled(footer, dim.add_modifier(Modifier::ITALIC))));
            }
        }
        frame.render_widget(Paragraph::new(lines), area);
    }
}

/// Total bytes and files under `dir` (symlinks not followed); `None` if
/// `stop` turns true before the walk ends
fn folder_size(dir: &Path, stop: &dyn Fn() -> bool) -> Option<(u64, usize)> {
    let mut total = (0, 0);
    let mut pending = vec![dir.to_path_buf()];
    while let Some(path) = pending.pop() {
        if stop() {
            return None;
        }
        let Ok(entries) = std::fs::read_dir(&path) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.path().symlink_metadata() else { continue };
            if meta.is_dir() {
                pending.push(entry.path());
            } else {
                total.0 += if meta.is_file() { meta.len() } else { 0 };
                total.1 += 1;
            }
        }
    }
    Some(total)
}

/// Turn loaded content into styled lines (runs in the worker thread)
fn render_content(path: &Path, content: PreviewContent, theme: &UiTheme) -> Rendered {
    let dim = fg(theme.foreground_inactive);
    let message = |text: String, style: Style| Rendered {
        lines: vec![Line::from(Span::styled(text, style))],
        footer: None,
        syntax: None,
    };

    match content {
        PreviewContent::Text(text) => {
            let footer = text.truncated.then(|| "[truncado]".to_string());
            let (lines, syntax) = highlight(path, &text.lines);
            Rendered { lines, footer, syntax }
        }
        PreviewContent::Empty => message("(archivo vacío)".to_string(), dim),
        PreviewContent::Binary => message("Archivo binario: sin vista previa".to_string(), dim),
        PreviewContent::Error(e) => message(format!("No se pudo leer: {}", e), fg(theme.colors.error)),
        PreviewContent::Directory { total, sample } => {
            let dir_style = fg(theme.files.directory).add_modifier(Modifier::BOLD);
            let mut lines: Vec<Line> = sample
                .into_iter()
                .map(|(name, is_dir)| {
                    let (icon, style) = if is_dir {
                        (FileType::Directory.icon(), dir_style)
                    } else {
                        (FileType::File.icon(), Style::default())
                    };
                    Line::from(Span::styled(format!("{} {}", icon, name), style))
                })
                .collect();
            if lines.is_empty() {
                lines.push(Line::from(Span::styled("(carpeta vacía)", dim)));
            }
            Rendered { lines, footer: Some(count_label(total)), syntax: None }
        }
    }
}

/// Highlight lines with syntect; plain text when no syntax matches
fn highlight(path: &Path, lines: &[String]) -> (Vec<Line<'static>>, Option<String>) {
    let set = syntax_set();
    let syntax = set
        .find_syntax_for_file(path)
        .ok()
        .flatten()
        .or_else(|| lines.first().and_then(|l| set.find_syntax_by_first_line(l)));

    let Some(syntax) = syntax.filter(|s| s.name != "Plain Text") else {
        return (lines.iter().map(|l| Line::from(l.clone())).collect(), None);
    };

    let mut highlighter = HighlightLines::new(syntax, syntax_theme());
    let styled = lines
        .iter()
        .map(|line| match highlighter.highlight_line(line, set) {
            Ok(ranges) => Line::from(
                ranges
                    .into_iter()
                    .map(|(style, text)| {
                        let fg = style.foreground;
                        Span::styled(text.to_string(), Style::default().fg(Color::Rgb(fg.r, fg.g, fg.b)))
                    })
                    .collect::<Vec<_>>(),
            ),
            Err(_) => Line::from(line.clone()),
        })
        .collect();
    (styled, Some(syntax.name.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_highlight_detects_rust() {
        let (lines, syntax) = highlight(Path::new("main.rs"), &["fn main() {}".to_string()]);
        assert_eq!(syntax.as_deref(), Some("Rust"));
        assert!(lines[0].spans.len() > 1);
    }

    #[test]
    fn test_plain_text_has_no_syntax() {
        let (lines, syntax) = highlight(Path::new("notas.txt"), &["hola".to_string()]);
        assert_eq!(syntax, None);
        assert_eq!(lines[0].spans[0].content, "hola");
    }

    #[test]
    fn folder_size_counts_nested_files_and_stops_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("a"), "123").unwrap();
        std::fs::write(dir.path().join("sub/b"), "45").unwrap();
        std::os::unix::fs::symlink("/", dir.path().join("raiz")).unwrap();
        // The symlink counts as an entry, but `/` is not walked
        assert_eq!(folder_size(dir.path(), &|| false), Some((5, 3)));
        assert_eq!(folder_size(dir.path(), &|| true), None);
    }

    #[test]
    fn folder_preview_shows_the_total_size() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), "123").unwrap();
        let mut pane = PreviewPane::new();
        let theme = UiTheme::default();
        pane.update(Some(dir.path()), false, 1024, &theme);
        std::thread::sleep(DEBOUNCE);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            pane.update(Some(dir.path()), false, 1024, &theme);
            let footer = pane.current.as_ref().and_then(|(_, r)| r.footer.clone()).unwrap_or_default();
            if footer.contains("1 archivo · 3 B") {
                assert!(footer.starts_with("1 elemento"), "{footer}");
                break;
            }
            assert!(Instant::now() < deadline, "footer: {footer}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn test_loads_after_debounce() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "hola").unwrap();

        let mut pane = PreviewPane::new();
        pane.update(Some(&path), false, 1024, &UiTheme::default());
        assert!(pane.requested.is_none(), "should wait for the debounce");

        std::thread::sleep(DEBOUNCE);
        pane.update(Some(&path), false, 1024, &UiTheme::default());
        assert!(pane.requested.is_some());

        let deadline = Instant::now() + Duration::from_secs(5);
        while pane.current.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            pane.update(Some(&path), false, 1024, &UiTheme::default());
        }
        let (loaded, rendered) = pane.current.as_ref().unwrap();
        assert_eq!(loaded, &path);
        assert_eq!(rendered.lines[0].spans[0].content, "hola");
    }
}
