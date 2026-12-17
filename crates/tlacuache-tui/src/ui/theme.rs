//! Conversion of core theme colors to ratatui styles

use ratatui::style::{Color, Style};
use tlacuache_tui_core::theme::{ColorPair, ThemeColor};

/// Ratatui color for a theme color; ANSI colors use the named variants so
/// 16-color terminals get plain SGR codes
pub fn color(c: ThemeColor) -> Color {
    const ANSI: [Color; 16] = [
        Color::Black,
        Color::Red,
        Color::Green,
        Color::Yellow,
        Color::Blue,
        Color::Magenta,
        Color::Cyan,
        Color::Gray,
        Color::DarkGray,
        Color::LightRed,
        Color::LightGreen,
        Color::LightYellow,
        Color::LightBlue,
        Color::LightMagenta,
        Color::LightCyan,
        Color::White,
    ];
    match c {
        ThemeColor::Reset => Color::Reset,
        ThemeColor::Ansi(i) => ANSI.get(i as usize).copied().unwrap_or(Color::Reset),
        ThemeColor::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Style with only a foreground color
pub fn fg(c: ThemeColor) -> Style {
    Style::default().fg(color(c))
}

/// Style with the background and foreground of a pair
pub fn pair(p: ColorPair) -> Style {
    Style::default()
        .fg(color(p.foreground))
        .bg(color(p.background))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_ansi_and_rgb() {
        assert_eq!(color(ThemeColor::Ansi(6)), Color::Cyan);
        assert_eq!(color(ThemeColor::Ansi(15)), Color::White);
        assert_eq!(color(ThemeColor::Rgb(1, 2, 3)), Color::Rgb(1, 2, 3));
        assert_eq!(color(ThemeColor::Reset), Color::Reset);
    }
}
