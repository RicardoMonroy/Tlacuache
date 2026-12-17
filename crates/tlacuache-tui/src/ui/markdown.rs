//! Markdown to styled lines for the preview pane

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use tlacuache_tui_core::preview::text::sanitize_line;
use tlacuache_tui_core::theme::Theme;

use crate::ui::preview::highlight_lang;
use crate::ui::theme::fg;

/// Render `source` as lines; long lines are wrapped when drawn
pub fn render(source: &str, theme: &Theme, dark: bool) -> Vec<Line<'static>> {
    let mut out = Renderer {
        theme,
        dark,
        lines: Vec::new(),
        spans: Vec::new(),
        styles: Vec::new(),
        lists: Vec::new(),
        quote: 0,
        link: None,
        code: None,
    };
    for event in Parser::new_ext(
        source,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES,
    ) {
        out.event(event);
    }
    out.flush();
    while out.lines.last().is_some_and(|l| l.spans.is_empty()) {
        out.lines.pop();
    }
    out.lines
}

struct Renderer<'a> {
    theme: &'a Theme,
    dark: bool,
    lines: Vec<Line<'static>>,
    /// Spans of the line being built
    spans: Vec<Span<'static>>,
    /// Inline styles in effect (emphasis, headings…)
    styles: Vec<Style>,
    /// Open lists: next number for ordered ones
    lists: Vec<Option<u64>>,
    quote: usize,
    /// URL of the open link
    link: Option<String>,
    /// Language and text of the open code block
    code: Option<(String, String)>,
}

impl Renderer<'_> {
    fn style(&self) -> Style {
        self.styles
            .iter()
            .fold(Style::default(), |acc, s| acc.patch(*s))
    }

    fn push(&mut self, text: &str, style: Style) {
        if self.spans.is_empty() && self.quote > 0 {
            self.spans.push(Span::styled(
                "│ ".repeat(self.quote),
                fg(self.theme.foreground_inactive),
            ));
        }
        self.spans.push(Span::styled(sanitize_line(text), style));
    }

    fn flush(&mut self) {
        if !self.spans.is_empty() {
            self.lines.push(Line::from(std::mem::take(&mut self.spans)));
        }
    }

    fn blank(&mut self) {
        self.flush();
        if self.lines.last().is_some_and(|l| !l.spans.is_empty()) {
            self.lines.push(Line::default());
        }
    }

    fn event(&mut self, event: Event) {
        let dim = fg(self.theme.foreground_inactive);
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                self.blank();
                let mut style = fg(self.theme.accent).add_modifier(Modifier::BOLD);
                if level == HeadingLevel::H1 {
                    style = style.add_modifier(Modifier::UNDERLINED);
                }
                self.styles.push(style);
            }
            Event::End(TagEnd::Heading(_)) => {
                self.styles.pop();
                self.blank();
            }
            Event::Start(Tag::Paragraph) => {}
            Event::End(TagEnd::Paragraph) => {
                if self.lists.is_empty() {
                    self.blank();
                } else {
                    self.flush();
                }
            }
            Event::Start(Tag::Emphasis) => self
                .styles
                .push(Style::default().add_modifier(Modifier::ITALIC)),
            Event::Start(Tag::Strong) => self
                .styles
                .push(Style::default().add_modifier(Modifier::BOLD)),
            Event::Start(Tag::Strikethrough) => self
                .styles
                .push(Style::default().add_modifier(Modifier::CROSSED_OUT)),
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                self.styles.pop();
            }
            Event::Start(Tag::BlockQuote(_)) => {
                self.flush();
                self.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                self.quote -= 1;
                self.blank();
            }
            Event::Start(Tag::List(start)) => {
                self.flush();
                self.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                self.lists.pop();
                if self.lists.is_empty() {
                    self.blank();
                }
            }
            Event::Start(Tag::Item) => {
                self.flush();
                let indent = "  ".repeat(self.lists.len().saturating_sub(1));
                let marker = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}{}. ", indent, *n - 1)
                    }
                    _ => format!("{}• ", indent),
                };
                self.push(&marker, fg(self.theme.accent));
            }
            Event::End(TagEnd::Item) => self.flush(),
            Event::Start(Tag::Link { dest_url, .. }) => {
                self.link = Some(dest_url.to_string());
                self.styles
                    .push(Style::default().add_modifier(Modifier::UNDERLINED));
            }
            Event::End(TagEnd::Link) => {
                self.styles.pop();
                if let Some(url) = self.link.take() {
                    self.push(&format!(" ({})", url), dim);
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                self.blank();
                let lang = match kind {
                    CodeBlockKind::Fenced(lang) => {
                        lang.split_whitespace().next().unwrap_or("").to_string()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((lang, text)) = self.code.take() {
                    let lines: Vec<String> = text.lines().map(sanitize_line).collect();
                    self.lines
                        .extend(
                            highlight_lang(&lang, &lines, self.dark)
                                .into_iter()
                                .map(|line| {
                                    let mut spans = vec![Span::styled("  ", dim)];
                                    spans.extend(line.spans);
                                    Line::from(spans)
                                }),
                        );
                }
                self.blank();
            }
            Event::Text(text) => match self.code.as_mut() {
                Some((_, code)) => code.push_str(&text),
                None => {
                    let style = self.style();
                    self.push(&text, style);
                }
            },
            Event::Code(text) => {
                let style = self.style().patch(fg(self.theme.colors.warning));
                self.push(&text, style);
            }
            Event::SoftBreak => {
                let style = self.style();
                self.push(" ", style);
            }
            Event::HardBreak => self.flush(),
            Event::Rule => {
                self.blank();
                self.push("────────────────", dim);
                self.blank();
            }
            Event::TaskListMarker(done) => self.push(if done { "[x] " } else { "[ ] " }, dim),
            Event::Html(html) | Event::InlineHtml(html) => self.push(html.trim_end(), dim),
            // Table cells come as text; end each row on its own line
            Event::End(TagEnd::TableRow | TagEnd::TableHead) => self.flush(),
            Event::End(TagEnd::TableCell) => self.push(" │ ", dim),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn headings_lists_links_and_code() {
        let theme = Theme::default();
        let md = "# Título\n\nTexto con **negrita** y [enlace](https://ej.mx).\n\n- uno\n- dos\n  1. a\n\n```rust\nfn main() {}\n```\n";
        let lines = render(md, &theme, true);
        let plain = text(&lines);
        assert_eq!(plain[0], "Título");
        assert!(
            lines[0].spans[0]
                .style
                .add_modifier
                .contains(Modifier::BOLD)
        );
        assert!(
            plain.contains(&"Texto con negrita y enlace (https://ej.mx).".to_string()),
            "{plain:?}"
        );
        assert!(plain.contains(&"• uno".to_string()));
        assert!(plain.contains(&"  1. a".to_string()), "{plain:?}");
        assert!(plain.iter().any(|l| l == "  fn main() {}"), "{plain:?}");
        // The code block is highlighted (several colored spans)
        let code = lines
            .iter()
            .find(|l| text(std::slice::from_ref(l))[0].contains("fn main"))
            .unwrap();
        assert!(code.spans.len() > 2);
    }

    #[test]
    fn control_characters_are_neutralized() {
        let lines = render("hola \u{1b}[31mrojo", &Theme::default(), true);
        assert!(!text(&lines)[0].contains('\u{1b}'));
    }
}
