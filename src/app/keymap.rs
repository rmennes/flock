//! Every key binding, in one table per [`KeyContext`]. Key handling, the footer hints and
//! the help popup are all read from these tables, so they cannot disagree.
//!
//! Text typed into the search bar, the nickname and the history filter is not a binding:
//! those contexts bind only their control keys and pass everything else to the input.

mod availability;
mod dispatch;
mod tables;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::App;
use super::mode::{Mode, Overlay};
use super::plan_approval::PlanOption;
pub(crate) use availability::{Availability, RowCapability};
pub(crate) use dispatch::Movement;

/// Which table the next key is looked up in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyContext {
    Browse,
    Search,
    Rename,
    Detail,
    History,
    HistoryQuery,
    Help,
    CopyMenu,
    KillConfirmation,
    PlanApproval,
    SettingsRows,
    SettingsText,
    SettingsChecklist,
    SettingsConfirmation,
}

/// What a key does. Handled by one exhaustive match in `App::perform`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Quit,
    ShowHelp,
    ScrollHelp(Movement),
    SwitchHelpTab,
    CloseOverlay,
    ConfirmKill,
    ChoosePlanOption(PlanOption),
    ConfirmPlanSelection,
    MovePlanSelectionDown,
    MovePlanSelectionUp,
    MoveDown,
    MoveUp,
    PageDown,
    PageUp,
    MoveToStart,
    MoveToEnd,
    SelectNextWaiting,
    SelectPreviousWaiting,
    StartSearch,
    CloseSearch,
    JumpFromSearch,
    StartRename,
    FinishRename,
    CancelRename,
    Activate,
    JumpToSession,
    OpenDetail,
    CloseDetail,
    ToggleChatHistory,
    ToggleFollow,
    OpenHistory,
    CloseHistory,
    StartHistoryFilter,
    KeepHistoryFilter,
    ClearHistoryFilter,
    CopyResumeCommand,
    TogglePin,
    Dismiss,
    CycleSort,
    ReverseSort,
    CycleView,
    ToggleFold,
    ExpandSelected,
    CollapseSelected,
    ExpandAll,
    CollapseAll,
    TogglePanel,
    AllowPrompt,
    DenyPrompt,
    AskToKill,
    OpenDirectory,
    OpenPullRequest,
    OpenCopyMenu,
    Settings(SettingsAction),
}

/// What a key does inside the settings popup, or opens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsAction {
    OpenSettings,
    MoveSettingDown,
    MoveSettingUp,
    DecreaseSetting,
    IncreaseSetting,
    ToggleSetting,
    ActivateSetting,
    SaveSettings,
    CopySessionIntoSettings,
    CloseSettings,
    ReturnToSettingRows,
    CancelSettingText,
    ConfirmAllowFromDashboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HelpGroup {
    Navigate,
    Sessions,
    View,
    Other,
}

impl HelpGroup {
    const ALL: [Self; 4] = [Self::Navigate, Self::Sessions, Self::View, Self::Other];

    fn title(self) -> &'static str {
        match self {
            Self::Navigate => "Navigate",
            Self::Sessions => "Sessions",
            Self::View => "View",
            Self::Other => "Other",
        }
    }
}

/// A key to match; modifiers other than control are ignored, as typed characters already
/// carry their shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    code: KeyCode,
    needs_control: bool,
}

