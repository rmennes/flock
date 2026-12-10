use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::pending_request_view;
use crate::app::{ActionStatus, ActionStatusKind, App, KillRequest, Panel, TableRow};
use crate::history::HistoryScreen;

/// `s` is typed into the query, so the sort order cannot change while searching.
const SEARCH_KEY_HINTS: &str =
    "esc cancel  enter jump  ↑/↓ move  ranked by relevance; sort returns when cleared";

const RENAME_KEY_HINTS: &str = "esc cancel  enter save  an empty nickname clears it";
const HISTORY_KEY_HINTS: &str =
    "? help  esc back  j/k move  pgup/pgdn page  / search  y copy resume command";
const HISTORY_FILTERED_KEY_HINTS: &str =
    "? help  esc clear filter  j/k move  pgup/pgdn page  / edit search  y copy resume command";
const HISTORY_SEARCH_KEY_HINTS: &str =
    "esc clear  enter keep filter  ↑/↓ move  pgup/pgdn page  matches title, project, branch, id";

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
    frame.render_widget(Line::from(key_hints(app).dim()), area);
}

/// Ordered so the hints that clip first on an 80-column terminal are the least needed.
fn key_hints(app: &App) -> String {
    if app.rename_input().is_some() {
        return RENAME_KEY_HINTS.to_owned();
    }
    if let Some(screen) = app.history() {
        return history_key_hints(screen).to_owned();
    }
    if app.detail_view().is_none() && app.search_query().is_some() {
        return SEARCH_KEY_HINTS.to_owned();
    }
    let approval_hints = app.approval_hints(Instant::now());
    let mut hints: Vec<&str> = approval_hints.as_deref().into_iter().collect();
    if app.detail_view().is_some() {
        hints.extend(detail_view_hints(app));
    } else {
        hints.extend(browse_hints(app));
    }
    hints.join("  ")
}

fn history_key_hints(screen: &HistoryScreen) -> &'static str {
    if screen.is_editing_query() {
        HISTORY_SEARCH_KEY_HINTS
    } else if screen.is_filtered() {
        HISTORY_FILTERED_KEY_HINTS
    } else {
        HISTORY_KEY_HINTS
    }
}

fn detail_view_hints(app: &App) -> Vec<&'static str> {
    let mut hints = vec!["enter jump", "esc back", "j/k scroll"];
    hints.extend(session_action_hints(app));
    hints.push("? help");
    hints
}

fn browse_hints(app: &App) -> Vec<&'static str> {
    let mut hints = selected_row_hints(app);
    hints.extend(["? help", "/ search"]);
    if app.has_session_needing_you() {
        hints.push("n/N waiting");
    }
    hints
}

fn selected_row_hints(app: &App) -> Vec<&'static str> {
    let mut hints = Vec::new();
    match app.selected_row() {
        Some(TableRow::EarlierSubagents(_)) => hints.push("enter show all"),
        Some(TableRow::Group(_) | TableRow::Subagent(_)) => {
            if app.selected_session().is_some() {
                hints.push("enter jump");
            }
            hints.push("space fold");
        }
        Some(TableRow::Session(_)) => {
            hints.push("enter jump");
            if app.can_fold_selected_session() {
                hints.push("space fold");
            }
        }
        None => return hints,
    }
    if app.selected_session().is_some() {
        hints.push("tab detail");
    }
    if app.can_pin_selected() {
        hints.push("p pin");
    }
    if app.can_rename_selected() {
        hints.push("r rename");
    }
    hints.extend(session_action_hints(app));
    if app.can_dismiss_selected() {
        hints.push("d dismiss");
    }
    hints
}

fn session_action_hints(app: &App) -> Vec<&'static str> {
    let mut hints = Vec::new();
    if app.has_live_selection() {
        hints.extend(["o open", "y copy"]);
    }
    if app.can_open_selected_pull_request() {
        hints.push("O PR");
    }
    if app.can_kill_selected() {
        let is_subagent_row = app.selected_subagent().is_some();
        hints.push(if is_subagent_row {
            "x kill session"
        } else {
            "x kill"
        });
    }
    hints
}

fn kill_prompt(request: &KillRequest) -> String {
    let session = format!("{} (pid {})", request.session_name, request.pid);
    match &request.subagent_name {
        Some(subagent) => format!("kill {session}, which runs subagent {subagent}? y/n"),
        None => format!("kill {session}? y/n"),
    }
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
