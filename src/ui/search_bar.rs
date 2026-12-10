use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;

use crate::app::App;
use crate::search::QueryInput;

const PROMPT: &str = "/";
const RENAME_PROMPT: &str = "nickname: ";

pub fn render(frame: &mut Frame, area: Rect, app: &App, query: &QueryInput) {
    let match_count = format!(
        " {}/{} ",
        app.visible_sessions().count(),
        app.sessions().len()
    );
    let [query_area, count_area] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(match_count.len() as u16),
    ])
    .areas(area);
    frame.render_widget(
        Line::from(vec![PROMPT.bold(), query.text().into()]),
        query_area,
    );
    frame.render_widget(Line::from(match_count.dim()).right_aligned(), count_area);
    frame.set_cursor_position(cursor_position(query_area, PROMPT, query));
}

pub fn render_rename(frame: &mut Frame, area: Rect, nickname: &QueryInput) {
    frame.render_widget(
        Line::from(vec![RENAME_PROMPT.bold(), nickname.text().into()]),
        area,
    );
    frame.set_cursor_position(cursor_position(area, RENAME_PROMPT, nickname));
}

fn cursor_position(query_area: Rect, prompt: &str, query: &QueryInput) -> Position {
    let text_before_cursor: String = query.text().chars().take(query.cursor()).collect();
    let cursor_column = Line::from(format!("{prompt}{text_before_cursor}")).width() as u16;
    Position::new(
        (query_area.x + cursor_column).min(query_area.right().saturating_sub(1)),
        query_area.y,
    )
}
