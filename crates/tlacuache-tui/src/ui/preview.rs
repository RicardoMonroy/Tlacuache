//! Preview pane: loads the selected entry in a background thread (debounced)
//! and renders text with syntax highlighting.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::ui::tab_page::count_label;
use crate::ui::theme::fg;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use syntect::easy::HighlightLines;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::SyntaxSet;
use tlacuache_tui_core::entry::FileType;
use tlacuache_tui_core::fs::format_bytes;
use tlacuache_tui_core::preview::text::sanitize_line;
use tlacuache_tui_core::preview::{PreviewContent, load_preview};
use tlacuache_tui_core::theme::Theme as UiTheme;

/// Wait this long after the selection changes before loading
const DEBOUNCE: Duration = Duration::from_millis(120);
/// Maximum lines (or directory entries) kept for display
const MAX_LINES: usize = 500;
/// Theme used until preview colors are derived from the UI theme
const SYNTAX_THEME: &str = "base16-ocean.dark";
/// Theme used when the UI background is light
const SYNTAX_THEME_LIGHT: &str = "InspiredGitHub";
/// Lines kept from a PDF's text
const MAX_PDF_LINES: usize = 500;

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_nonewlines)
}

/// Syntax theme readable on a dark or a light background
fn syntax_theme(dark: bool) -> &'static Theme {
    static DARK: OnceLock<Theme> = OnceLock::new();
    static LIGHT: OnceLock<Theme> = OnceLock::new();
    let (cell, name) = if dark {
        (&DARK, SYNTAX_THEME)
    } else {
        (&LIGHT, SYNTAX_THEME_LIGHT)
    };
    cell.get_or_init(|| {
        ThemeSet::load_defaults()
            .themes
            .remove(name)
            .unwrap_or_default()
    })
}

/// Whether the UI theme's background is dark (the terminal default counts as dark)
pub(crate) fn is_dark(theme: &UiTheme) -> bool {
    use tlacuache_tui_core::theme::ThemeColor;
    match theme.background {
        ThemeColor::Rgb(r, g, b) => {
            (0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64) < 128.0
        }
        ThemeColor::Ansi(n) => !matches!(n, 7 | 15),
        ThemeColor::Reset => true,
    }
}

