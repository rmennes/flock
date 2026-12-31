//! Keeping sessions that have sat idle for a long time out of the table.

use std::time::Duration;

use super::App;
use crate::marks;
use crate::model::{Attention, EpochMillis, Session};

#[derive(Debug, Default)]
pub(super) struct IdleHiding {
    /// `None` hides nothing.
    after: Option<Duration>,
    hidden_count: usize,
}

impl IdleHiding {
    pub(super) fn reveal_all(&mut self) {
        self.hidden_count = 0;
    }
}

impl App {
    pub(super) fn change_idle_hiding(&mut self, after_mins: u64) {
        self.idle_hiding.after =
            (after_mins > 0).then(|| Duration::from_secs(after_mins.saturating_mul(60)));
        let selected = self.selected_row_identity();
        self.rebuild_rows_keeping_selection(selected);
    }

    /// How many sessions the table leaves out for having been idle too long.
    pub fn hidden_idle_count(&self) -> usize {
        self.idle_hiding.hidden_count
    }

    /// A pinned session stays, as does the one the detail view shows. So does one whose idle
    /// time is unknown.
    pub(super) fn hide_long_idle_matches(&mut self, now: EpochMillis) {
        let Some(after) = self.idle_hiding.after else {
            self.idle_hiding.reveal_all();
            return;
        };
        let detail_session_id = self.detail_view().map(|view| view.session_id().to_owned());
        let marks = self.marks_store.as_ref();
        let sessions = &self.sessions;
        let is_kept = |session: &Session| {
            !is_idle_longer_than(session, after, now)
                || detail_session_id.as_ref() == Some(&session.session_id)
                || marks
                    .is_some_and(|marks| marks.is_pinned(&marks::session_key(&session.session_id)))
        };
        let match_count = self.session_matches.len();
        self.session_matches
            .retain(|session_match| is_kept(&sessions[session_match.session_index]));
        self.idle_hiding.hidden_count = match_count - self.session_matches.len();
    }
}

fn is_idle_longer_than(session: &Session, limit: Duration, now: EpochMillis) -> bool {
    session.attention == Attention::Idle
        && session.status_updated_at.is_some_and(|EpochMillis(since)| {
            Duration::from_millis(now.0.saturating_sub(since)) > limit
        })
}

#[cfg(test)]
mod tests;
