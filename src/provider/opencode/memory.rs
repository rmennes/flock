//! Which windows each session could be in, remembered so that a window outliving the
//! session's own is not taken for it.

use std::collections::HashMap;

use crate::model::{EpochMillis, SessionProcess};

use super::server::ServerSession;

/// How and when a window was opened.
#[derive(Clone, Copy)]
pub(super) struct WindowStart {
    pub(super) at: Option<EpochMillis>,
    pub(super) is_continuing: bool,
}

struct Pairing {
    /// The end of the latest turn when the windows were noted.
    idle_at: Option<EpochMillis>,
    windows: Vec<SessionProcess>,
    /// When one of the windows was first found to be gone.
    lost_at: Option<EpochMillis>,
}

#[derive(Default)]
pub(super) struct PairingMemory(HashMap<String, Pairing>);

impl PairingMemory {
    /// Notes which windows have closed. A turn that finishes after that shows the session is
    /// in use again, which ends the caution.
    pub(super) fn observe(
        &mut self,
        open_windows: &[&SessionProcess],
        sessions: &[ServerSession],
        now: EpochMillis,
    ) {
        self.0.retain(|session_id, pairing| {
            let Some(session) = sessions.iter().find(|session| &session.id == session_id) else {
                return false;
            };
            let has_closed_window = pairing
                .windows
                .iter()
                .any(|window| !open_windows.contains(&window));
            if has_closed_window {
                pairing.lost_at.get_or_insert(now);
            }
            !pairing
                .lost_at
                .is_some_and(|lost_at| session.idle_at.is_some_and(|idle_at| idle_at > lost_at))
        });
    }

    /// Whether a window that does not name the session may be taken for its window: any may,
    /// unless one that could have been it closed, after which only one opened since to
    /// continue the last session may.
    pub(super) fn allows(&self, session_id: &str, window: WindowStart) -> bool {
        self.0
            .get(session_id)
            .and_then(|pairing| pairing.lost_at)
            .is_none_or(|lost_at| {
                window.is_continuing && window.at.is_some_and(|started_at| started_at > lost_at)
            })
    }

    /// Notes the windows `session` could be in. They are kept until its next turn ends, as
    /// a window opened later has not shown that turn, and for as long as one of them is
    /// known to be gone.
    pub(super) fn remember(&mut self, session: &ServerSession, windows: Vec<SessionProcess>) {
        if windows.is_empty() {
            return;
        }
        let is_already_noted = self
            .0
            .get(&session.id)
            .is_some_and(|pairing| pairing.lost_at.is_some() || pairing.idle_at == session.idle_at);
        if !is_already_noted {
            let pairing = Pairing {
                idle_at: session.idle_at,
                windows,
                lost_at: None,
            };
            self.0.insert(session.id.clone(), pairing);
        }
    }
}
