//! Modal dialogs: confirmation, text input and file conflicts

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};
use time::macros::format_description;
use tlacuache_tui_core::bulk_rename::{self, Plan};
use tlacuache_tui_core::fs::format_bytes;
use tlacuache_tui_core::preview::text::sanitize_line;
use tlacuache_tui_core::theme::Theme;

use crate::ui::theme::{color, fg};
use tlacuache_tui_core::fs::ops_runner::OpRequest;
use tlacuache_tui_core::ops::{ConflictAction, ConflictInfo, ConflictResolution};
use tlacuache_tui_core::search::SearchMode;

/// What a confirmation dialog does when accepted
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmAction {
    /// Queue a file operation
    Run(OpRequest),
    /// Cancel the running operation
    CancelOperation,
    /// Cancel the running operation and quit when it stops
    CancelAndQuit,
}

/// What a text input dialog is for
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputPurpose {
    /// Rename this path
    Rename(PathBuf),
    /// Create a directory inside this path
    Mkdir(PathBuf),
    /// Create an empty file inside this path
    NewFile(PathBuf),
}

/// Result of a key press in a dialog
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogOutcome {
    /// Keep the dialog open
    Pending,
    /// Close without doing anything
    Close,
    Confirmed(ConfirmAction),
    Submitted(InputPurpose, String),
    /// Answer to a conflict
    Resolved(ConflictResolution),
    /// Esc on a conflict: stop the whole operation
    CancelOperation,
    /// Enter on the bulk rename dialog (the plan may still have conflicts)
    BulkRename(Plan),
    /// Search for this text from the active folder
    Search(String, SearchMode),
}

/// Single-line text field with a cursor
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextInput {
    chars: Vec<char>,
    /// Cursor position, in characters
    cursor: usize,
}

impl TextInput {
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let cursor = chars.len();
        Self { chars, cursor }
    }

    /// Put the cursor before the extension ("foto|.jpg"), for renaming files
    pub fn cursor_before_extension(mut self) -> Self {
        if let Some(dot) = self.chars.iter().rposition(|&c| c == '.')
            && dot > 0
        {
            self.cursor = dot;
        }
        self
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Edit with a key; returns false if the key is not an editing key
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        match (key.code, key.modifiers) {
            (KeyCode::Char('u'), KeyModifiers::CONTROL) => {
                self.chars.drain(..self.cursor);
                self.cursor = 0;
            }
            (KeyCode::Char(c), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                self.chars.insert(self.cursor, c);
                self.cursor += 1;
            }
            (KeyCode::Backspace, _) => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.chars.remove(self.cursor);
                }
            }
            (KeyCode::Delete, _) => {
                if self.cursor < self.chars.len() {
                    self.chars.remove(self.cursor);
                }
            }
            (KeyCode::Left, _) => self.cursor = self.cursor.saturating_sub(1),
            (KeyCode::Right, _) => self.cursor = (self.cursor + 1).min(self.chars.len()),
            (KeyCode::Home, _) => self.cursor = 0,
            (KeyCode::End, _) => self.cursor = self.chars.len(),
            _ => return false,
        }
        true
    }

    /// Text with the cursor drawn as a reversed cell, scrolled to fit `width`
    fn line(&self, width: usize) -> Line<'static> {
        let width = width.max(1);
        let start = (self.cursor + 1).saturating_sub(width);
        let visible: Vec<char> = self.chars.iter().skip(start).take(width).copied().collect();
        let cursor = self.cursor - start;
        let before: String = visible[..cursor.min(visible.len())].iter().collect();
        let at = visible.get(cursor).copied().unwrap_or(' ');
        let after: String = visible.iter().skip(cursor + 1).collect();
        Line::from(vec![
            Span::raw(before),
            Span::styled(
                at.to_string(),
                Style::default().add_modifier(Modifier::REVERSED),
            ),
            Span::raw(after),
        ])
    }
}

