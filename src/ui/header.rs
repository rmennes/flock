use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;

use crate::app::App;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let session_count = format!("  {} sessions, ", app.sessions().len());
    let inbox = format!("{} need you", app.inbox_count());
    let inbox = if app.inbox_count() > 0 {
        inbox.bold().red()
    } else {
        inbox.dim()
    };
    frame.render_widget(
        Line::from(vec!["flock".bold(), session_count.into(), inbox]),
        area,
    );
}
