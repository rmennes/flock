use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;

use crate::app::App;

const KEY_HINTS: &str = "q quit  j/k move";

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let footer = if let Some(error) = app.refresh_error() {
        Line::from(error.to_owned().red())
    } else if let Some(error) = app.watch_error() {
        Line::from(error.to_owned().yellow())
    } else {
        Line::from(KEY_HINTS.dim())
    };
    frame.render_widget(footer, area);
}
