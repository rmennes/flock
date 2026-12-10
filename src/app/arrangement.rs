//! How the table arranges its rows: sort order, view mode and rebuilding.

use super::rows::RowSource;
use super::{App, SortOrder, ViewMode, grouping, rows};

impl App {
    pub(super) fn change_view(&mut self, view: ViewMode) {
        let selected = self.selected_row_identity();
        self.view = view;
        self.rebuild_rows_keeping_selection(selected);
    }

    pub(super) fn change_sort_order(&mut self, sort_order: SortOrder) {
        let selected = self.selected_row_identity();
        self.sort_order = sort_order;
        self.rebuild_rows_keeping_selection(selected);
    }

    /// A query ranks the sessions by relevance; without one the sort order applies. The
    /// view then arranges them into rows.
    pub(super) fn rebuild_rows(&mut self) {
        self.rebuild_session_matches();
        let source = RowSource {
            sessions: &self.sessions,
            matches: &self.session_matches,
            marks: self.marks_store.as_ref(),
            fold_state: &self.fold_state,
            is_filtering: self.is_filtering(),
        };
        self.rows = match self.view {
            ViewMode::Flat => rows::flat_rows(&source),
            ViewMode::Tree => rows::tree_rows(&source),
            ViewMode::Project => rows::grouped_rows(&source, |session| {
                grouping::project_of(self.repositories.resolve(&session.cwd))
            }),
            ViewMode::Host => {
                rows::grouped_rows(&source, |session| grouping::host_of(&session.location))
            }
        };
    }

    pub(super) fn resolve_repositories(&mut self) {
        for session in &self.sessions {
            self.repositories.resolve(&session.cwd);
        }
    }

    pub fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn view(&self) -> ViewMode {
        self.view
    }
}

#[cfg(test)]
mod tests;
