use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;

use crate::search::QueryInput;

const PROMPT: &str = "/";
const RENAME_PROMPT: &str = "nickname: ";

pub(super) fn render(
    frame: &mut Frame,
    area: Rect,
    query: &QueryInput,
    (shown, total): (usize, usize),
) {
    let match_count = format!(" {shown}/{total} ");
    let [query_area, count_area] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(u16::try_from(match_count.len()).unwrap_or(u16::MAX)),
    ])
    .areas(area);
    frame.render_widget(
        Line::from(vec![PROMPT.bold(), query.text().into()]),
        query_area,
    );
    frame.render_widget(Line::from(match_count.dim()).right_aligned(), count_area);
    frame.set_cursor_position(cursor_position(query_area, PROMPT, query));
}

pub(super) fn render_rename(frame: &mut Frame, area: Rect, nickname: &QueryInput) {
    frame.render_widget(
        Line::from(vec![RENAME_PROMPT.bold(), nickname.text().into()]),
        area,
    );
    frame.set_cursor_position(cursor_position(area, RENAME_PROMPT, nickname));
}

fn cursor_position(query_area: Rect, prompt: &str, query: &QueryInput) -> Position {
    let text_before_cursor: String = query.text().chars().take(query.cursor()).collect();
    let cursor_column = u16::try_from(Line::from(format!("{prompt}{text_before_cursor}")).width())
        .unwrap_or(u16::MAX);
    Position::new(
        (query_area.x + cursor_column).min(query_area.right().saturating_sub(1)),
        query_area.y,
    )
}
