use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use crate::app::{ActionStatus, ActionStatusKind, App, KillRequest};

/// Ordered so the hints that clip first on an 80-column terminal are the least needed.
const DASHBOARD_KEY_HINTS: &str = "q quit  j/k move  enter jump  tab detail  / search  v view  space fold  s/S sort  n/N waiting  x kill";
const DASHBOARD_KEY_HINTS_WITH_UNREAD: &str = "q quit  j/k move  enter jump  tab detail  / search  v view  space fold  s/S sort  n/N waiting  d dismiss  x kill";
/// `s` is typed into the query, so the sort order cannot change while searching.
const SEARCH_KEY_HINTS: &str =
    "esc cancel  enter jump  ↑/↓ move  ranked by relevance; sort returns when cleared";
const DETAIL_VIEW_KEY_HINTS: &str =
    "esc/tab/q back  j/k scroll  pgup/pgdn page  g/G top/bottom  enter jump  x kill";

/// A kill waiting for confirmation wins over everything. A fresh jump or kill outcome wins
/// over the standing errors, which return once it expires.
pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let footer = if let Some(request) = app.kill_confirmation() {
        Line::from(kill_prompt(request).yellow().bold())
    } else if let Some(status) = app.action_status(Instant::now()) {
        Line::from(action_status_span(status))
    } else if let Some(error) = app.refresh_error() {
        Line::from(error.to_owned().red())
    } else if let Some(error) = app.seen_error() {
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
    if app.is_tracking_unread() {
        return DASHBOARD_KEY_HINTS_WITH_UNREAD;
    }
    DASHBOARD_KEY_HINTS
}

fn kill_prompt(request: &KillRequest) -> String {
    format!("kill {} (pid {})? y/n", request.session_name, request.pid)
}

fn action_status_span(status: &ActionStatus) -> Span<'static> {
    let message = status.message.clone();
    match status.kind {
        ActionStatusKind::Running => message.dim(),
        ActionStatusKind::Succeeded => message.green(),
        ActionStatusKind::SucceededWithHint => message.yellow(),
        ActionStatusKind::Failed => message.red(),
    }
}
