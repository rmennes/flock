//! Asking for, confirming and refusing the kill of a session.

use super::mode::Overlay;
use super::{App, TableRow};
use crate::model::{Agent, Session, SessionProcess};

/// A session's process to stop; once confirmed, the event loop signals it and reports with
/// [`App::finish_kill`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KillRequest {
    pub session_name: String,
    pub agent: Agent,
    pub process: SessionProcess,
    /// Set when the kill was asked from a subagent row; the whole session still dies.
    pub subagent_type: Option<String>,
}

impl App {
    /// A subagent runs inside its session's process, so killing one means killing its session.
    pub(super) fn ask_to_kill_selected(&mut self) {
        if self.in_flight.is_killing {
            return;
        }
        let Some(session) = self.session_to_kill() else {
            return self.fail("select a single session to kill");
        };
        if !session.agent.can_be_killed() {
            let message = format!(
                "stopping an {} session is not supported yet",
                session.agent.name()
            );
            self.fail(message);
            return;
        }
        let Some(process) = session.process.clone() else {
            let message = format!("cannot kill {}: it has no process", session.name);
            self.fail(message);
            return;
        };
        let request = KillRequest {
            session_name: session.name.clone(),
            agent: session.agent,
            process,
            subagent_type: self
                .selected_subagent()
                .map(|subagent| subagent.agent_type.clone()),
        };
        self.open_overlay(Overlay::KillConfirmation(request));
    }

    fn session_to_kill(&self) -> Option<&Session> {
        if let TableRow::EarlierSubagents(_) = self.selected_row()? {
            return None;
        }
        self.selected_session()
    }

    pub fn can_kill_selected(&self) -> bool {
        self.session_to_kill()
            .is_some_and(|session| session.agent.can_be_killed())
    }

    pub(super) fn confirm_kill(&mut self) {
        let confirmation = self.kill_confirmation().cloned();
        self.close_overlay();
        if let Some(request) = confirmation {
            self.request_kill(request);
        }
    }
}

#[cfg(test)]
mod tests;
