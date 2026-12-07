use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;

use crate::app::App;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let summary = format!(
        "  {} sessions, {} need you",
        app.sessions().len(),
        app.inbox_count()
    );
    frame.render_widget(Line::from(vec!["flock".bold(), summary.into()]), area);
}