/// Preview ready to draw
#[derive(Clone)]
struct Rendered {
    lines: Vec<Line<'static>>,
    /// Shown at the end, e.g. "[truncado]"
    footer: Option<String>,
    /// Syntax name, e.g. "Rust"
    syntax: Option<String>,
    /// Wrap long lines when drawing (prose: Markdown, PDF text)
    wrap: bool,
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
    /// Theme the preview was drawn with: a theme change redraws it
    theme: String,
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
    fn update(
        &mut self,
        path: Option<&Path>,
        show_hidden: bool,
        max_bytes: usize,
        theme: &UiTheme,
    ) {
        let target = path.map(|p| Target {
            path: p.to_path_buf(),
            show_hidden,
            theme: theme.name.clone(),
        });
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
                if let Some(rendered) = render_special(&target.path, max_bytes, &theme) {
                    let _ = tx.send(LoadResult {
                        generation,
                        path: target.path,
                        rendered,
                    });
                    return;
                }
                let content = load_preview(&target.path, max_bytes, MAX_LINES, target.show_hidden);
                let is_dir = matches!(content, PreviewContent::Directory { .. });
                let rendered = render_content(&target.path, content, &theme);
                if !is_dir {
                    let _ = tx.send(LoadResult {
                        generation,
                        path: target.path,
                        rendered,
                    });
                    return;
                }
                // Show the listing at once, then the total size when the walk ends
                let with_footer = |extra: &str| {
                    let mut r = rendered.clone();
                    r.footer = Some(format!(
                        "{} · {}",
                        r.footer.as_deref().unwrap_or_default(),
                        extra
                    ));
                    r
                };
                let calculating = with_footer("calculando tamaño…");
                if tx
                    .send(LoadResult {
                        generation,
                        path: target.path.clone(),
                        rendered: calculating,
                    })
                    .is_err()
                {
                    return;
                }
                let stale = || latest.load(Ordering::Relaxed) != generation;
                if let Some((bytes, files)) = folder_size(&target.path, &stale) {
                    let label = if files == 1 {
                        "1 archivo".to_string()
                    } else {
                        format!("{} archivos", files)
                    };
                    let rendered = with_footer(&format!("{} · {}", label, format_bytes(bytes)));
                    let _ = tx.send(LoadResult {
                        generation,
                        path: target.path,
                        rendered,
                    });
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

        let footer = match (&rendered.syntax, &rendered.footer) {
            (Some(s), Some(f)) => Some(format!("{} · {}", s, f)),
            (Some(s), None) => Some(s.clone()),
            (None, f) => f.clone(),
        };
        if rendered.wrap {
            // Prose: wrap to the width, footer on the last row
            let reserve = u16::from(footer.is_some() && area.height > 1);
            let body = Rect {
                height: area.height - reserve,
                ..area
            };
            let lines: Vec<Line> = rendered
                .lines
                .iter()
                .take(area.height as usize)
                .cloned()
                .collect();
            frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), body);
            if let (Some(footer), 1) = (footer, reserve) {
                let row = Rect {
                    y: area.bottom() - 1,
                    height: 1,
                    ..area
                };
                frame.render_widget(
                    Paragraph::new(Span::styled(footer, dim.add_modifier(Modifier::ITALIC))),
                    row,
                );
            }
            return;
        }
        let mut lines: Vec<Line> = rendered
            .lines
            .iter()
            .take(area.height as usize)
            .cloned()
            .collect();
        // Reserve the last row for the footer when the content fills the area
        if let Some(footer) = footer {
            if lines.len() >= area.height as usize && area.height > 1 {
                lines.truncate(area.height as usize - 1);
            }
            if lines.len() < area.height as usize {
                lines.push(Line::from(Span::styled(
                    footer,
                    dim.add_modifier(Modifier::ITALIC),
                )));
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
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.path().symlink_metadata() else {
                continue;
            };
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

/// Previews that are not plain text or folders: Markdown, PDF, images,
/// audio and video. `None` means "use the regular preview"
fn render_special(path: &Path, max_bytes: usize, theme: &UiTheme) -> Option<Rendered> {
    use tlacuache_tui_core::preview::external::{self, ExternalError};
    if !path.is_file() {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = mime_guess::from_path(path).first();
    let top = mime
        .as_ref()
        .map(|m| m.type_().as_str().to_string())
        .unwrap_or_default();
    let size = std::fs::metadata(path)
        .map(|m| format_bytes(m.len()))
        .unwrap_or_default();
    let dim = fg(theme.foreground_inactive);
    let rows = |rows: Vec<(String, String)>, footer: Option<String>| Rendered {
        lines: rows
            .into_iter()
            .map(|(label, value)| {
                Line::from(vec![
                    Span::styled(format!("{:<11}", label), dim),
                    Span::raw(sanitize_line(&value)),
                ])
            })
            .collect(),
        footer,
        syntax: None,
        wrap: false,
    };
    let note = |text: String| Rendered {
        lines: vec![Line::styled(text, dim)],
        footer: None,
        syntax: None,
        wrap: true,
    };

    if ext == "md" || ext == "markdown" {
        let PreviewContent::Text(text) = load_preview(path, max_bytes, MAX_LINES, false) else {
            return None;
        };
        let footer = text.truncated.then(|| "[truncado]".to_string());
        let lines = crate::ui::markdown::render(&text.lines.join("\n"), theme, is_dark(theme));
        return Some(Rendered {
            lines,
            footer,
            syntax: Some("Markdown".into()),
            wrap: true,
        });
    }
    if ext == "pdf" {
        return Some(
            match external::run_with_timeout(
                external::pdf_command(path),
                external::TIMEOUT,
                max_bytes,
            ) {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out);
                    let lines: Vec<Line> = text
                        .lines()
                        .take(MAX_PDF_LINES)
                        .map(|l| Line::from(sanitize_line(l)))
                        .collect();
                    Rendered {
                        lines,
                        footer: Some(format!("PDF · {}", size)),
                        syntax: None,
                        wrap: true,
                    }
                }
                Err(ExternalError::Missing) => note(format!(
                    "PDF · {} · instala poppler (pdftotext) para ver el texto",
                    size
                )),
                Err(ExternalError::Timeout) => {
                    note(format!("PDF · {} · pdftotext tardó demasiado", size))
                }
                Err(ExternalError::Failed(e)) => {
                    note(format!("PDF · {} · no se pudo leer: {}", size, e))
                }
            },
        );
    }
    if top == "image" {
        let kind = mime
            .map(|m| m.subtype().as_str().to_uppercase())
            .unwrap_or_default();
        let mut info = vec![("Imagen".to_string(), kind)];
        // Only the header is read, never the whole image
        if let Ok((w, h)) = image::ImageReader::open(path)
            .and_then(|r| r.with_guessed_format())
            .map_err(|e| e.to_string())
            .and_then(|r| r.into_dimensions().map_err(|e| e.to_string()))
        {
            info.push(("Dimensiones".to_string(), format!("{}×{} px", w, h)));
        }
        info.push(("Tamaño".to_string(), size));
        return Some(rows(info, None));
    }
    if top == "audio" || top == "video" {
        let kind = if top == "audio" { "Audio" } else { "Video" };
        let out =
            external::run_with_timeout(external::ffprobe_command(path), external::TIMEOUT, 1 << 20);
        return Some(
            match out
                .ok()
                .and_then(|o| external::describe_media(&String::from_utf8_lossy(&o)))
            {
                Some(mut info) => {
                    info.push(("Tamaño".to_string(), size));
                    rows(info, None)
                }
                None => rows(
                    vec![(kind.to_string(), size)],
                    Some("instala ffmpeg (ffprobe) para ver los detalles".into()),
                ),
            },
        );
    }
    None
}

/// Turn loaded content into styled lines (runs in the worker thread)
fn render_content(path: &Path, content: PreviewContent, theme: &UiTheme) -> Rendered {
    let dim = fg(theme.foreground_inactive);
    let message = |text: String, style: Style| Rendered {
        lines: vec![Line::from(Span::styled(text, style))],
        footer: None,
        syntax: None,
        wrap: false,
    };

    match content {
        PreviewContent::Text(text) => {
            let footer = text.truncated.then(|| "[truncado]".to_string());
            let (lines, syntax) = highlight(path, &text.lines, is_dark(theme));
            Rendered {
                lines,
                footer,
                syntax,
                wrap: false,
            }
        }
        PreviewContent::Empty => message("(archivo vacío)".to_string(), dim),
        PreviewContent::Binary => message("Archivo binario: sin vista previa".to_string(), dim),
        PreviewContent::Error(e) => {
            message(format!("No se pudo leer: {}", e), fg(theme.colors.error))
        }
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
            Rendered {
                lines,
                footer: Some(count_label(total)),
                syntax: None,
                wrap: false,
            }
        }
    }
}

/// Highlight lines with syntect; plain text when no syntax matches
fn highlight(path: &Path, lines: &[String], dark: bool) -> (Vec<Line<'static>>, Option<String>) {
    let set = syntax_set();
    let syntax = set
        .find_syntax_for_file(path)
        .ok()
        .flatten()
        .or_else(|| lines.first().and_then(|l| set.find_syntax_by_first_line(l)));
    highlight_with(syntax, lines, dark)
}

/// Highlight a fenced code block by its language tag (`rust`, `py`…)
pub(crate) fn highlight_lang(lang: &str, lines: &[String], dark: bool) -> Vec<Line<'static>> {
    let set = syntax_set();
    let syntax = (!lang.is_empty())
        .then(|| set.find_syntax_by_token(lang))
        .flatten();
    highlight_with(syntax, lines, dark).0
}

