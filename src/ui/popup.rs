use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};

use super::{detail_screen, panel, theme};

const POPUP_PADDING: u16 = 4;
const BORDER_ROWS: u16 = 2;

pub(super) fn render(frame: &mut Frame, title: &str, lines: Vec<Line<'static>>) {
    let area = popup_area(frame.area(), &lines);
    draw(
        frame,
        area,
        Paragraph::new(lines).block(panel(title, theme::POPUP_BORDER)),
    );
}

/// Shows the lines from `scroll_offset` on, with the position and the scroll keys in the
/// bottom border while they do not all fit.
pub(super) fn render_scrollable(
    frame: &mut Frame,
    title: &str,
    lines: Vec<Line<'static>>,
    scroll_offset: u16,
) {
    let area = popup_area(frame.area(), &lines);
    let visible_rows = visible_rows(frame.area(), &lines);
    let scroll_offset = scroll_offset.min(max_scroll_offset(visible_rows, lines.len()));
    let mut block = panel(title, theme::POPUP_BORDER);
    if lines.len() > usize::from(visible_rows) {
        block = block
            .title_bottom(Line::from(" ↑/↓ pgup/pgdn scroll ".dim()))
            .title_bottom(detail_screen::scroll_position(
                scroll_offset,
                visible_rows,
                lines.len(),
            ));
    }
    draw(
        frame,
        area,
        Paragraph::new(lines)
            .block(block)
            .scroll((scroll_offset, 0)),
    );
}

/// How many content rows the popup for `lines` gets in `frame_area`.
pub(super) fn visible_rows(frame_area: Rect, lines: &[Line<'static>]) -> u16 {
    popup_area(frame_area, lines)
        .height
        .saturating_sub(BORDER_ROWS)
}

pub(super) fn max_scroll_offset(visible_rows: u16, line_count: usize) -> u16 {
    u16::try_from(line_count.saturating_sub(usize::from(visible_rows))).unwrap_or(u16::MAX)
}

fn popup_area(frame_area: Rect, lines: &[Line<'static>]) -> Rect {
    let content_width = lines.iter().map(Line::width).max().unwrap_or(0);
    let width = u16::try_from(content_width).unwrap_or(u16::MAX);
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    frame_area.centered(
        Constraint::Length(width.saturating_add(POPUP_PADDING).min(frame_area.width)),
        Constraint::Length(height.saturating_add(BORDER_ROWS).min(frame_area.height)),
    )
}

fn draw(frame: &mut Frame, area: Rect, popup: Paragraph<'_>) {
    let screen = frame.area();
    frame.buffer_mut().set_style(screen, theme::backdrop());
    frame.render_widget(Clear, area);
    frame.render_widget(popup, area);
}
