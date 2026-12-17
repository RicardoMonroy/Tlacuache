//! Help screen: every key of the keymap plus the fixed keys

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};
use tlacuache_tui_core::keymap::{Action, KeyMap};
use tlacuache_tui_core::theme::Theme;

use crate::ui::theme::{color, fg};

/// Groups in display order
const GROUPS: [&str; 7] = [
    "Navegación",
    "Selección",
    "Archivos",
    "Pestañas",
    "Foco",
    "Paneles y vistas",
    "General",
];

/// Keys that aren't in the keymap
const FIXED: [(&str, &[(&str, &str)]); 3] = [
    (
        "En la lista",
        &[
            ("↑ / ↓", "Mover el cursor"),
            ("RePág / AvPág", "Página arriba / abajo"),
            ("Inicio / Fin", "Primero / último"),
            ("Enter", "Abrir carpeta"),
            ("escribir", "Filtrar la lista"),
            ("Backspace", "Borrar del filtro (sin filtro: subir)"),
            ("Esc", "Limpiar filtro, luego marcas"),
        ],
    ),
    (
        "En la barra lateral",
        &[
            ("↑ / ↓", "Mover el cursor"),
            ("← / →", "Lugares / Dispositivos / Favoritos"),
            ("Enter", "Abrir en el panel activo"),
            ("Esc", "Volver al panel"),
        ],
    ),
    (
        "Con el mouse",
        &[
            ("clic", "Enfocar y seleccionar"),
            ("doble clic", "Abrir carpeta"),
            ("rueda", "Mover el cursor"),
            ("clic en lateral", "Abrir en el panel activo"),
            ("arrastrar borde", "Ancho de la barra lateral"),
        ],
    ),
];

/// One row: keys and what they do (`None` keys = group heading)
type Row = (Option<String>, String);

/// Scrollable list of key bindings
#[derive(Debug, Clone)]
pub struct HelpView {
    rows: Vec<Row>,
    scroll: usize,
    /// Rows visible in the last render, for paging
    page: usize,
}

impl HelpView {
    pub fn new(keymap: &KeyMap) -> Self {
        let mut rows: Vec<Row> = Vec::new();
        for group in GROUPS {
            push_heading(&mut rows, group);
            for action in Action::all().iter().filter(|a| a.group() == group) {
                let keys = keymap.keys(*action);
                let keys = if keys.is_empty() {
                    "—".to_string()
                } else {
                    keys.iter()
                        .map(|k| k.to_string())
                        .collect::<Vec<_>>()
                        .join(" / ")
                };
                rows.push((Some(keys), action.description().to_string()));
            }
        }
        for (heading, keys) in FIXED {
            push_heading(&mut rows, heading);
            rows.extend(
                keys.iter()
                    .map(|(k, d)| (Some(k.to_string()), d.to_string())),
            );
        }
        Self {
            rows,
            scroll: 0,
            page: 10,
        }
    }

