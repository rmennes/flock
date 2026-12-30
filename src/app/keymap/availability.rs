use super::super::{App, TableRow};
use crate::approval;

/// When a binding applies: whether its hint is in the footer, whether the help lists it, and
/// whether its key does anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Availability {
    Always,
    NeedsPromptAnswers,
    SessionNeedsYou,
    HistoryFiltered,
    HistoryUnfiltered,
    CanSaveSettings,
    ChatHistoryCollapsed,
    ChatHistoryExpanded,
    ViewFollowing,
    ViewNotFollowing,
    SelectedRowCan(RowCapability),
}

/// What the selected row allows, as the footer shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowCapability {
    Jump,
    ExpandEarlierSubagents,
    Fold,
    OpenDetail,
    Pin,
    Rename,
    /// Needs unread tracking on and the selected session unread.
    Dismiss,
    UseLiveSession,
    OpenPullRequest,
    Kill,
    KillViaSubagent,
}

impl Availability {
    pub(super) fn holds(self, app: &App) -> bool {
        match self {
            Self::Always => true,
            Self::NeedsPromptAnswers => app.can_answer_prompts(),
            Self::SessionNeedsYou => app.has_session_needing_you(),
            Self::HistoryFiltered => app.history().is_some_and(|screen| screen.is_filtered()),
            Self::HistoryUnfiltered => app.history().is_some_and(|screen| !screen.is_filtered()),
            Self::CanSaveSettings => app.can_save_settings(),
            Self::ChatHistoryCollapsed => {
                app.can_toggle_chat_history() && !app.is_chat_history_expanded()
            }
            Self::ChatHistoryExpanded => {
                app.can_toggle_chat_history() && app.is_chat_history_expanded()
            }
            Self::ViewFollowing => app.detail_view().is_some_and(|view| view.is_following()),
            Self::ViewNotFollowing => app.detail_view().is_some_and(|view| !view.is_following()),
            Self::SelectedRowCan(capability) => capability.holds(app),
        }
    }

    /// Row-dependent bindings stay in the help whatever is selected; it lists every key.
    /// Dismissing is listed only while unread tracking is on.
    pub(super) fn is_listed_in_help(self, app: &App) -> bool {
        match self {
            Self::Always
            | Self::SessionNeedsYou
            | Self::ChatHistoryCollapsed
            | Self::ChatHistoryExpanded
            | Self::ViewFollowing
            | Self::ViewNotFollowing => true,
            Self::SelectedRowCan(RowCapability::Dismiss) => app.is_tracking_unread(),
            Self::SelectedRowCan(RowCapability::Kill) => app
                .selected_session()
                .is_none_or(|session| session.agent.can_be_killed()),
            Self::SelectedRowCan(_) => true,
            Self::NeedsPromptAnswers => {
                self.holds(app)
                    && app
                        .selected_session()
                        .is_none_or(|session| approval::answers_prompts_of(session.agent))
            }
            Self::HistoryFiltered | Self::HistoryUnfiltered | Self::CanSaveSettings => {
                self.holds(app)
            }
        }
    }

    /// Whether the key acts at all. Keys that need a row still act and say why they cannot.
    pub(super) fn permits_key(self, app: &App) -> bool {
        match self {
            Self::NeedsPromptAnswers
            | Self::HistoryFiltered
            | Self::HistoryUnfiltered
            | Self::CanSaveSettings
            | Self::ChatHistoryCollapsed
            | Self::ChatHistoryExpanded
            | Self::ViewFollowing
            | Self::ViewNotFollowing => self.holds(app),
            Self::Always | Self::SessionNeedsYou | Self::SelectedRowCan(_) => true,
        }
    }
}

impl RowCapability {
    fn holds(self, app: &App) -> bool {
        let row = app.selected_row();
        match self {
            Self::Jump => match row {
                Some(TableRow::Session(_)) => true,
                Some(TableRow::Group(_) | TableRow::Subagent(_)) => {
                    app.selected_session().is_some()
                }
                Some(TableRow::EarlierSubagents(_)) | None => false,
            },
            Self::ExpandEarlierSubagents => matches!(row, Some(TableRow::EarlierSubagents(_))),
            Self::Fold => match row {
                Some(TableRow::Group(_) | TableRow::Subagent(_)) => true,
                Some(TableRow::Session(_)) => app.can_fold_selected_session(),
                Some(TableRow::EarlierSubagents(_)) | None => false,
            },
            Self::OpenDetail => app.selected_session().is_some(),
            Self::Pin => app.can_pin_selected(),
            Self::Rename => app.can_rename_selected(),
            Self::Dismiss => app.can_dismiss_selected(),
            Self::UseLiveSession => app.has_live_selection(),
            Self::OpenPullRequest => app.can_open_selected_pull_request(),
            Self::Kill => app.can_kill_selected() && app.selected_subagent().is_none(),
            Self::KillViaSubagent => app.can_kill_selected() && app.selected_subagent().is_some(),
        }
    }
}
