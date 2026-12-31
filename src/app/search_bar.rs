//! The search bar: typing a query, moving through its results and closing it.

use crate::model::EpochMillis;
use crossterm::event::KeyEvent;

use super::mode::Mode;
use super::{App, TableRow};

impl App {
    pub(super) fn jump_from_search(&mut self) {
        if self.selected_session().is_some() {
            self.request_jump_to_selected();
            self.close_search();
        }
    }

    pub(super) fn edit_query(&mut self, key: KeyEvent) {
        let Mode::Search(query) = &mut self.mode else {
            return;
        };
        let previous_text = query.text().to_owned();
        query.handle_key(key);
        if query.text() != previous_text {
            self.rebuild_rows();
            self.select_best_match();
        }
    }

    /// The best match is the first session row; in grouped views a header precedes it.
    fn select_best_match(&mut self) {
        self.selected_position = self
            .rows
            .iter()
            .position(|row| matches!(row, TableRow::Session(_)))
            .unwrap_or(0);
    }

    pub(super) fn close_search(&mut self) {
        let selected = self.selected_row_identity();
        self.enter_mode(Mode::Browse);
        self.rebuild_rows_keeping_selection(selected);
    }

    pub(super) fn rebuild_session_matches(&mut self) {
        let query = match &self.mode {
            Mode::Search(query) => query.text(),
            _ => "",
        };
        self.session_matches = self.searcher.search(&self.sessions, query);
        if self.is_filtering() {
            self.idle_hiding.reveal_all();
            return;
        }
        self.hide_long_idle_matches(EpochMillis::now());
        let sort_order = self.sort_order;
        let sessions = &self.sessions;
        self.session_matches.sort_by(|left, right| {
            sort_order.compare(
                &sessions[left.session_index],
                &sessions[right.session_index],
            )
        });
    }
}

#[cfg(test)]
mod tests;