/// A modal dialog
#[derive(Debug, Clone)]
pub enum Dialog {
    Delete {
        sources: Vec<PathBuf>,
        total: Option<(u64, usize)>,
    },
    Confirm {
        title: String,
        lines: Vec<String>,
        action: ConfirmAction,
    },
    Input {
        title: String,
        prompt: String,
        input: TextInput,
        purpose: InputPurpose,
    },
    Conflict {
        info: ConflictInfo,
        apply_all: bool,
    },
    BulkRename(BulkRename),
    /// Text to search for; Tab switches between name and content
    Search {
        input: TextInput,
        mode: SearchMode,
    },
}

/// Bulk rename dialog: find/replace fields and a live, scrollable preview
#[derive(Debug, Clone)]
pub struct BulkRename {
    sources: Vec<PathBuf>,
    pub find: TextInput,
    pub replace: TextInput,
    /// Editing `replace` instead of `find`
    on_replace: bool,
    scroll: usize,
    pub plan: Plan,
}

impl BulkRename {
    pub fn new(sources: Vec<PathBuf>) -> Self {
        let plan = bulk_rename::plan(&sources, "", "$0");
        Self {
            sources,
            find: TextInput::new(""),
            replace: TextInput::new("$0"),
            on_replace: false,
            scroll: 0,
            plan,
        }
    }

    fn handle_key(&mut self, key: KeyEvent) -> DialogOutcome {
        let last = self.plan.items.len().saturating_sub(1);
        match key.code {
            KeyCode::Enter => return DialogOutcome::BulkRename(self.plan.clone()),
            KeyCode::Esc => return DialogOutcome::Close,
            KeyCode::Tab | KeyCode::BackTab => self.on_replace = !self.on_replace,
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down => self.scroll = (self.scroll + 1).min(last),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(10),
            KeyCode::PageDown => self.scroll = (self.scroll + 10).min(last),
            _ => {
                let input = if self.on_replace {
                    &mut self.replace
                } else {
                    &mut self.find
                };
                if input.handle_key(key) {
                    self.plan =
                        bulk_rename::plan(&self.sources, &self.find.text(), &self.replace.text());
                }
            }
        }
        DialogOutcome::Pending
    }

    fn render(&self, frame: &mut Frame, screen: Rect, theme: &Theme) -> Rect {
        let key = fg(theme.accent).add_modifier(Modifier::BOLD);
        let dim = fg(theme.foreground_inactive);
        let error = fg(theme.colors.error);
        let border = color(theme.dialog.border.color);

        let width = screen
            .width
            .saturating_sub(4)
            .clamp(30, 100)
            .min(screen.width);
        // Fields, hint, summary, blank and keys take 6 rows, plus the border
        let height = (self.plan.items.len() as u16 + 8)
            .clamp(10, screen.height.saturating_sub(2).max(10))
            .min(screen.height);
        let area = Rect::new(
            screen.x + (screen.width.saturating_sub(width)) / 2,
            screen.y + (screen.height.saturating_sub(height)) / 2,
            width,
            height,
        );
        let block = Block::default()
            .borders(Borders::ALL)
            .style(fg(theme.dialog.foreground).bg(color(theme.dialog.background)))
            .border_style(Style::default().fg(border))
            .title(Span::styled(
                " Renombrado masivo ",
                Style::default().fg(border).add_modifier(Modifier::BOLD),
            ));
        let inner = block.inner(area);

        let field = |label: &'static str, input: &TextInput, active: bool| {
            let mut line = if active {
                input.line((inner.width as usize).saturating_sub(label.chars().count()))
            } else {
                Line::from(sanitize_line(&input.text()))
            };
            line.spans
                .insert(0, Span::styled(label, if active { key } else { dim }));
            line
        };
        let conflicts = self.plan.conflicts();
        let summary = match &self.plan.error {
            Some(e) => Line::from(Span::styled(e.clone(), error)),
            None if conflicts > 0 => Line::from(Span::styled(
                format!(
                    "{} cambian · {} con conflicto: corrígelos para aplicar",
                    self.plan.changes(),
                    conflicts
                ),
                error,
            )),
            None => Line::from(format!(
                "{} de {} cambian",
                self.plan.changes(),
                self.plan.items.len()
            )),
        };
        let mut lines = vec![
            field("Buscar     ", &self.find, !self.on_replace),
            field("Reemplazar ", &self.replace, self.on_replace),
            Line::from(Span::styled(
                "Buscar vacío = nombre completo ($0) · $1 ${nombre} capturas · {n} {n:3} contador",
                dim,
            )),
            summary,
            Line::default(),
        ];
        let rows = (inner.height as usize).saturating_sub(lines.len() + 1);
        let start = self.scroll.min(self.plan.items.len().saturating_sub(rows));
        for item in self.plan.items.iter().skip(start).take(rows) {
            let style = if item.problem.is_some() || self.plan.error.is_some() {
                error
            } else if item.unchanged() {
                dim
            } else {
                Style::default()
            };
            let mut spans = vec![
                Span::styled(sanitize_line(&item.name), style),
                Span::styled(" → ", dim),
                Span::styled(sanitize_line(&item.new_name), style),
            ];
            if let Some(problem) = &item.problem {
                spans.push(Span::styled(format!("  ({})", problem), error));
            }
            lines.push(Line::from(spans));
        }
        while lines.len() + 1 < inner.height as usize {
            lines.push(Line::default());
        }
        lines.push(Line::from(vec![
            Span::styled("Enter", key),
            Span::raw(" aplicar   "),
            Span::styled("Tab", key),
            Span::raw(" cambiar campo   "),
            Span::styled("↑↓", key),
            Span::raw(" desplazar   "),
            Span::styled("Esc", key),
            Span::raw(" cancelar"),
        ]));

