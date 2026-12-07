use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;

use crate::app::App;

const KEY_HINTS: &str = "q quit  j/k move";

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let footer = match app.refresh_error() {
        Some(error) => Line::from(error.to_owned().red()),
        None => Line::from(KEY_HINTS.dim()),
    };
    frame.render_widget(footer, area);
}
