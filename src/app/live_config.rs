//! Applying a whole [`Config`] to a running dashboard, at startup and when it is edited live.

use std::path::PathBuf;

use super::App;
use crate::config::Config;
use crate::notify::{Notifier, NotifyConfig};
use crate::{cost_ledger, seen};

pub(super) struct StateFiles {
    pub(super) seen: Option<PathBuf>,
    pub(super) cost_ledger: Option<PathBuf>,
}

impl StateFiles {
    #[cfg(test)]
    fn none() -> Self {
        Self {
            seen: None,
            cost_ledger: None,
        }
    }

    fn in_user_state_dir() -> Self {
        Self {
            seen: seen::state_path(),
            cost_ledger: cost_ledger::state_path(),
        }
    }
}

impl App {
    /// Replaces every setting with the configured value, turning features off as well as on.
    /// Failures to start tracking are reported in the footer.
    pub fn apply_config(&mut self, config: &Config) {
        self.apply_config_with(config, StateFiles::in_user_state_dir());
    }

    /// Hands the current view, sort column, columns and panels to `config`, for saving what
    /// the user arranged during the session.
    pub(crate) fn copy_session_state_into(&self, config: &mut Config) {
        config.view = self.view;
        config.sort = self.sort_order.column;
        config.columns = self.enabled_columns.clone();
        config.panels = self.panel_visibility;
    }

    pub(super) fn apply_config_with(&mut self, config: &Config, state_files: StateFiles) {
        self.apply_arrangement(config);
        self.panel_visibility = config.panels;
        self.change_idle_hiding(config.hide_idle_after_mins);
        self.open_command = config.open_command.clone();
        self.can_answer_prompts = config.allow_from_dashboard;
        self.follows_detail_on_open = config.follow_detail;
        self.change_history_window(config.history);
        self.apply_unread_tracking(config.track_unread, state_files.seen);
        self.apply_cost_tracking(config.track_cost, state_files.cost_ledger);
        self.apply_notify_config(&config.notify);
    }

    fn apply_arrangement(&mut self, config: &Config) {
        let selected = self.selected_row_identity();
        self.view = config.view;
        self.sort_order = config.sort_order();
        self.enabled_columns = config.columns.clone();
        self.rebuild_rows_keeping_selection(selected);
    }

    fn apply_unread_tracking(&mut self, should_track: bool, store_path: Option<PathBuf>) {
        match (should_track, self.is_tracking_unread()) {
            (true, false) => {
                self.start_tracking_unread(store_path);
                self.treat_current_sessions_as_seen();
            }
            (false, true) => {
                self.stop_tracking_unread();
                let selected = self.selected_row_identity();
                self.rebuild_rows_keeping_selection(selected);
            }
            (true, true) | (false, false) => {}
        }
    }

    fn apply_cost_tracking(&mut self, should_track: bool, ledger_path: Option<PathBuf>) {
        match (should_track, self.cost_ledger.is_some()) {
            (true, false) => self.start_tracking_cost(ledger_path),
            (false, true) => self.stop_tracking_cost(),
            (true, true) | (false, false) => {}
        }
    }

    fn apply_notify_config(&mut self, config: &NotifyConfig) {
        if !config.enabled {
            self.notifier = None;
            return;
        }
        match self.notifier.as_mut() {
            Some(notifier) => notifier.reconfigure(config),
            None => {
                let mut notifier = Notifier::new(config);
                notifier.set_focused(self.is_terminal_focused);
                self.notifier = Some(notifier);
            }
        }
    }
}

#[cfg(test)]
mod tests;