    /// Scroll with a key; returns false when the help should close
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        let max = self.rows.len().saturating_sub(self.page);
        match key.code {
            KeyCode::Esc | KeyCode::F(1) | KeyCode::Enter | KeyCode::Char('q') => return false,
            KeyCode::Up | KeyCode::Char('k') => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll = (self.scroll + 1).min(max),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(self.page),
            KeyCode::PageDown | KeyCode::Char(' ') => {
                self.scroll = (self.scroll + self.page).min(max)
            }
            KeyCode::Home => self.scroll = 0,
            KeyCode::End => self.scroll = max,
            _ => {}
        }
        true
    }

    /// Scroll by `delta` rows (mouse wheel)
    pub fn scroll_by(&mut self, delta: isize) {
        let max = self.rows.len().saturating_sub(self.page);
        self.scroll = self.scroll.saturating_add_signed(delta).min(max);
    }

    /// Draw the help centered on `screen`; returns the area it covers
    pub fn render(&mut self, frame: &mut Frame, screen: Rect, theme: &Theme) -> Rect {
        let key_width = self
            .rows
            .iter()
            .filter_map(|(k, _)| k.as_ref())
            .map(|k| k.chars().count())
            .max()
            .unwrap_or(0);
        let desc_width = self
            .rows
            .iter()
            .map(|(_, d)| d.chars().count())
            .max()
            .unwrap_or(0);
        let width = ((key_width + desc_width + 7) as u16).min(screen.width.saturating_sub(2));
        let height = (self.rows.len() as u16 + 2).min(screen.height.saturating_sub(2));
        let area = Rect {
            x: screen.x + (screen.width - width) / 2,
            y: screen.y + (screen.height - height) / 2,
            width,
            height,
        };
        self.page = height.saturating_sub(2).max(1) as usize;
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(self.page));

        let key_style = fg(theme.accent);
        let heading = fg(theme.colors.warning).add_modifier(Modifier::BOLD);
        let lines: Vec<Line> = self
            .rows
            .iter()
            .skip(self.scroll)
            .take(self.page)
            .map(|(keys, text)| match keys {
                None => Line::from(Span::styled(text.clone(), heading)),
                Some(keys) => Line::from(vec![
                    Span::styled(format!("  {:<width$}", keys, width = key_width), key_style),
                    Span::raw(format!("  {}", text)),
                ]),
            })
            .collect();

        let more = self.scroll + self.page < self.rows.len();
        let footer = if self.scroll > 0 || more {
            " ↑↓ RePág AvPág desplazar · Esc cerrar "
        } else {
            " Esc cerrar "
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .style(fg(theme.dialog.foreground).bg(color(theme.dialog.background)))
            .border_style(fg(theme.dialog.border.color))
            .title(Span::styled(
                " Atajos de teclado ",
                Style::default().add_modifier(Modifier::BOLD),
            ))
            .title_bottom(Line::from(Span::styled(
                footer,
                fg(theme.foreground_inactive),
            )));
        frame.render_widget(Clear, area);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        area
    }
}

fn push_heading(rows: &mut Vec<Row>, heading: &str) {
    if !rows.is_empty() {
        rows.push((None, String::new()));
    }
    rows.push((None, heading.to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tlacuache_tui_core::config::{KeySpec, KeysConfig};

    #[test]
    fn lists_every_action_with_configured_keys() {
        let keys = KeysConfig {
            bindings: [("new_tab".to_string(), KeySpec::One("Ctrl+N".into()))].into(),
        };
        let (keymap, _) = KeyMap::from_config(&keys);
        let help = HelpView::new(&keymap);
        for action in Action::all() {
            assert!(
                help.rows.iter().any(|(_, d)| d == action.description()),
                "{}",
                action
            );
        }
        assert!(
            help.rows
                .contains(&(Some("Ctrl+N".into()), "Nueva pestaña".into()))
        );
        assert!(help.rows.contains(&(
            Some("Ctrl+H / Alt+.".into()),
            "Mostrar / ocultar archivos ocultos".into()
        )));
    }

    #[test]
    fn scrolls_within_bounds_and_closes() {
        let mut help = HelpView::new(&KeyMap::with_defaults());
        help.page = 10;
        assert!(help.handle_key(KeyEvent::from(KeyCode::Up)));
        assert_eq!(help.scroll, 0);
        help.handle_key(KeyEvent::from(KeyCode::End));
        assert_eq!(help.scroll, help.rows.len() - 10);
        help.handle_key(KeyEvent::from(KeyCode::Down));
        assert_eq!(help.scroll, help.rows.len() - 10);
        assert!(!help.handle_key(KeyEvent::from(KeyCode::Esc)));
        help.scroll_by(-3);
        assert_eq!(help.scroll, help.rows.len() - 13);
        help.scroll_by(100);
        assert_eq!(help.scroll, help.rows.len() - 10);
    }
}
