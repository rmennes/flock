//! Unread tracking: which finished sessions the user has not looked at yet.

use std::path::PathBuf;

use super::{App, RowIdentity, TableRow};
use crate::model::Attention;
use crate::seen::SeenStore;

impl App {
    /// Turns on unread tracking with its marks kept at `store_path`. When the file cannot be
    /// used, tracking stays off and the footer says why.
    pub fn track_unread(mut self, store_path: Option<PathBuf>) -> Self {
        self.start_tracking_unread(store_path);
        self
    }

    pub(super) fn start_tracking_unread(&mut self, store_path: Option<PathBuf>) {
        let Some(store_path) = store_path else {
            self.diagnostics.seen_error =
                Some("unread tracking is off: set XDG_STATE_HOME or HOME".to_owned());
            return;
        };
        match SeenStore::load(store_path) {
            Ok(store) => {
                self.seen_store = Some(store);
                self.diagnostics.seen_error = None;
            }
            Err(error) => {
                self.diagnostics.seen_error = Some(format!("unread tracking is off: {error:#}"))
            }
        }
    }

    /// Leaves the marks file on disk, so tracking again later picks up where it stopped.
    pub(super) fn stop_tracking_unread(&mut self) {
        self.seen_store = None;
        self.diagnostics.seen_error = None;
        for session in &mut self.sessions {
            if session.attention == Attention::Unread {
                session.attention = Attention::Idle;
            }
        }
    }

    /// Sessions already on screen when tracking starts mid-run are not news. Before the first
    /// refresh there are none, and the store seeds itself from that refresh instead.
    pub(super) fn treat_current_sessions_as_seen(&mut self) {
        if self.sessions.is_empty() {
            return;
        }
        let Some(store) = self.seen_store.as_mut() else {
            return;
        };
        store.mark_idle_sessions_seen(&self.sessions);
        self.save_seen_store();
    }

    pub fn can_dismiss_selected(&self) -> bool {
        self.is_tracking_unread()
            && self
                .selected_session()
                .is_some_and(|session| session.attention == Attention::Unread)
    }

    pub fn is_tracking_unread(&self) -> bool {
        self.seen_store.is_some()
    }

    /// Why unread tracking is off or its marks could not be saved.
    pub fn seen_error(&self) -> Option<&str> {
        self.diagnostics.seen_error.as_deref()
    }

    pub(super) fn dismiss_selected_if_unread(&mut self) {
        if !self.can_dismiss_selected() {
            return self.explain_refused_dismiss();
        }
        let neighbour = self.identity_of_neighbouring_session_row();
        self.mark_selected_session_seen();
        if neighbour.is_some() {
            self.reselect(neighbour);
        }
    }

    fn explain_refused_dismiss(&mut self) {
        let message = if !self.is_tracking_unread() {
            "unread tracking is off (track_unread)".to_owned()
        } else if let Some(session) = self.selected_session() {
            format!("{} is not unread", session.name)
        } else {
            "select a session to dismiss it".to_owned()
        };
        self.fail(message);
    }

    /// The row after the selected session's rows, or the one before them when it is last.
    fn identity_of_neighbouring_session_row(&self) -> Option<RowIdentity> {
        let selected_index = self.selected_index()?;
        let session_index = self.selected_session_index();
        let is_other_row = |row: &&TableRow| row.session_index() != session_index;
        let following = self.rows[selected_index..].iter().find(is_other_row);
        let preceding = || self.rows[..selected_index].iter().rev().find(is_other_row);
        following
            .or_else(preceding)
            .map(|row| self.identity_of(row))
    }

    /// Takes effect at once: an unread session turns idle and drops to its new place.
    pub(super) fn mark_selected_session_seen(&mut self) {
        let Some(session_index) = self.selected_session_index() else {
            return;
        };
        let Some(store) = self.seen_store.as_mut() else {
            return;
        };
        let session = &mut self.sessions[session_index];
        store.mark_seen(session);
        let was_unread = session.attention == Attention::Unread;
        if was_unread {
            session.attention = Attention::Idle;
        }
        self.save_seen_store();
        if was_unread {
            let selected = self.selected_row_identity();
            self.rebuild_rows_keeping_selection(selected);
        }
    }

    /// Enabling the feature should not flood the user with sessions that finished long ago.
    pub(super) fn seed_seen_store_on_first_run(&mut self) {
        let Some(store) = self
            .seen_store
            .as_mut()
            .filter(|store| store.needs_seeding())
        else {
            return;
        };
        store.mark_idle_sessions_seen(&self.sessions);
        self.save_seen_store();
    }

    pub(super) fn mark_unread_sessions(&mut self) {
        let Some(store) = self.seen_store.as_ref() else {
            return;
        };
        for session in self
            .sessions
            .iter_mut()
            .filter(|session| store.is_unread(session))
        {
            session.attention = Attention::Unread;
        }
    }

    fn save_seen_store(&mut self) {
        let Some(store) = self.seen_store.as_mut() else {
            return;
        };
        let saved = if self.listing.is_complete() {
            store.save(&self.sessions)
        } else {
            store.save_without_pruning()
        };
        self.diagnostics.seen_error = saved
            .err()
            .map(|error| format!("unread marks not saved: {error:#}"));
    }
}

#[cfg(test)]
mod tests;