        frame.render_widget(Clear, area);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        area
    }
}

impl Dialog {
    pub fn confirm(title: impl Into<String>, lines: Vec<String>, action: ConfirmAction) -> Self {
        Dialog::Confirm {
            title: title.into(),
            lines,
            action,
        }
    }

    pub fn input(
        title: impl Into<String>,
        prompt: impl Into<String>,
        input: TextInput,
        purpose: InputPurpose,
    ) -> Self {
        Dialog::Input {
            title: title.into(),
            prompt: prompt.into(),
            input,
            purpose,
        }
    }

    pub fn conflict(info: ConflictInfo) -> Self {
        Dialog::Conflict {
            info,
            apply_all: false,
        }
    }

    pub fn search() -> Self {
        Dialog::Search {
            input: TextInput::new(""),
            mode: SearchMode::Name,
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> DialogOutcome {
        match self {
            Dialog::Search { input, mode } => match key.code {
                KeyCode::Enter => DialogOutcome::Search(input.text(), *mode),
                KeyCode::Esc => DialogOutcome::Close,
                KeyCode::Tab | KeyCode::BackTab => {
                    *mode = if *mode == SearchMode::Name {
                        SearchMode::Content
                    } else {
                        SearchMode::Name
                    };
                    DialogOutcome::Pending
                }
                _ => {
                    input.handle_key(key);
                    DialogOutcome::Pending
                }
            },
            Dialog::Delete { sources, .. } => match key.code {
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    DialogOutcome::Confirmed(ConfirmAction::Run(OpRequest::Delete {
                        sources: sources.clone(),
                    }))
                }
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    DialogOutcome::Close
                }
                _ => DialogOutcome::Pending,
            },
            Dialog::Confirm { action, .. } => match key.code {
                KeyCode::Enter | KeyCode::Char('s') | KeyCode::Char('S') | KeyCode::Char('y') => {
                    DialogOutcome::Confirmed(action.clone())
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => DialogOutcome::Close,
                _ => DialogOutcome::Pending,
            },
            Dialog::Input { input, purpose, .. } => match key.code {
                KeyCode::Enter => DialogOutcome::Submitted(purpose.clone(), input.text()),
                KeyCode::Esc => DialogOutcome::Close,
                _ => {
                    input.handle_key(key);
                    DialogOutcome::Pending
                }
            },
            Dialog::Conflict { apply_all, .. } => {
                let resolve = |one, all| {
                    DialogOutcome::Resolved(ConflictResolution {
                        action: if *apply_all { all } else { one },
                        new_name: None,
                    })
                };
                match key.code {
                    KeyCode::Char('r') | KeyCode::Char('R') => {
                        resolve(ConflictAction::Overwrite, ConflictAction::OverwriteAll)
                    }
                    KeyCode::Char('o') | KeyCode::Char('O') => {
                        resolve(ConflictAction::Skip, ConflictAction::SkipAll)
                    }
                    KeyCode::Char('n') | KeyCode::Char('N') => {
                        resolve(ConflictAction::Rename, ConflictAction::RenameAll)
                    }
                    KeyCode::Char('t') | KeyCode::Char('T') => {
                        *apply_all = !*apply_all;
                        DialogOutcome::Pending
                    }
                    KeyCode::Esc => DialogOutcome::CancelOperation,
                    _ => DialogOutcome::Pending,
                }
            }
            Dialog::BulkRename(dialog) => dialog.handle_key(key),
        }
    }

    /// Draw the dialog centered on `screen`; returns the area it covers
    pub fn render(&self, frame: &mut Frame, screen: Rect, theme: &Theme) -> Rect {
        let key = fg(theme.accent).add_modifier(Modifier::BOLD);
        let dim = fg(theme.foreground_inactive);

        let (title, border, mut lines): (String, Color, Vec<Line>) = match self {
            Dialog::BulkRename(dialog) => return dialog.render(frame, screen, theme),
            Dialog::Delete { sources, total } => {
                let what = crate::app::describe_targets(sources);
                let size = match total {
                    Some((bytes, files)) => format!(
                        "{} {} · {}",
                        files,
                        if *files == 1 { "archivo" } else { "archivos" },
                        format_bytes(*bytes)
                    ),
                    None => "Calculando tamaño…".into(),
                };
                let out = vec![
                    Line::from(format!("¿Borrar permanentemente {}?", what)),
                    Line::from(size),
                    Line::from("Esta acción no se puede deshacer."),
                    Line::default(),
                    Line::from("S borrar · Esc cancelar"),
                ];
                (
                    "Borrar permanentemente".into(),
                    color(theme.colors.error),
                    out,
                )
            }
            Dialog::Confirm { title, lines, .. } => {
                let mut out: Vec<Line> = lines.iter().map(|l| Line::from(l.clone())).collect();
                out.push(Line::default());
                out.push(Line::from(vec![
                    Span::styled("Enter", key),
                    Span::raw(" aceptar   "),
                    Span::styled("Esc", key),
                    Span::raw(" cancelar"),
                ]));
                (title.clone(), color(theme.dialog.border.color), out)
            }
            Dialog::Input { title, prompt, .. } => {
                let out = vec![
                    Line::from(prompt.clone()),
                    Line::default(), // replaced by the text field below
                    Line::default(),
                    Line::from(vec![
                        Span::styled("Enter", key),
                        Span::raw(" aceptar   "),
                        Span::styled("Esc", key),
                        Span::raw(" cancelar"),
                    ]),
                ];
                (title.clone(), color(theme.dialog.border.color), out)
            }
            Dialog::Conflict { info, apply_all } => {
                let fmt = format_description!("[year]-[month]-[day] [hour]:[minute]");
                let describe = |size: u64, modified: time::OffsetDateTime| {
                    let date = modified
                        .to_offset(crate::ui::tab_page::local_offset())
                        .format(&fmt)
                        .unwrap_or_default();
                    if info.is_directory {
                        date
                    } else {
                        format!("{} · {}", format_bytes(size), date)
                    }
                };
                let name = info
                    .destination
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let folder = info
                    .destination
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let replace_label = if info.is_directory {
                    " combinar   "
                } else {
                    " reemplazar   "
                };
                let out = vec![
                    Line::from(vec![
                        Span::raw("Ya existe "),
                        Span::styled(name, Style::default().add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(Span::styled(format!("en {}", folder), dim)),
                    Line::default(),
                    Line::from(vec![
                        Span::styled("Origen   ", dim),
                        Span::raw(describe(info.source_size, info.source_modified)),
                    ]),
                    Line::from(vec![
                        Span::styled("Destino  ", dim),
                        Span::raw(describe(info.dest_size, info.dest_modified)),
                    ]),
                    Line::default(),
                    Line::from(vec![
                        Span::styled("R", key),
                        Span::raw(replace_label),
                        Span::styled("O", key),
                        Span::raw(" omitir   "),
                        Span::styled("N", key),
                        Span::raw(" renombrar"),
                    ]),
                    Line::from(vec![
                        Span::styled("T", key),
                        Span::raw(if *apply_all {
                            " [x] aplicar a todos   "
                        } else {
                            " [ ] aplicar a todos   "
                        }),
                        Span::styled("Esc", key),
                        Span::raw(" cancelar operación"),
                    ]),
                ];
                ("Conflicto".to_string(), color(theme.colors.warning), out)
            }
            Dialog::Search { mode, .. } => {
                let option = |label: &'static str, on: bool| {
                    Span::styled(
                        format!("{} {}", if on { "(•)" } else { "( )" }, label),
                        if on {
                            Style::default().add_modifier(Modifier::BOLD)
                        } else {
                            dim
                        },
                    )
                };
                let out = vec![
                    Line::from("Texto a buscar desde la carpeta actual:"),
                    Line::default(), // replaced by the text field below
                    Line::default(),
                    Line::from(vec![
                        option("por nombre", *mode == SearchMode::Name),
                        Span::raw("   "),
                        option("por contenido", *mode == SearchMode::Content),
                    ]),
                    Line::default(),
                    Line::from(vec![
                        Span::styled("Enter", key),
                        Span::raw(" buscar   "),
                        Span::styled("Tab", key),
                        Span::raw(" modo   "),
                        Span::styled("Esc", key),
                        Span::raw(" cancelar"),
                    ]),
                ];
                ("Buscar".to_string(), color(theme.dialog.border.color), out)
            }
        };

        let width = screen.width.saturating_sub(4).clamp(20, 64);
        // Height after wrapping; word wrapping can need one row more than the
        // character count suggests, so wrapped lines get a spare row
        let inner_width = width.saturating_sub(2).max(1) as usize;
        let rows: usize = lines
            .iter()
            .map(|l| {
                if l.width() <= inner_width {
                    1
                } else {
                    l.width().div_ceil(inner_width) + 1
                }
            })
            .sum();
        let height = (rows as u16 + 2).min(screen.height);
        let area = Rect::new(
            screen.x + (screen.width.saturating_sub(width)) / 2,
            screen.y + (screen.height.saturating_sub(height)) / 2,
            width,
            height,
        );
        let block = Block::default()
            .borders(Borders::ALL)
            .style(fg(theme.dialog.foreground).bg(color(theme.dialog.background)))
            .border_style(Style::default().fg(border))
            .title(Span::styled(
                format!(" {} ", title),
                Style::default().fg(border).add_modifier(Modifier::BOLD),
            ));
        let inner = block.inner(area);

        if let Dialog::Input { input, .. } | Dialog::Search { input, .. } = self {
            lines[1] = input.line(inner.width as usize);
        }

        frame.render_widget(Clear, area);
        frame.render_widget(
            Paragraph::new(lines)
                .block(block)
                .wrap(Wrap { trim: false })
                .alignment(Alignment::Left),
            area,
        );
        area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn test_delete_confirmation_keys_and_rendering() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("example");
        let mut dialog = Dialog::Delete {
            sources: vec![source.clone()],
            total: None,
        };
        for code in [
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Char('n'),
            KeyCode::Char('N'),
        ] {
            assert_eq!(dialog.handle_key(key(code)), DialogOutcome::Close);
        }
        assert_eq!(
            dialog.handle_key(key(KeyCode::Char('y'))),
            DialogOutcome::Pending
        );
        for code in [KeyCode::Char('s'), KeyCode::Char('S')] {
            assert_eq!(
                dialog.handle_key(key(code)),
                DialogOutcome::Confirmed(ConfirmAction::Run(OpRequest::Delete {
                    sources: vec![source.clone()]
                }))
            );
        }
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        let render = |terminal: &mut ratatui::Terminal<ratatui::backend::TestBackend>,
                      dialog: &Dialog| {
            terminal
                .draw(|frame| {
                    dialog.render(frame, frame.area(), &Theme::default());
                })
                .unwrap();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        assert!(render(&mut terminal, &dialog).contains("Calculando tamaño…"));
        if let Dialog::Delete { total, .. } = &mut dialog {
            *total = Some((3_565_158, 12));
        }
        let text = render(&mut terminal, &dialog);
        assert!(text.contains("12 archivos · 3.4 MB"));
        assert!(text.contains("S borrar · Esc cancelar"));
        assert!(text.contains("Esta acción no se puede deshacer."));
        assert!(terminal.backend().buffer().content.iter().any(|cell|
            cell.symbol() == "B" && cell.fg == color(Theme::default().colors.error)
        ));
        for (files, expected) in [(1, "1 archivo · 3 B"), (0, "0 archivos · 3 B")] {
            if let Dialog::Delete { total, .. } = &mut dialog {
                *total = Some((3, files));
            }
            assert!(render(&mut terminal, &dialog).contains(expected));
        }
        let mut normal = Dialog::confirm("Normal", vec![], ConfirmAction::CancelOperation);
        assert_eq!(
            normal.handle_key(key(KeyCode::Enter)),
            DialogOutcome::Confirmed(ConfirmAction::CancelOperation)
        );
    }

    #[test]
    fn test_text_input_editing() {
        let mut input = TextInput::new("foto.jpg").cursor_before_extension();
        input.handle_key(key(KeyCode::Char('2')));
        assert_eq!(input.text(), "foto2.jpg");
        input.handle_key(key(KeyCode::Home));
        input.handle_key(key(KeyCode::Delete));
        assert_eq!(input.text(), "oto2.jpg");
        input.handle_key(key(KeyCode::End));
        input.handle_key(key(KeyCode::Backspace));
        assert_eq!(input.text(), "oto2.jp");
        input.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(input.text(), "");
        assert_eq!(
            TextInput::new(".bashrc").cursor_before_extension().cursor,
            7
        );
    }

    #[test]
    fn test_search_dialog_mode_and_submit() {
        let mut dialog = Dialog::search();
        for c in "nota".chars() {
            assert_eq!(
                dialog.handle_key(key(KeyCode::Char(c))),
                DialogOutcome::Pending
            );
        }
        assert_eq!(
            dialog.handle_key(key(KeyCode::Enter)),
            DialogOutcome::Search("nota".into(), SearchMode::Name)
        );
        dialog.handle_key(key(KeyCode::Tab));
        assert_eq!(
            dialog.handle_key(key(KeyCode::Enter)),
            DialogOutcome::Search("nota".into(), SearchMode::Content)
        );
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        terminal
            .draw(|frame| {
                dialog.render(frame, frame.area(), &Theme::default());
            })
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("(•) por contenido"));
        assert!(text.contains("nota"));
        assert_eq!(dialog.handle_key(key(KeyCode::Esc)), DialogOutcome::Close);
    }

    #[test]
    fn test_conflict_apply_all() {
        let info = ConflictInfo {
            operation_id: uuid::Uuid::nil(),
            source: "/a/x".into(),
            destination: "/b/x".into(),
            destination_exists: true,
            is_directory: false,
            source_size: 1,
            dest_size: 2,
            source_modified: time::OffsetDateTime::UNIX_EPOCH,
            dest_modified: time::OffsetDateTime::UNIX_EPOCH,
        };
        let mut dialog = Dialog::conflict(info);
        let DialogOutcome::Resolved(r) = dialog.clone().handle_key(key(KeyCode::Char('o'))) else {
            panic!()
        };
        assert_eq!(r.action, ConflictAction::Skip);
        assert_eq!(
            dialog.handle_key(key(KeyCode::Char('t'))),
            DialogOutcome::Pending
        );
        let DialogOutcome::Resolved(r) = dialog.handle_key(key(KeyCode::Char('r'))) else {
            panic!()
        };
        assert_eq!(r.action, ConflictAction::OverwriteAll);
        assert_eq!(
            dialog.handle_key(key(KeyCode::Esc)),
            DialogOutcome::CancelOperation
        );
    }
}