impl Key {
    fn matches(self, event: KeyEvent) -> bool {
        event.code == self.code
            && (!self.needs_control || event.modifiers.contains(KeyModifiers::CONTROL))
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Binding {
    pub(crate) keys: &'static [Key],
    pub(crate) display: &'static str,
    pub(crate) action: Action,
    /// `None` for a binding whose help line is carried by the one before it.
    pub(crate) help: Option<&'static str>,
    pub(crate) footer: Option<&'static str>,
    pub(crate) group: HelpGroup,
    pub(crate) availability: Availability,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct HelpEntry {
    pub(crate) keys: &'static str,
    pub(crate) text: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct HelpSection {
    pub(crate) title: &'static str,
    pub(crate) entries: Vec<HelpEntry>,
}

pub(crate) fn bindings(context: KeyContext) -> &'static [Binding] {
    match context {
        KeyContext::Browse => tables::BROWSE,
        KeyContext::Search => tables::SEARCH,
        KeyContext::Rename => tables::RENAME,
        KeyContext::Detail => tables::DETAIL,
        KeyContext::History => tables::HISTORY,
        KeyContext::HistoryQuery => tables::HISTORY_QUERY,
        KeyContext::Help => tables::HELP,
        KeyContext::CopyMenu => tables::COPY_MENU,
        KeyContext::KillConfirmation => tables::KILL_CONFIRMATION,
        KeyContext::PlanApproval => tables::PLAN_APPROVAL,
        KeyContext::SettingsRows => tables::SETTINGS_ROWS,
        KeyContext::SettingsText => tables::SETTINGS_TEXT,
        KeyContext::SettingsChecklist => tables::SETTINGS_CHECKLIST,
        KeyContext::SettingsConfirmation => tables::SETTINGS_CONFIRMATION,
    }
}

impl App {
    /// The table the next key is looked up in: the popup if one is open, else the mode.
    pub(super) fn key_context(&self) -> KeyContext {
        match self.overlay {
            Some(Overlay::Help) => KeyContext::Help,
            Some(Overlay::CopyMenu) => KeyContext::CopyMenu,
            Some(Overlay::KillConfirmation(_)) => KeyContext::KillConfirmation,
            Some(Overlay::PlanApproval(_)) => KeyContext::PlanApproval,
            Some(Overlay::Settings(ref state)) => state.key_context(),
            None => self.mode_key_context(),
        }
    }

    /// The table of the screen underneath any popup, which the footer and help describe.
    pub(crate) fn mode_key_context(&self) -> KeyContext {
        match &self.mode {
            Mode::Browse => KeyContext::Browse,
            Mode::Search(_) => KeyContext::Search,
            Mode::Rename(_) => KeyContext::Rename,
            Mode::Detail(_) => KeyContext::Detail,
            Mode::History(screen) if screen.is_editing_query() => KeyContext::HistoryQuery,
            Mode::History(_) => KeyContext::History,
        }
    }

    /// The footer hints of the screen, in the order its table lists them.
    pub(crate) fn footer_key_hints(&self) -> Vec<&'static str> {
        bindings(self.mode_key_context())
            .iter()
            .filter(|binding| binding.availability.holds(self))
            .filter_map(|binding| binding.footer)
            .collect()
    }

    /// The hints of the popup that is open, in the order its table lists them.
    pub(crate) fn overlay_key_hints(&self) -> Vec<&'static str> {
        bindings(self.key_context())
            .iter()
            .filter(|binding| binding.availability.holds(self))
            .filter_map(|binding| binding.footer)
            .collect()
    }

    /// The help popup's content for the screen, grouped and in table order.
    pub(crate) fn help_sections(&self) -> Vec<HelpSection> {
        let table = bindings(self.mode_key_context());
        HelpGroup::ALL
            .into_iter()
            .map(|group| HelpSection {
                title: group.title(),
                entries: table
                    .iter()
                    .filter(|binding| binding.group == group)
                    .filter(|binding| binding.availability.is_listed_in_help(self))
                    .filter_map(|binding| {
                        binding.help.map(|text| HelpEntry {
                            keys: binding.display,
                            text,
                        })
                    })
                    .collect(),
            })
            .filter(|section| !section.entries.is_empty())
            .collect()
    }
}

fn action_for(context: KeyContext, key: KeyEvent, app: &App) -> Option<Action> {
    bindings(context)
        .iter()
        .find(|binding| {
            binding.keys.iter().any(|bound| bound.matches(key))
                && binding.availability.permits_key(app)
        })
        .map(|binding| binding.action)
}

#[cfg(test)]
mod tests;
