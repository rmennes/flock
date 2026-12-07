use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use crate::app::{App, JumpStatus, JumpStatusKind};

const BROWSE_KEY_HINTS: &str = "q quit  j/k move  enter jump  / search  n/N next waiting";
const SEARCH_KEY_HINTS: &str = "esc cancel  enter jump  up/down move  ctrl-c quit";

/// A fresh jump outcome wins over the standing errors, which return once it expires.
pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let footer = if let Some(status) = app.jump_status(Instant::now()) {
        Line::from(jump_status_span(status))
    } else if let Some(error) = app.refresh_error() {
        Line::from(error.to_owned().red())
    } else if let Some(error) = app.watch_error() {
        Line::from(error.to_owned().yellow())
    } else if app.search_query().is_some() {
        Line::from(SEARCH_KEY_HINTS.dim())
    } else {
        Line::from(BROWSE_KEY_HINTS.dim())
    };
    frame.render_widget(footer, area);
}

fn jump_status_span(status: &JumpStatus) -> Span<'static> {
    let message = status.message.clone();
    match status.kind {
        JumpStatusKind::Running => message.dim(),
        JumpStatusKind::Succeeded => message.green(),
        JumpStatusKind::SucceededWithHint => message.yellow(),
        JumpStatusKind::Failed => message.red(),
    }
}
