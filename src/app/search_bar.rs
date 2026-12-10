//! The search bar: typing a query, moving through its results and closing it.

use crossterm::event::{KeyCode, KeyEvent};

use super::{App, TableRow, is_ctrl};
use crate::search::QueryInput;

impl App {
    pub(super) fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.close_search(),
            KeyCode::Enter => {
                if self.selected_session().is_some() {
                    self.request_jump_to_selected();
                    self.close_search();
                }
            }
            KeyCode::Down => self.select_next(),
            KeyCode::Up => self.select_previous(),
            KeyCode::PageDown => self.select_page_down(),
            KeyCode::PageUp => self.select_page_up(),
            _ if is_ctrl(key, 'n') => self.select_next(),
            _ if is_ctrl(key, 'p') => self.select_previous(),
            _ => self.edit_query(key),
        }
    }

    fn edit_query(&mut self, key: KeyEvent) {
        let Some(query) = self.search_query.as_mut() else {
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

    fn close_search(&mut self) {
        let selected = self.selected_row_identity();
        self.search_query = None;
        self.rebuild_rows_keeping_selection(selected);
    }

    pub(super) fn rebuild_session_matches(&mut self) {
        let query = self.search_query.as_ref().map_or("", QueryInput::text);
        self.session_matches = self.searcher.search(&self.sessions, query);
        if self.is_filtering() {
            return;
        }
        let sort_order = self.sort_order;
        let sessions = &self.sessions;
        self.session_matches.sort_by(|left, right| {
            sort_order.compare(
                &sessions[left.session_index],
                &sessions[right.session_index],
            )
        });
        self.float_pinned_sessions_up();
    }

    pub fn search_query(&self) -> Option<&QueryInput> {
        self.search_query.as_ref()
    }

    pub fn is_filtering(&self) -> bool {
        self.search_query
            .as_ref()
            .is_some_and(|query| !query.is_empty())
    }
}

#[cfg(test)]
mod tests;
