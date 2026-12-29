//! The footer line: the latest jump, kill or action outcome and the standing errors.

use std::time::{Duration, Instant};

use super::{App, KillRequest};
use crate::notify::Notifier;

pub(super) const ACTION_STATUS_LIFETIME: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionStatus {
    pub kind: ActionStatusKind,
    pub message: String,
    shown_at: Instant,
}

/// What the footer line shows instead of the key hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterMessage<'a> {
    KillConfirmation(&'a KillRequest),
    ActionStatus(&'a ActionStatus),
    Error {
        text: &'a str,
        severity: ErrorSeverity,
    },
    /// Some providers failed, but not the one of the selected session. A pending request
    /// that only the footer shows takes the line instead.
    PartialFailure(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionStatusKind {
    Running,
    Succeeded,
    /// The jump worked, but not completely; the message says what the user can change.
    SucceededWithHint,
    Failed,
}

fn standing_error(text: &str) -> FooterMessage<'_> {
    FooterMessage::Error {
        text,
        severity: ErrorSeverity::Error,
    }
}

impl App {
    pub(super) fn clear_finished_action_status(&mut self) {
        let is_running = self
            .action_status
            .as_ref()
            .is_some_and(|status| status.kind == ActionStatusKind::Running);
        if !is_running {
            self.action_status = None;
        }
    }

    /// The outcome of the latest jump or kill, until it is a few seconds old. A running
    /// jump stays until it finishes.
    pub fn action_status(&self, now: Instant) -> Option<&ActionStatus> {
        self.action_status.as_ref().filter(|status| {
            status.kind == ActionStatusKind::Running
                || now.saturating_duration_since(status.shown_at) < ACTION_STATUS_LIFETIME
        })
    }

    /// A kill waiting for confirmation wins over everything. A fresh jump or kill outcome
    /// wins over the standing errors, which return once it expires.
    pub fn footer_message(&self, now: Instant) -> Option<FooterMessage<'_>> {
        if let Some(request) = self.kill_confirmation() {
            return Some(FooterMessage::KillConfirmation(request));
        }
        if let Some(status) = self.action_status(now) {
            return Some(FooterMessage::ActionStatus(status));
        }
        let notification_error = self.notifier.as_ref().and_then(Notifier::delivery_error);
        let provider_error = self.diagnostics.refresh_error.as_deref();
        let (total_failure, partial_failure) = if self.listing.is_partial_failure() {
            (None, provider_error)
        } else {
            (provider_error, None)
        };
        let standing_errors = [
            total_failure,
            self.diagnostics.seen_error.as_deref(),
            self.diagnostics.marks_error.as_deref(),
            self.diagnostics.cost_error.as_deref(),
            notification_error,
        ];
        let error = standing_errors
            .into_iter()
            .flatten()
            .next()
            .map(standing_error);
        error
            .or_else(|| partial_failure.map(|text| self.partial_failure_message(text)))
            .or_else(|| {
                self.diagnostics
                    .watch_error
                    .as_deref()
                    .map(|text| FooterMessage::Error {
                        text,
                        severity: ErrorSeverity::Warning,
                    })
            })
    }

    /// Another provider's failure gives way to the selected session's request; the failure
    /// of the selected session's own provider does not.
    fn partial_failure_message<'a>(&self, text: &'a str) -> FooterMessage<'a> {
        let is_selected_stale = self
            .selected_session()
            .is_some_and(|session| self.listing.is_stale(&session.session_id));
        if is_selected_stale {
            standing_error(text)
        } else {
            FooterMessage::PartialFailure(text)
        }
    }

    pub(super) fn fail(&mut self, message: impl Into<String>) {
        self.show_action_status(ActionStatusKind::Failed, message.into());
    }

    pub(super) fn succeed(&mut self, message: impl Into<String>) {
        self.show_action_status(ActionStatusKind::Succeeded, message.into());
    }

    pub(super) fn show_action_status(&mut self, kind: ActionStatusKind, message: String) {
        self.action_status = Some(ActionStatus {
            kind,
            message,
            shown_at: Instant::now(),
        });
    }
}

#[cfg(test)]
mod tests;
