//! The settings popup: a draft of the config file that is edited row by row, saved to the
//! file and applied to the running dashboard.

mod draft;
mod rows;
mod view;

use std::path::PathBuf;

use crossterm::event::KeyEvent;

use super::mode::Overlay;
use super::{App, KeyContext};
use crate::config::{self, Config};
use crate::config_writer::{self, SaveOutcome};
use crate::search::QueryInput;
use draft::{SettingsDraft, Step};
use rows::{Checklist, RowKind, SettingRow, TextField};
pub(crate) use view::{ChecklistView, RowView, SettingsView, ValueView};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Focus {
    Rows,
    EditingText {
        field: TextField,
        input: QueryInput,
        original: String,
    },
    Checklist {
        checklist: Checklist,
        cursor: usize,
    },
    ConfirmingAllowFromDashboard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Status {
    text: String,
    is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SettingsState {
    path: Option<PathBuf>,
    draft: SettingsDraft,
    load_error: Option<String>,
    selected: usize,
    focus: Focus,
    status: Option<Status>,
}

impl SettingsState {
    fn open(path: Option<PathBuf>) -> Self {
        let (config, load_error) = match &path {
            Some(path) => {
                let editable = config::load_for_editing(path);
                (editable.config, editable.load_error)
            }
            None => (Config::default(), None),
        };
        Self {
            path,
            draft: SettingsDraft::new(config),
            load_error,
            selected: 0,
            focus: Focus::Rows,
            status: None,
        }
    }

    pub(super) fn key_context(&self) -> KeyContext {
        match self.focus {
            Focus::Rows => KeyContext::SettingsRows,
            Focus::EditingText { .. } => KeyContext::SettingsText,
            Focus::Checklist { .. } => KeyContext::SettingsChecklist,
            Focus::ConfirmingAllowFromDashboard => KeyContext::SettingsConfirmation,
        }
    }

    pub(super) fn can_save(&self) -> bool {
        self.path.is_some()
    }

    fn selected_row(&self) -> SettingRow {
        SettingRow::ALL[self.selected]
    }

    fn move_by(&mut self, delta: isize) {
        let (position, count) = match &mut self.focus {
            Focus::Rows => (&mut self.selected, SettingRow::ALL.len()),
            Focus::Checklist { checklist, cursor } => {
                (cursor, self.draft.checklist_items(*checklist).len())
            }
            Focus::EditingText { .. } | Focus::ConfirmingAllowFromDashboard => return,
        };
        *position = position.saturating_add_signed(delta).min(count - 1);
    }

    fn step(&mut self, step: Step) {
        if !matches!(self.focus, Focus::Rows) {
            return;
        }
        let row = self.selected_row();
        let needs_confirmation =
            row == SettingRow::AllowFromDashboard && !self.draft.config().allow_from_dashboard;
        if needs_confirmation {
            self.focus = Focus::ConfirmingAllowFromDashboard;
        } else {
            self.draft.step(row, step);
        }
    }

    fn toggle(&mut self) {
        match self.focus {
            Focus::Rows => match self.selected_row().kind() {
                RowKind::Choice | RowKind::Switch => self.step(Step::Next),
                RowKind::Text(_) | RowKind::Checklist(_) => {}
            },
            Focus::Checklist { checklist, cursor } => {
                self.draft.toggle_checklist_item(checklist, cursor);
            }
            Focus::EditingText { .. } | Focus::ConfirmingAllowFromDashboard => {}
        }
    }

    fn activate(&mut self) {
        if !matches!(self.focus, Focus::Rows) {
            return;
        }
        match self.selected_row().kind() {
            RowKind::Text(field) => {
                let original = self.draft.text(field).to_owned();
                self.focus = Focus::EditingText {
                    field,
                    input: QueryInput::with_text(&original),
                    original,
                };
            }
            RowKind::Checklist(checklist) => {
                self.focus = Focus::Checklist {
                    checklist,
                    cursor: 0,
                }
            }
            RowKind::Choice | RowKind::Switch => self.step(Step::Next),
        }
    }

    fn edit_text(&mut self, key: KeyEvent) {
        if let Focus::EditingText { field, input, .. } = &mut self.focus {
            input.handle_key(key);
            self.draft.set_text(*field, input.text().to_owned());
        }
    }

    fn cancel_text_edit(&mut self) {
        if let Focus::EditingText {
            field, original, ..
        } = &self.focus
        {
            self.draft.set_text(*field, original.clone());
        }
        self.focus = Focus::Rows;
    }

    fn return_to_rows(&mut self) {
        self.focus = Focus::Rows;
    }

    fn confirm_allow_from_dashboard(&mut self) {
        self.draft.step(SettingRow::AllowFromDashboard, Step::Next);
        self.focus = Focus::Rows;
    }

    fn show_error(&mut self, text: String) {
        self.status = Some(Status {
            text,
            is_error: true,
        });
    }

    /// The path and config to write, or why saving has to wait; the reason is shown in the
    /// popup.
    fn prepare_save(&mut self) -> Option<(PathBuf, Config)> {
        let Some(path) = self.path.clone() else {
            self.show_error("there is no config path to save to".into());
            return None;
        };
        if let Some(invalid_row) = self.draft.first_invalid_row() {
            self.selected = SettingRow::ALL
                .iter()
                .position(|&row| row == invalid_row)
                .unwrap_or_default();
            self.show_error("fix the marked rows before saving".into());
            return None;
        }
        Some((path, self.draft.config().clone()))
    }
}

impl App {
    pub(super) fn open_settings(&mut self) {
        self.open_settings_at(config::default_path());
    }

    pub(crate) fn open_settings_at(&mut self, path: Option<PathBuf>) {
        self.open_overlay(Overlay::Settings(Box::new(SettingsState::open(path))));
    }

    pub(crate) fn can_save_settings(&self) -> bool {
        self.settings().is_some_and(SettingsState::can_save)
    }

    fn settings(&self) -> Option<&SettingsState> {
        match &self.overlay {
            Some(Overlay::Settings(state)) => Some(state),
            _ => None,
        }
    }

    fn settings_mut(&mut self) -> Option<&mut SettingsState> {
        match &mut self.overlay {
            Some(Overlay::Settings(state)) => Some(state),
            _ => None,
        }
    }

    fn change_settings(&mut self, change: impl FnOnce(&mut SettingsState)) {
        if let Some(state) = self.settings_mut() {
            state.status = None;
            change(state);
        }
    }

    pub(super) fn move_in_settings(&mut self, delta: isize) {
        self.change_settings(|state| state.move_by(delta));
    }

    pub(super) fn decrease_setting(&mut self) {
        self.change_settings(|state| state.step(Step::Previous));
    }

    pub(super) fn increase_setting(&mut self) {
        self.change_settings(|state| state.step(Step::Next));
    }

    pub(super) fn toggle_setting(&mut self) {
        self.change_settings(SettingsState::toggle);
    }

    pub(super) fn activate_setting(&mut self) {
        self.change_settings(SettingsState::activate);
    }

    pub(super) fn edit_setting_text(&mut self, key: KeyEvent) {
        self.change_settings(|state| state.edit_text(key));
    }

    pub(super) fn cancel_setting_text(&mut self) {
        self.change_settings(SettingsState::cancel_text_edit);
    }

    pub(super) fn return_to_setting_rows(&mut self) {
        self.change_settings(SettingsState::return_to_rows);
    }

    pub(super) fn confirm_allow_from_dashboard(&mut self) {
        self.change_settings(SettingsState::confirm_allow_from_dashboard);
    }

    /// Hands the arrangement the user reached during this session to the draft.
    pub(super) fn copy_session_state_into_settings(&mut self) {
        let Some(mut config) = self.settings().map(|state| state.draft.config().clone()) else {
            return;
        };
        self.copy_session_state_into(&mut config);
        self.change_settings(|state| {
            state.draft.take_arrangement_from(&config);
            state.status = Some(Status {
                text: "copied the view, sort, columns and panels from this session".into(),
                is_error: false,
            });
        });
    }

    pub(super) fn save_settings(&mut self) {
        let Some(state) = self.settings_mut() else {
            return;
        };
        state.status = None;
        let Some((path, config)) = state.prepare_save() else {
            return;
        };
        match config_writer::save(&path, &config) {
            Ok(outcome) => {
                self.close_overlay();
                self.apply_config(&config);
                self.succeed(saved_message(&outcome));
            }
            Err(error) => state.show_error(format!("saving {}: {error:#}", path.display())),
        }
    }
}

fn saved_message(outcome: &SaveOutcome) -> String {
    match &outcome.backup {
        Some(backup) => format!(
            "settings saved; the invalid file was kept as {}",
            backup.display()
        ),
        None => "settings saved".into(),
    }
}

#[cfg(test)]
mod tests;
