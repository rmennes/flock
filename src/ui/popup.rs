use ratatui::Frame;
use ratatui::layout::Constraint;
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};

use super::{panel, theme};

const POPUP_PADDING: u16 = 4;
const BORDER_ROWS: u16 = 2;

pub(super) fn render(frame: &mut Frame, title: &str, lines: Vec<Line<'static>>) {
    let content_width = lines.iter().map(Line::width).max().unwrap_or(0);
    let width = u16::try_from(content_width).unwrap_or(u16::MAX);
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let popup_area = frame.area().centered(
        Constraint::Length(width.saturating_add(POPUP_PADDING)),
        Constraint::Length(height.saturating_add(BORDER_ROWS)),
    );
    frame.render_widget(Clear, popup_area);
    frame.render_widget(
        Paragraph::new(lines).block(panel(title, theme::POPUP_BORDER)),
        popup_area,
    );
}
