use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::pending_request_view;
use crate::app::{
    ActionStatus, ActionStatusKind, App, ErrorSeverity, FooterMessage, KeyContext, KillRequest,
    Panel,
};

/// `s` is typed into the query, so the sort order cannot change while searching.
const SEARCH_NOTE: &str = "ranked by relevance; sort returns when cleared";
const RENAME_NOTE: &str = "an empty nickname clears it";
const HISTORY_QUERY_NOTE: &str = "matches title, project, branch, id";

pub(super) fn render(frame: &mut Frame, area: Rect, app: &App) {
    let now = Instant::now();
    let message = app.footer_message(now);
    let request_summary = hidden_panel_request_summary(app, now);
    let footer = match (message, request_summary) {
        (None | Some(FooterMessage::PartialFailure(_)), Some(summary)) => {
            Line::from(summary.yellow())
        }
        (Some(message), _) => footer_message_line(message),
        (None, None) => {
            render_key_hints(frame, area, app, now);
            return;
        }
    };
    frame.render_widget(footer, area);
}

fn footer_message_line(message: FooterMessage) -> Line<'static> {
    match message {
        FooterMessage::KillConfirmation(request) => {
            Line::from(kill_prompt(request).yellow().bold())
        }
        FooterMessage::ActionStatus(status) => Line::from(action_status_span(status)),
        FooterMessage::Error { text, severity } => {
            let text = text.to_owned();
            match severity {
                ErrorSeverity::Error => Line::from(text.red()),
                ErrorSeverity::Warning => Line::from(text.yellow()),
            }
        }
        FooterMessage::PartialFailure(text) => Line::from(text.to_owned().red()),
    }
}

fn hidden_panel_request_summary(app: &App, now: Instant) -> Option<String> {
    if app.panel_visibility().is_visible(Panel::Detail) || app.detail_view().is_some() {
        return None;
    }
    let summary = pending_request_view::summary(app.selected_session()?)?;
    match app.approval_hints(now) {
        Some(hints) => Some(format!("{hints}  {summary}")),
        None => Some(summary),
    }
}

fn render_key_hints(frame: &mut Frame, area: Rect, app: &App, now: Instant) {
    frame.render_widget(Line::from(key_hints(app, now).dim()), area);
}

/// Ordered so the hints that clip first on an 80-column terminal are the least needed.
fn key_hints(app: &App, now: Instant) -> String {
    let context = app.mode_key_context();
    let mut hints: Vec<&str> = Vec::new();
    let approval_hints = app.approval_hints(now);
    if matches!(context, KeyContext::Browse | KeyContext::Detail) {
        hints.extend(approval_hints.as_deref());
    }
    hints.extend(app.footer_key_hints());
    hints.extend(trailing_note(context));
    hints.join("  ")
}

fn trailing_note(context: KeyContext) -> Option<&'static str> {
    match context {
        KeyContext::Search => Some(SEARCH_NOTE),
        KeyContext::Rename => Some(RENAME_NOTE),
        KeyContext::HistoryQuery => Some(HISTORY_QUERY_NOTE),
        _ => None,
    }
}

fn kill_prompt(request: &KillRequest) -> String {
    let session = format!("{} (pid {})", request.session_name, request.process.pid);
    match &request.subagent_type {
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
