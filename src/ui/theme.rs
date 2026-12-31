use ratatui::style::{Color, Modifier, Style};

pub(super) const TABLE_BORDER: Color = Color::Blue;
pub(super) const DETAIL_BORDER: Color = Color::Gray;
pub(super) const USAGE_BORDER: Color = Color::Cyan;
pub(super) const CONTEXT_BORDER: Color = Color::Magenta;
pub(super) const POPUP_BORDER: Color = Color::Cyan;
pub(super) const ACCENT: Color = Color::Cyan;

pub(super) const TABLE_HEADER_ROWS: u16 = 1;
pub(super) const COLUMN_SPACING: u16 = 1;

/// Everything behind a popup. Reverse video is left on, so the row the popup acts on stays
/// marked.
pub(super) fn backdrop() -> Style {
    Style::new()
        .fg(Color::DarkGray)
        .bg(Color::Reset)
        .remove_modifier(Modifier::BOLD)
}

pub(super) fn pin_marker() -> Style {
    Style::new().fg(Color::Yellow)
}

pub(super) fn match_highlight() -> Style {
    Style::new()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
}

pub(super) fn panel_digit() -> Style {
    Style::new().yellow().not_bold()
}

pub(super) fn error() -> Style {
    Style::new().fg(Color::LightRed)
}
