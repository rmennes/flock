//! What the providers last listed, so that one failing neither empties its rows nor lets
//! saved state be pruned.

use std::collections::{HashMap, HashSet};

use crate::model::{self, Session};
use crate::provider::Collection;

#[cfg(test)]
mod tests;

#[derive(Debug, Default)]
pub(super) struct Listing {
    session_ids_by_provider: HashMap<&'static str, HashSet<String>>,
    /// Sessions on screen that the latest collection could not read again.
    stale_session_ids: HashSet<String>,
    /// Set while a failing provider has never listed its sessions, so they are missing.
    is_incomplete: bool,
}

impl Listing {
    /// Replaces `sessions` with what was collected, keeping those last listed by a provider
    /// that failed. When none answered, `sessions` stays as it is.
    pub(super) fn update(&mut self, sessions: &mut Vec<Session>, collection: Collection) {
        if collection.is_total_failure() {
            self.stale_session_ids = sessions
                .iter()
                .map(|session| session.session_id.clone())
                .collect();
            return;
        }
        self.stale_session_ids = collection
            .failures
            .iter()
            .filter_map(|failure| self.session_ids_by_provider.get(failure.provider))
            .flatten()
            .cloned()
            .collect();
        self.is_incomplete = collection
            .failures
            .iter()
            .any(|failure| !self.session_ids_by_provider.contains_key(failure.provider));
        for listing in collection.answered {
            self.session_ids_by_provider
                .insert(listing.provider, listing.session_ids);
        }
        sessions.retain(|session| self.is_stale(&session.session_id));
        sessions.extend(collection.sessions);
        model::sort_by_attention(sessions);
    }

    /// Whether every live session is listed, so that state of an unlisted one can be dropped.
    pub(super) fn is_complete(&self) -> bool {
        !self.is_incomplete
    }

    pub(super) fn is_stale(&self, session_id: &str) -> bool {
        self.stale_session_ids.contains(session_id)
    }
}
