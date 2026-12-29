//! Hand-offs to the event loop: jumps, kills, actions and notifications it runs off the UI thread.

use std::path::PathBuf;

use super::{ActionStatusKind, App, KillRequest};
use crate::actions::ActionRequest;
use crate::jump::JumpOutcome;
use crate::model::Location;
use crate::notify::PendingNotification;

/// A jump the event loop should run off the UI thread, then report with
/// [`App::finish_jump`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpRequest {
    pub location: Location,
    pub cwd: PathBuf,
}

impl App {
    pub(super) fn request_kill(&mut self, request: KillRequest) {
        self.in_flight.is_killing = true;
        self.show_action_status(
            ActionStatusKind::Running,
            format!("killing {}…", request.session_name),
        );
        self.requested_kill = Some(request);
    }

    /// Hands the event loop the kill the user confirmed, if any.
    pub fn take_kill_request(&mut self) -> Option<KillRequest> {
        self.requested_kill.take()
    }

    pub fn finish_kill(&mut self, request: &KillRequest, result: anyhow::Result<()>) {
        self.in_flight.is_killing = false;
        let (kind, message) = match result {
            Ok(()) => (
                ActionStatusKind::Succeeded,
                format!(
                    "sent SIGTERM to {} (pid {})",
                    request.session_name, request.process.pid
                ),
            ),
            Err(error) => (
                ActionStatusKind::Failed,
                format!("kill {} failed: {error:#}", request.session_name),
            ),
        };
        self.show_action_status(kind, message);
    }

    pub(super) fn request_action(&mut self, request: ActionRequest) {
        if self.in_flight.is_running_action {
            return;
        }
        self.in_flight.is_running_action = true;
        self.show_action_status(
            ActionStatusKind::Running,
            request.task.running_message().to_owned(),
        );
        self.requested_action = Some(request);
    }

    /// Hands the event loop the open or copy the user asked for, if any.
    pub fn take_action_request(&mut self) -> Option<ActionRequest> {
        self.requested_action.take()
    }

    pub fn finish_action(&mut self, request: &ActionRequest, result: anyhow::Result<()>) {
        self.in_flight.is_running_action = false;
        match result {
            Ok(()) => {
                self.succeed(request.success_message.clone());
            }
            Err(error) => {
                self.fail(format!("{}: {error:#}", request.task.failure_prefix()));
            }
        }
    }

    pub(super) fn request_jump_to_selected(&mut self) {
        if self.in_flight.jump_target.is_some() {
            return;
        }
        let Some(session) = self.selected_session() else {
            return;
        };
        let target = session.name.clone();
        self.requested_jump = Some(JumpRequest {
            location: session.location.clone(),
            cwd: session.cwd.clone(),
        });
        self.show_action_status(ActionStatusKind::Running, format!("jumping to {target}…"));
        self.in_flight.jump_target = Some(target);
        self.mark_selected_session_seen();
    }

    /// Hands the event loop the jump the user asked for, if any.
    pub fn take_jump_request(&mut self) -> Option<JumpRequest> {
        self.requested_jump.take()
    }

    pub fn finish_jump(&mut self, result: anyhow::Result<JumpOutcome>) {
        let target = self.in_flight.jump_target.take().unwrap_or_default();
        let has_unread_reason = matches!(result, Ok(JumpOutcome::AppActivatedBecause(_)));
        let (kind, message) = match result {
            Ok(JumpOutcome::Focused) => {
                (ActionStatusKind::Succeeded, format!("jumped to {target}"))
            }
            Ok(JumpOutcome::AppActivated) => (
                ActionStatusKind::Succeeded,
                format!("jumped to {target}'s app; its window was not selected"),
            ),
            Ok(JumpOutcome::AppActivatedBecause(reason)) => (
                ActionStatusKind::SucceededWithHint,
                format!("jumped to {target}'s app only: {reason}"),
            ),
            Ok(JumpOutcome::FocusedWithHint(hint)) => (
                ActionStatusKind::SucceededWithHint,
                format!("jumped to {target}; {hint}"),
            ),
            Err(error) => (
                ActionStatusKind::Failed,
                format!("jump to {target} failed: {error:#}"),
            ),
        };
        if kind != ActionStatusKind::Failed && !has_unread_reason && self.should_exit_on_jump {
            self.should_quit = true;
        }
        self.show_action_status(kind, message);
    }

    pub fn set_terminal_focus(&mut self, is_focused: bool) {
        self.is_terminal_focused = is_focused;
        if let Some(notifier) = self.notifier.as_mut() {
            notifier.set_focused(is_focused);
        }
    }

    pub fn is_notifying(&self) -> bool {
        self.notifier.is_some()
    }

    /// Hands the event loop the notification to deliver off the UI thread, if any.
    pub fn take_pending_notification(&mut self) -> Option<PendingNotification> {
        self.notifier.as_mut()?.take_pending()
    }

    pub fn finish_notification(&mut self, result: anyhow::Result<()>) {
        if let Some(notifier) = self.notifier.as_mut() {
            notifier.finish_delivery(result);
        }
    }
}

#[cfg(test)]
mod tests;
