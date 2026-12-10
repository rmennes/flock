use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};

use super::rows::{GroupRow, SessionRow, TableRow};
use super::{ActionStatusKind, App, ViewMode};
use crate::marks::{self, MarksStore};
use crate::search::QueryInput;

#[cfg(test)]
mod tests;

const NOT_PINNABLE_MESSAGE: &str =
    "pin a top-level row: a session in the flat or tree view, or a project or host group";
const NOT_RENAMABLE_MESSAGE: &str = "select a session to rename it";
const MARKS_OFF_MESSAGE: &str = "pins and nicknames are off";

/// The one-line input that sets the nickname of `session_id`.
#[derive(Debug)]
pub(super) struct RenameInput {
    session_id: String,
    input: QueryInput,
}

impl App {
    /// Turns on pins and nicknames kept at `store_path`. When the file cannot be used they
    /// stay off and the footer says why.
    pub fn track_marks(mut self, store_path: Option<PathBuf>) -> Self {
        self.marks_store = None;
        let Some(store_path) = store_path else {
            self.marks_error = Some(format!("{MARKS_OFF_MESSAGE}: set XDG_STATE_HOME or HOME"));
            return self;
        };
        match MarksStore::load(store_path) {
            Ok(store) => self.marks_store = Some(store),
            Err(error) => self.marks_error = Some(format!("{MARKS_OFF_MESSAGE}: {error:#}")),
        }
        self
    }

    #[cfg(feature = "demo-support")]
    pub(crate) fn with_marks_store(mut self, store: MarksStore) -> Self {
        self.marks_store = Some(store);
        self
    }

    /// Why pins and nicknames are off or could not be saved.
    pub fn marks_error(&self) -> Option<&str> {
        self.marks_error.as_deref()
    }

    /// `Some` while the nickname input is open.
    pub fn rename_input(&self) -> Option<&QueryInput> {
        self.rename.as_ref().map(|rename| &rename.input)
    }

    /// Only a top-level session row can be pinned, which is the case in the flat and tree
    /// views.
    pub fn is_session_row_pinned(&self, row: &SessionRow) -> bool {
        row.group_row.is_none()
            && self.is_pinned(&marks::session_key(
                &self.sessions[row.session_index].session_id,
            ))
    }

    pub fn is_group_row_pinned(&self, row: &GroupRow) -> bool {
        self.is_pinned(&row.group.key)
    }

    pub fn can_pin_selected(&self) -> bool {
        self.marks_store.is_some() && self.selected_pin_key().is_some()
    }

    pub fn can_rename_selected(&self) -> bool {
        self.marks_store.is_some() && matches!(self.selected_row(), Some(TableRow::Session(_)))
    }

    pub(super) fn handle_pin_key(&mut self) {
        let Some(pin_key) = self.selected_pin_key() else {
            self.show_action_status(ActionStatusKind::Failed, NOT_PINNABLE_MESSAGE.to_owned());
            return;
        };
        let Some(store) = self.marks_store.as_mut() else {
            self.report_marks_off();
            return;
        };
        let is_pinned = store.toggle_pin(&pin_key);
        self.save_marks();
        let selected = self.selected_row_identity();
        self.rebuild_rows();
        self.reselect(selected);
        let message = if is_pinned {
            "pinned; pins count only in this view"
        } else {
            "unpinned"
        };
        self.show_action_status(ActionStatusKind::Succeeded, message.to_owned());
    }

    pub(super) fn start_rename(&mut self) {
        let Some(TableRow::Session(row)) = self.selected_row() else {
            self.show_action_status(ActionStatusKind::Failed, NOT_RENAMABLE_MESSAGE.to_owned());
            return;
        };
        let Some(store) = self.marks_store.as_ref() else {
            self.report_marks_off();
            return;
        };
        let session = &self.sessions[row.session_index];
        let mut input = QueryInput::default();
        store
            .nickname(&session.session_id)
            .unwrap_or_default()
            .chars()
            .for_each(|typed| input.insert(typed));
        self.rename = Some(RenameInput {
            session_id: session.session_id.clone(),
            input,
        });
    }

    pub(super) fn handle_rename_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.rename = None,
            KeyCode::Enter => self.finish_rename(),
            _ => {
                if let Some(rename) = self.rename.as_mut() {
                    rename.input.handle_key(key);
                }
            }
        }
    }

    pub(super) fn apply_nicknames(&mut self) {
        let Some(store) = self.marks_store.as_ref() else {
            return;
        };
        store.apply_nicknames(&mut self.sessions);
    }

    /// Pinned sessions lead the flat and tree views; the sort is stable, so each block keeps
    /// the order the sort column gave it.
    pub(super) fn float_pinned_sessions_up(&mut self) {
        if !matches!(self.view, ViewMode::Flat | ViewMode::Tree) {
            return;
        }
        let Some(store) = self.marks_store.as_ref() else {
            return;
        };
        let sessions = &self.sessions;
        self.session_matches.sort_by_key(|session_match| {
            let session_id = &sessions[session_match.session_index].session_id;
            !store.is_pinned(&marks::session_key(session_id))
        });
    }

    fn finish_rename(&mut self) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        let Some(store) = self.marks_store.as_mut() else {
            self.report_marks_off();
            return;
        };
        store.set_nickname(&rename.session_id, rename.input.text());
        self.save_marks();
        self.apply_nicknames();
        let selected = self.selected_row_identity();
        self.rebuild_rows();
        self.reselect(selected);
        if rename.input.text().trim().is_empty() {
            self.show_action_status(ActionStatusKind::Succeeded, "nickname cleared".to_owned());
        } else if let Some(session) = self
            .sessions
            .iter()
            .find(|session| session.session_id == rename.session_id)
        {
            let message = format!("renamed to {}", session.display_name());
            self.show_action_status(ActionStatusKind::Succeeded, message);
        }
    }

    fn selected_pin_key(&self) -> Option<String> {
        match self.selected_row()? {
            TableRow::Group(row) => Some(row.group.key.clone()),
            TableRow::Session(row) if row.group_row.is_none() => Some(marks::session_key(
                &self.sessions[row.session_index].session_id,
            )),
            _ => None,
        }
    }

    fn is_pinned(&self, pin_key: &str) -> bool {
        self.marks_store
            .as_ref()
            .is_some_and(|store| store.is_pinned(pin_key))
    }

    fn report_marks_off(&mut self) {
        let message = self
            .marks_error
            .clone()
            .unwrap_or_else(|| MARKS_OFF_MESSAGE.to_owned());
        self.show_action_status(ActionStatusKind::Failed, message);
    }

    fn save_marks(&mut self) {
        let Some(store) = self.marks_store.as_mut() else {
            return;
        };
        self.marks_error = store
            .save(&self.sessions)
            .err()
            .map(|error| format!("pins and nicknames not saved: {error:#}"));
    }
}
