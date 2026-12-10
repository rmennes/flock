//! Kills and actions the event loop runs off the UI thread, one of each at a time.

use super::{ActionStatusKind, App, KillRequest};
use crate::actions::ActionRequest;

impl App {
    pub(super) fn request_kill(&mut self, request: KillRequest) {
        self.is_killing = true;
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
        self.is_killing = false;
        let (kind, message) = match result {
            Ok(()) => (
                ActionStatusKind::Succeeded,
                format!(
                    "sent SIGTERM to {} (pid {})",
                    request.session_name, request.pid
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
        if self.is_running_action {
            return;
        }
        self.is_running_action = true;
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
        self.is_running_action = false;
        match result {
            Ok(()) => {
                self.show_action_status(
                    ActionStatusKind::Succeeded,
                    request.success_message.clone(),
                );
            }
            Err(error) => {
                let message = format!("{}: {error:#}", request.task.failure_prefix());
                self.show_action_status(ActionStatusKind::Failed, message);
            }
        }
    }
}
