use std::collections::HashMap;

use super::{App, Fold, TableRow, ViewMode};

/// Something the user can fold, keyed so the choice survives refreshes and re-sorting.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum FoldKey {
    /// A session's subagents in the tree view, by session id.
    Session(String),
    /// The finished subagents hidden behind a session's `+N earlier` row.
    EarlierSubagents(String),
    /// A project or host header, by [`Group::key`](super::grouping::Group).
    Group(String),
}

/// The user's fold choices; anything never toggled keeps its default.
#[derive(Debug, Default)]
pub(super) struct FoldState {
    is_expanded_by_key: HashMap<FoldKey, bool>,
}

impl FoldState {
    pub(super) fn is_expanded(&self, key: &FoldKey, default: bool) -> bool {
        self.is_expanded_by_key.get(key).copied().unwrap_or(default)
    }

    pub(super) fn set_expanded(&mut self, key: FoldKey, is_expanded: bool) {
        self.is_expanded_by_key.insert(key, is_expanded);
    }
}

impl App {
    /// On a subagent row, Space folds the session it belongs to.
    pub(super) fn toggle_selected_fold(&mut self) {
        let Some(row) = self.selected_row() else {
            return;
        };
        if let TableRow::Subagent(subagent_row) = row {
            let session_id = self.sessions[subagent_row.session_index].session_id.clone();
            self.set_fold(FoldKey::Session(session_id), false);
            return;
        }
        if let Some((key, is_expanded)) = self.fold_of(row) {
            self.set_fold(key, !is_expanded);
        }
    }

    pub(super) fn expand_selected(&mut self) {
        let fold = self.selected_row().and_then(|row| self.fold_of(row));
        if let Some((key, false)) = fold {
            self.set_fold(key, true);
        }
    }

    pub(super) fn collapse_selected_or_select_parent(&mut self) {
        let Some(row) = self.selected_row() else {
            return;
        };
        if let Some((key, true)) = self.fold_of(row) {
            self.set_fold(key, false);
            return;
        }
        if let Some(parent_row) = row.parent_row() {
            self.selected_position = parent_row;
        }
    }

    pub(super) fn expand_all_folds(&mut self) {
        self.set_every_fold(true);
    }

    pub(super) fn collapse_all_folds(&mut self) {
        self.set_every_fold(false);
    }

    /// Covers every session with subagents in the tree view, or every group in the grouped
    /// views.
    fn set_every_fold(&mut self, is_expanded: bool) {
        let keys: Vec<FoldKey> = match self.view {
            ViewMode::Flat => Vec::new(),
            ViewMode::Tree => self
                .visible_sessions()
                .filter(|(session, _)| !session.subagents.is_empty())
                .map(|(session, _)| FoldKey::Session(session.session_id.clone()))
                .collect(),
            ViewMode::Project | ViewMode::Host => self
                .rows
                .iter()
                .filter_map(|row| match row {
                    TableRow::Group(group_row) => Some(FoldKey::Group(group_row.group.key.clone())),
                    _ => None,
                })
                .collect(),
        };
        let selected = self.selected_row_identity();
        for key in keys {
            self.fold_state.set_expanded(key, is_expanded);
        }
        self.rebuild_rows_keeping_selection(selected);
    }

    fn set_fold(&mut self, key: FoldKey, is_expanded: bool) {
        let selected = self.selected_row_identity();
        self.fold_state.set_expanded(key, is_expanded);
        self.rebuild_rows_keeping_selection(selected);
    }

    /// The fold a row controls and whether it is currently unfolded.
    fn fold_of(&self, row: &TableRow) -> Option<(FoldKey, bool)> {
        match row {
            TableRow::Group(group_row) => Some((
                FoldKey::Group(group_row.group.key.clone()),
                group_row.is_expanded,
            )),
            TableRow::Session(session_row) if session_row.fold != Fold::Leaf => Some((
                FoldKey::Session(self.sessions[session_row.session_index].session_id.clone()),
                session_row.fold == Fold::Expanded,
            )),
            TableRow::EarlierSubagents(earlier_row) => Some((
                FoldKey::EarlierSubagents(
                    self.sessions[earlier_row.session_index].session_id.clone(),
                ),
                false,
            )),
            TableRow::Session(_) | TableRow::Subagent(_) => None,
        }
    }

    pub fn can_fold_selected_session(&self) -> bool {
        matches!(self.selected_row(), Some(TableRow::Session(row)) if row.fold != Fold::Leaf)
    }
}

#[cfg(test)]
mod tests;
