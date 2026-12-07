use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use crate::app::{App, JumpStatus, JumpStatusKind};

/// Ordered so the hints that clip first on an 80-column terminal are the least needed.
const DASHBOARD_KEY_HINTS: &str =
    "q quit  j/k move  enter jump  tab detail  / search  v view  space fold  s/S sort  n/N waiting";
/// `s` is typed into the query, so the sort order cannot change while searching.
const SEARCH_KEY_HINTS: &str =
    "esc cancel  enter jump  ↑/↓ move  ranked by relevance; sort returns when cleared";
const DETAIL_VIEW_KEY_HINTS: &str =
    "esc/tab/q back  j/k scroll  pgup/pgdn page  g/G top/bottom  enter jump";

/// A fresh jump outcome wins over the standing errors, which return once it expires.
pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let footer = if let Some(status) = app.jump_status(Instant::now()) {
        Line::from(jump_status_span(status))
    } else if let Some(error) = app.refresh_error() {
        Line::from(error.to_owned().red())
    } else if let Some(error) = app.watch_error() {
        Line::from(error.to_owned().yellow())
    } else {
        Line::from(key_hints(app).dim())
    };
    frame.render_widget(footer, area);
}

fn key_hints(app: &App) -> &'static str {
    if app.detail_view().is_some() {
        return DETAIL_VIEW_KEY_HINTS;
    }
    if app.search_query().is_some() {
        return SEARCH_KEY_HINTS;
    }
    DASHBOARD_KEY_HINTS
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
