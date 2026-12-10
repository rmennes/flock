use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::pending_request_view;
use crate::app::{ActionStatus, ActionStatusKind, App, KillRequest, Panel, PanelVisibility};

const PANEL_STRIP_GAP: u16 = 2;

/// `s` is typed into the query, so the sort order cannot change while searching.
const SEARCH_KEY_HINTS: &str =
    "esc cancel  enter jump  ↑/↓ move  ranked by relevance; sort returns when cleared";

const RENAME_KEY_HINTS: &str = "esc cancel  enter save  an empty nickname clears it";
const HISTORY_KEY_HINTS: &str = "? help  esc back  j/k move  y copy resume command";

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
    } else if let Some(error) = app.marks_error() {
        Line::from(error.to_owned().red())
    } else if let Some(error) = app.cost_error() {
        Line::from(error.to_owned().red())
    } else if let Some(error) = app.notification_error() {
        Line::from(error.to_owned().red())
    } else if let Some(error) = app.watch_error() {
        Line::from(error.to_owned().yellow())
    } else if let Some(request_summary) = hidden_panel_request_summary(app) {
        Line::from(request_summary.yellow())
    } else {
        render_key_hints(frame, area, app);
        return;
    };
    frame.render_widget(footer, area);
}

fn hidden_panel_request_summary(app: &App) -> Option<String> {
    if app.panel_visibility().is_visible(Panel::Detail) || app.detail_view().is_some() {
        return None;
    }
    let summary = pending_request_view::summary(app.selected_session()?)?;
    match app.approval_hints(Instant::now()) {
        Some(hints) => Some(format!("{hints}  {summary}")),
        None => Some(summary),
    }
}

fn render_key_hints(frame: &mut Frame, area: Rect, app: &App) {
    let hints = key_hints(app);
    let hints_width = u16::try_from(hints.chars().count()).unwrap_or(u16::MAX);
    frame.render_widget(Line::from(hints.dim()), area);
    if app.history().is_some()
        || app.detail_view().is_some()
        || app.search_query().is_some()
        || app.rename_input().is_some()
    {
        return;
    }
    let strip = panel_strip(app.panel_visibility());
    let strip_width = u16::try_from(strip.width()).unwrap_or(u16::MAX);
    let needed_width = hints_width
        .saturating_add(PANEL_STRIP_GAP)
        .saturating_add(strip_width);
    if needed_width > area.width {
        return;
    }
    let strip_area = Rect {
        x: area.right() - strip_width,
        width: strip_width,
        ..area
    };
    frame.render_widget(strip, strip_area);
}

fn panel_strip(visibility: PanelVisibility) -> Line<'static> {
    let spans = Panel::ALL.into_iter().flat_map(|panel| {
        let label = format!("{} {}", panel.digit(), panel.name());
        let styled_label = if visibility.is_visible(panel) {
            label.bold()
        } else {
            label.dim()
        };
        [styled_label, Span::raw("  ")]
    });
    let mut spans: Vec<Span<'static>> = spans.collect();
    spans.pop();
    Line::from(spans)
}

/// Ordered so the hints that clip first on an 80-column terminal are the least needed.
fn key_hints(app: &App) -> String {
    if app.rename_input().is_some() {
        return RENAME_KEY_HINTS.to_owned();
    }
    if app.history().is_some() {
        return HISTORY_KEY_HINTS.to_owned();
    }
    let mut hints: Vec<&str> = if app.detail_view().is_some() {
        vec!["? help", "esc back", "j/k scroll", "enter jump"]
    } else if app.search_query().is_some() {
        return SEARCH_KEY_HINTS.to_owned();
    } else {
        browse_hints(app)
    };
    let approval_hints = app.approval_hints(Instant::now());
    hints.extend(approval_hints.as_deref());
    if app.can_kill_selected() {
        hints.push("x kill");
    }
    hints.extend(session_action_hints(app));
    hints.join("  ")
}

fn session_action_hints(app: &App) -> Vec<&'static str> {
    if !app.has_live_selection() {
        return Vec::new();
    }
    let mut hints = vec!["o open", "y copy"];
    if app.can_open_selected_pull_request() {
        hints.push("O PR");
    }
    hints
}

fn browse_hints(app: &App) -> Vec<&'static str> {
    let mut hints = vec!["? help", "q quit", "j/k move", "enter jump", "/ search"];
    if app.has_session_needing_you() {
        hints.push("n/N waiting");
    }
    if app.can_dismiss_selected() {
        hints.push("d dismiss");
    }
    hints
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