fn highlight_with(
    syntax: Option<&syntect::parsing::SyntaxReference>,
    lines: &[String],
    dark: bool,
) -> (Vec<Line<'static>>, Option<String>) {
    let set = syntax_set();
    let Some(syntax) = syntax.filter(|s| s.name != "Plain Text") else {
        return (lines.iter().map(|l| Line::from(l.clone())).collect(), None);
    };

    let mut highlighter = HighlightLines::new(syntax, syntax_theme(dark));
    let styled = lines
        .iter()
        .map(|line| match highlighter.highlight_line(line, set) {
            Ok(ranges) => Line::from(
                ranges
                    .into_iter()
                    .map(|(style, text)| {
                        let fg = style.foreground;
                        Span::styled(
                            text.to_string(),
                            Style::default().fg(Color::Rgb(fg.r, fg.g, fg.b)),
                        )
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
        let (lines, syntax) = highlight(Path::new("main.rs"), &["fn main() {}".to_string()], true);
        assert_eq!(syntax.as_deref(), Some("Rust"));
        assert!(lines[0].spans.len() > 1);
    }

    #[test]
    fn test_plain_text_has_no_syntax() {
        let (lines, syntax) = highlight(Path::new("notas.txt"), &["hola".to_string()], true);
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
            let footer = pane
                .current
                .as_ref()
                .and_then(|(_, r)| r.footer.clone())
                .unwrap_or_default();
            if footer.contains("1 archivo · 3 B") {
                assert!(footer.starts_with("1 elemento"), "{footer}");
                break;
            }
            assert!(Instant::now() < deadline, "footer: {footer}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn dark_and_light_backgrounds_pick_different_syntax_colors() {
        use tlacuache_tui_core::theme::ThemeColor;
        let mut theme = UiTheme {
            background: ThemeColor::Rgb(245, 246, 248),
            ..UiTheme::default()
        };
        assert!(!is_dark(&theme));
        theme.background = ThemeColor::Rgb(46, 52, 64);
        assert!(is_dark(&theme));
        theme.background = ThemeColor::Ansi(15);
        assert!(!is_dark(&theme));
        let code = ["fn main() {}".to_string()];
        let color = |dark| {
            highlight(Path::new("a.rs"), &code, dark).0[0].spans[0]
                .style
                .fg
        };
        assert_ne!(color(true), color(false));
    }

    #[test]
    fn special_previews_for_images_markdown_and_unreadable_pdfs() {
        let dir = tempfile::tempdir().unwrap();
        let theme = UiTheme::default();
        let text = |r: &Rendered| -> Vec<String> {
            r.lines
                .iter()
                .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
                .collect()
        };

        let png = dir.path().join("foto.png");
        image::RgbImage::new(3, 2).save(&png).unwrap();
        let image = render_special(&png, 1 << 20, &theme).unwrap();
        assert!(
            text(&image).iter().any(|l| l.contains("3×2 px")),
            "{:?}",
            text(&image)
        );

        let md = dir.path().join("LEEME.md");
        std::fs::write(&md, "# Hola\n\n- uno\n").unwrap();
        let markdown = render_special(&md, 1 << 20, &theme).unwrap();
        assert!(markdown.wrap);
        assert_eq!(text(&markdown)[0], "Hola");

        // Not a real PDF: a readable message, never a crash or a hang
        let pdf = dir.path().join("-falso.pdf");
        std::fs::write(&pdf, "no es pdf").unwrap();
        let rendered = render_special(&pdf, 1 << 20, &theme).unwrap();
        assert!(
            text(&rendered)[0].starts_with("PDF")
                || rendered
                    .footer
                    .as_deref()
                    .is_some_and(|f| f.starts_with("PDF"))
        );

        // Plain text files keep the regular preview
        let txt = dir.path().join("a.txt");
        std::fs::write(&txt, "hola").unwrap();
        assert!(render_special(&txt, 1 << 20, &theme).is_none());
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
