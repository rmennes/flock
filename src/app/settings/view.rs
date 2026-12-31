use super::rows::{RowKind, SettingRow};
use super::{Focus, SettingsState};
use crate::app::mode::Overlay;
use crate::app::{App, Column, Panel};
use crate::named_choice::NamedChoice;
use crate::notify::NotifyState;

const CONFIRMATION_QUESTION: &str = "Let lek approve and deny agents' permission prompts for you?";

/// What the settings popup shows, so the renderer reads no state of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SettingsView {
    pub notices: Vec<String>,
    pub rows: Vec<RowView>,
    pub status: Option<StatusView>,
    pub key_hints: Vec<&'static str>,
    pub checklist: Option<ChecklistView>,
    pub confirmation: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowView {
    pub heading: Option<&'static str>,
    pub label: &'static str,
    pub value: ValueView,
    pub is_default: bool,
    pub is_selected: bool,
    pub error: Option<String>,
    pub note: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ValueView {
    Plain(String),
    Editing { text: String, cursor: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatusView {
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChecklistView {
    pub title: &'static str,
    pub items: Vec<ChecklistItemView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChecklistItemView {
    pub label: &'static str,
    pub is_checked: bool,
    pub is_locked: bool,
    pub is_cursor: bool,
}

impl App {
    pub(crate) fn settings_view(&self) -> Option<SettingsView> {
        let Some(Overlay::Settings(state)) = &self.overlay else {
            return None;
        };
        Some(SettingsView {
            notices: notices(state),
            rows: row_views(state),
            status: state.status.as_ref().map(|status| StatusView {
                text: status.text.clone(),
                is_error: status.is_error,
            }),
            key_hints: self.overlay_key_hints(),
            checklist: checklist_view(state),
            confirmation: matches!(state.focus, Focus::ConfirmingAllowFromDashboard)
                .then_some(CONFIRMATION_QUESTION),
        })
    }
}

fn notices(state: &SettingsState) -> Vec<String> {
    let mut notices = Vec::new();
    if let Some(error) = &state.load_error {
        notices.push(format!(
            "The config file is invalid: {error}. Saving replaces it; a backup is kept as config.toml.bak."
        ));
    }
    if state.path.is_none() {
        notices.push("Saving is not possible: neither XDG_CONFIG_HOME nor HOME is set.".to_owned());
    }
    notices
}

fn row_views(state: &SettingsState) -> Vec<RowView> {
    let mut previous_heading = None;
    SettingRow::ALL
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let heading = (previous_heading != Some(row.heading())).then_some(row.heading());
            previous_heading = Some(row.heading());
            RowView {
                heading,
                label: row.label(),
                value: value_view(state, row),
                is_default: state.draft.is_default(row),
                is_selected: index == state.selected,
                error: state.draft.error(row),
                note: note_for(state, row),
            }
        })
        .collect()
}

fn value_view(state: &SettingsState, row: SettingRow) -> ValueView {
    if let Focus::EditingText { field, input, .. } = &state.focus
        && row.kind() == RowKind::Text(*field)
    {
        return ValueView::Editing {
            text: input.text().to_owned(),
            cursor: input.cursor(),
        };
    }
    ValueView::Plain(value_text(state, row))
}

fn value_text(state: &SettingsState, row: SettingRow) -> String {
    let config = state.draft.config();
    match row {
        SettingRow::View => config.view.name().into(),
        SettingRow::Sort => config.sort.name().into(),
        SettingRow::TrackUnread => on_or_off(config.track_unread),
        SettingRow::TrackCost => on_or_off(config.track_cost),
        SettingRow::DetailFollow => on_or_off(config.follow_detail),
        SettingRow::NotifyEnabled => on_or_off(config.notify.enabled),
        SettingRow::NotifyBell => on_or_off(config.notify.bell),
        SettingRow::AllowFromDashboard => on_or_off(config.allow_from_dashboard),
        SettingRow::Columns => format!(
            "{} of {} columns",
            config.columns.count(),
            Column::ALL.len()
        ),
        SettingRow::HiddenPanels => joined_or_none(
            Panel::ALL
                .iter()
                .filter(|&&panel| !config.panels.is_visible(panel))
                .map(|panel| panel.name()),
        ),
        SettingRow::NotifyOn => joined_or_none(config.notify.on.iter().map(|on| on.name())),
        SettingRow::HideIdleAfterMins
        | SettingRow::HistoryDays
        | SettingRow::HistoryLimit
        | SettingRow::NotifyAfterSecs
        | SettingRow::NotifyCommand
        | SettingRow::OpenCommand => match row.kind() {
            RowKind::Text(field) => {
                let text = state.draft.text(field);
                if text.is_empty() {
                    "(none)".into()
                } else {
                    text.to_owned()
                }
            }
            _ => String::new(),
        },
    }
}

fn on_or_off(is_on: bool) -> String {
    if is_on { "on" } else { "off" }.into()
}

fn joined_or_none<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let joined = names.collect::<Vec<_>>().join(", ");
    if joined.is_empty() {
        "(none)".into()
    } else {
        joined
    }
}

fn note_for(state: &SettingsState, row: SettingRow) -> Option<&'static str> {
    let config = state.draft.config();
    let needs_unread_tracking = row == SettingRow::NotifyOn
        && config.notify.on.contains(&NotifyState::Finished)
        && !config.track_unread;
    needs_unread_tracking.then_some("finished needs track_unread")
}

fn checklist_view(state: &SettingsState) -> Option<ChecklistView> {
    let Focus::Checklist { checklist, cursor } = state.focus else {
        return None;
    };
    let items = state
        .draft
        .checklist_items(checklist)
        .into_iter()
        .enumerate()
        .map(|(index, item)| ChecklistItemView {
            label: item.label,
            is_checked: item.is_checked,
            is_locked: item.is_locked,
            is_cursor: index == cursor,
        })
        .collect();
    Some(ChecklistView {
        title: checklist.title(),
        items,
    })
}
