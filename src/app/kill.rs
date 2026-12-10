//! Asking for, confirming and refusing the kill of a session.

use crossterm::event::{KeyCode, KeyEvent};

use super::mode::Overlay;
use super::{App, TableRow};
use crate::model::{Attention, Session};

/// A session's process to stop; once confirmed, the event loop signals it and reports with
/// [`App::finish_kill`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KillRequest {
    pub session_name: String,
    pub pid: u32,
    pub process_start_time: String,
    /// Set when the kill was asked from a subagent row; the whole session still dies.
    pub subagent_type: Option<String>,
}

impl App {
    /// A subagent runs inside its session's process, so killing one means killing its session.
    pub(super) fn ask_to_kill_selected(&mut self) {
        if self.in_flight.is_killing {
            return;
        }
        if !self.can_kill_selected() {
            return self.explain_refused_kill();
        }
        let Some(session) = self.session_to_kill() else {
            return;
        };
        let Some(process_start_time) = session.process_start_time.clone() else {
            let message = format!(
                "cannot kill {}: its process start time is unknown",
                session.name
            );
            self.fail(message);
            return;
        };
        let request = KillRequest {
            session_name: session.name.clone(),
            pid: session.pid,
            process_start_time,
            subagent_type: self
                .selected_subagent()
                .map(|subagent| subagent.agent_type.clone()),
        };
        self.open_overlay(Overlay::KillConfirmation(request));
    }

    fn explain_refused_kill(&mut self) {
        let message = match self.session_to_kill() {
            Some(session) => format!("{} has ended, so there is nothing to kill", session.name),
            None => "select a single session to kill".to_owned(),
        };
        self.fail(message);
    }

    fn session_to_kill(&self) -> Option<&Session> {
        if let TableRow::EarlierSubagents(_) = self.selected_row()? {
            return None;
        }
        self.selected_session()
    }

    pub fn can_kill_selected(&self) -> bool {
        self.session_to_kill()
            .is_some_and(|session| session.attention != Attention::Ended)
    }

    pub(super) fn answer_kill_confirmation(&mut self, key: KeyEvent) {
        let confirmation = self.kill_confirmation().cloned();
        self.close_overlay();
        if key.code == KeyCode::Char('y')
            && let Some(request) = confirmation
        {
            self.request_kill(request);
        }
    }
}

#[cfg(test)]
mod tests;
