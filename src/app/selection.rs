//! Which row is selected, how it moves, and how it survives a rebuild of the rows.

use super::{App, TableRow};
use crate::model::{Attention, Session, Subagent};

/// What a selected row is, independent of where the rebuilt table puts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RowIdentity {
    Group(String),
    Session(String),
    Subagent {
        session_id: String,
        agent_id: String,
    },
    EarlierSubagents(String),
}

impl RowIdentity {
    fn session_id(&self) -> Option<&str> {
        match self {
            RowIdentity::Group(_) => None,
            RowIdentity::Session(session_id)
            | RowIdentity::Subagent { session_id, .. }
            | RowIdentity::EarlierSubagents(session_id) => Some(session_id),
        }
    }
}

impl App {
    pub fn selected_index(&self) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        Some(self.selected_position)
    }

    pub fn selected_row(&self) -> Option<&TableRow> {
        self.selected_index().map(|index| &self.rows[index])
    }

    /// The session the selected row shows or belongs to, or the only member of a selected
    /// group; `None` for a group of several sessions.
    pub fn selected_session(&self) -> Option<&Session> {
        Some(&self.sessions[self.selected_session_index()?])
    }

    pub(super) fn selected_session_index(&self) -> Option<usize> {
        match self.selected_row()? {
            TableRow::Group(row) => match row.session_indices.as_slice() {
                [only_member] => Some(*only_member),
                _ => None,
            },
            row => row.session_index(),
        }
    }

    pub fn selected_subagent(&self) -> Option<&Subagent> {
        let TableRow::Subagent(row) = self.selected_row()? else {
            return None;
        };
        self.sessions[row.session_index]
            .subagents
            .get(row.subagent_index)
    }

    pub(super) fn selected_live_session(&self) -> Option<&Session> {
        self.selected_session()
            .filter(|session| session.attention != Attention::Ended)
    }

    pub(super) fn selected_session_id(&self) -> Option<String> {
        self.selected_session()
            .map(|session| session.session_id.clone())
    }

    pub(super) fn select_next(&mut self) {
        if self.selected_position + 1 < self.rows.len() {
            self.selected_position += 1;
        }
    }

    pub(super) fn select_previous(&mut self) {
        self.selected_position = self.selected_position.saturating_sub(1);
    }

    pub(super) fn select_page_down(&mut self) {
        let last_row = self.rows.len().saturating_sub(1);
        self.selected_position = (self.selected_position + self.page_height()).min(last_row);
    }

    pub(super) fn select_page_up(&mut self) {
        self.selected_position = self.selected_position.saturating_sub(self.page_height());
    }

    /// Rows visible in the table on screen, at least one before the first draw.
    pub(super) fn page_height(&self) -> usize {
        usize::from(self.viewport.page_height.max(1))
    }

    pub(super) fn select_next_needing_you(&mut self) {
        let row_count = self.rows.len();
        let selected = self.selected_position;
        let next = (1..=row_count)
            .map(|step| (selected + step) % row_count)
            .find(|&position| self.is_row_needing_you(position));
        self.selected_position = next.unwrap_or(selected);
    }

    pub(super) fn select_previous_needing_you(&mut self) {
        let row_count = self.rows.len();
        let selected = self.selected_position;
        let previous = (1..=row_count)
            .map(|step| (selected + row_count - step) % row_count)
            .find(|&position| self.is_row_needing_you(position));
        self.selected_position = previous.unwrap_or(selected);
    }

    /// A session waiting for or unread by the user, or a folded group hiding one.
    fn is_row_needing_you(&self, position: usize) -> bool {
        let needs_you = |session_index: usize| self.sessions[session_index].attention.needs_you();
        match &self.rows[position] {
            TableRow::Session(row) => needs_you(row.session_index),
            TableRow::Group(row) => {
                !row.is_expanded && row.session_indices.iter().copied().any(needs_you)
            }
            TableRow::Subagent(_) | TableRow::EarlierSubagents(_) => false,
        }
    }

    pub(super) fn selected_row_identity(&self) -> Option<RowIdentity> {
        self.selected_row().map(|row| self.identity_of(row))
    }

    pub(super) fn identity_of(&self, row: &TableRow) -> RowIdentity {
        let session_id = |session_index: usize| self.sessions[session_index].session_id.clone();
        match row {
            TableRow::Group(group_row) => RowIdentity::Group(group_row.group.key.clone()),
            TableRow::Session(session_row) => {
                RowIdentity::Session(session_id(session_row.session_index))
            }
            TableRow::Subagent(subagent_row) => RowIdentity::Subagent {
                session_id: session_id(subagent_row.session_index),
                agent_id: self.sessions[subagent_row.session_index].subagents
                    [subagent_row.subagent_index]
                    .agent_id
                    .clone(),
            },
            TableRow::EarlierSubagents(earlier_row) => {
                RowIdentity::EarlierSubagents(session_id(earlier_row.session_index))
            }
        }
    }

    /// Finds the row again after the rows were rebuilt. A row that is gone falls back to
    /// its session, then to the group holding that session, then to the same position.
    pub(super) fn reselect(&mut self, identity: Option<RowIdentity>) {
        let new_position = identity.and_then(|identity| {
            self.position_of(&identity).or_else(|| {
                let session_id = identity.session_id()?;
                self.position_of(&RowIdentity::Session(session_id.to_owned()))
                    .or_else(|| self.position_of_group_holding(session_id))
            })
        });
        self.selected_position = new_position
            .unwrap_or(self.selected_position)
            .min(self.rows.len().saturating_sub(1));
    }

    fn position_of(&self, identity: &RowIdentity) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| self.identity_of(row) == *identity)
    }

    fn position_of_group_holding(&self, session_id: &str) -> Option<usize> {
        self.rows.iter().position(|row| match row {
            TableRow::Group(group_row) => group_row
                .session_indices
                .iter()
                .any(|&session_index| self.sessions[session_index].session_id == session_id),
            _ => false,
        })
    }

    pub(super) fn rebuild_rows_keeping_selection(&mut self, selected: Option<RowIdentity>) {
        self.rebuild_rows();
        self.reselect(selected);
    }

    pub fn has_session_needing_you(&self) -> bool {
        self.visible_sessions()
            .any(|(session, _)| session.attention.needs_you())
    }
}

#[cfg(test)]
mod tests;
