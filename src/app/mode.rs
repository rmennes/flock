//! What the dashboard is doing: one screen or input mode at a time, and at most one popup
//! over it.

use super::detail_view::DetailView;
use super::marking::RenameInput;
use super::plan_approval::PlanApprovalPrompt;
use super::settings::SettingsState;
use super::{App, KillRequest};
use crate::history::HistoryScreen;
use crate::search::QueryInput;

/// Reached from [`Mode::Browse`] only, and left by closing it or when the session it shows
/// ends.
#[derive(Debug, Default)]
pub(super) enum Mode {
    #[default]
    Browse,
    Search(QueryInput),
    Rename(RenameInput),
    Detail(DetailView),
    History(Box<HistoryScreen>),
}

/// A popup that takes every key until it closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Overlay {
    Help,
    CopyMenu,
    KillConfirmation(KillRequest),
    PlanApproval(PlanApprovalPrompt),
    Settings(Box<SettingsState>),
}

impl Overlay {
    /// Search and rename type every character into their input, so no popup opens there;
    /// the history screen has no session to copy or kill, and only the dashboard can be
    /// reconfigured.
    fn can_open_over(&self, mode: &Mode) -> bool {
        match (self, mode) {
            (Overlay::Settings(_), mode) => matches!(mode, Mode::Browse),
            (Overlay::Help, Mode::History(_)) => true,
            (_, Mode::Browse | Mode::Detail(_)) => true,
            _ => false,
        }
    }
}

impl App {
    pub(super) fn enter_mode(&mut self, mode: Mode) {
        self.mode = mode;
        if self
            .overlay
            .as_ref()
            .is_some_and(|overlay| !overlay.can_open_over(&self.mode))
        {
            self.overlay = None;
        }
    }

    pub(super) fn open_overlay(&mut self, overlay: Overlay) {
        if overlay.can_open_over(&self.mode) {
            self.overlay = Some(overlay);
        }
    }

    pub(super) fn close_overlay(&mut self) {
        self.overlay = None;
    }

    pub fn is_help_open(&self) -> bool {
        self.overlay == Some(Overlay::Help)
    }

    pub fn is_copy_menu_open(&self) -> bool {
        self.overlay == Some(Overlay::CopyMenu)
    }

    pub fn is_settings_open(&self) -> bool {
        matches!(self.overlay, Some(Overlay::Settings(_)))
    }

    pub fn is_plan_approval_open(&self) -> bool {
        matches!(self.overlay, Some(Overlay::PlanApproval(_)))
    }

    pub fn kill_confirmation(&self) -> Option<&KillRequest> {
        match &self.overlay {
            Some(Overlay::KillConfirmation(request)) => Some(request),
            _ => None,
        }
    }

    pub fn search_query(&self) -> Option<&QueryInput> {
        match &self.mode {
            Mode::Search(query) => Some(query),
            _ => None,
        }
    }

    pub fn rename_input(&self) -> Option<&QueryInput> {
        match &self.mode {
            Mode::Rename(rename) => Some(rename.input()),
            _ => None,
        }
    }

    pub fn detail_view(&self) -> Option<&DetailView> {
        match &self.mode {
            Mode::Detail(view) => Some(view),
            _ => None,
        }
    }

    pub fn history(&self) -> Option<&HistoryScreen> {
        match &self.mode {
            Mode::History(screen) => Some(screen),
            _ => None,
        }
    }

    /// Whether a non-empty query narrows the rows, which then rank by relevance.
    pub fn is_filtering(&self) -> bool {
        self.search_query().is_some_and(|query| !query.is_empty())
    }
}

#[cfg(test)]
mod tests;
