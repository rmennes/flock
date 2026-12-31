use std::time::Duration;

use super::rows::{Checklist, RowKind, SettingRow, TextField};
use crate::actions::OpenCommandTemplate;
use crate::app::{Column, Panel};
use crate::command_line::{join_command, split_command};
use crate::config::Config;
use crate::named_choice::NamedChoice;
use crate::notify::NotifyState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Previous,
    Next,
}

impl Step {
    fn offset(self) -> i8 {
        match self {
            Self::Previous => -1,
            Self::Next => 1,
        }
    }
}

pub(super) struct ChecklistItem {
    pub label: &'static str,
    pub is_checked: bool,
    pub is_locked: bool,
}

/// The config being edited. Text rows keep what was typed, even when it does not parse yet;
/// `config` always holds the last value that did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SettingsDraft {
    config: Config,
    texts: [String; TextField::ALL.len()],
}

impl SettingsDraft {
    pub(super) fn new(config: Config) -> Self {
        let texts = TextField::ALL.map(|field| text_of(&config, field));
        Self { config, texts }
    }

    pub(super) fn config(&self) -> &Config {
        &self.config
    }

    pub(super) fn text(&self, field: TextField) -> &str {
        &self.texts[field.index()]
    }

    pub(super) fn set_text(&mut self, field: TextField, text: String) {
        let mut candidate = self.config.clone();
        if set_field(&mut candidate, field, &text).is_ok() {
            self.config = candidate;
        }
        self.texts[field.index()] = text;
    }

    pub(super) fn text_error(&self, field: TextField) -> Option<String> {
        set_field(&mut self.config.clone(), field, self.text(field)).err()
    }

    pub(super) fn first_invalid_row(&self) -> Option<SettingRow> {
        SettingRow::ALL
            .into_iter()
            .find(|&row| self.error(row).is_some())
    }

    pub(super) fn error(&self, row: SettingRow) -> Option<String> {
        match row.kind() {
            RowKind::Text(field) => self.text_error(field),
            _ => None,
        }
    }

    pub(super) fn is_default(&self, row: SettingRow) -> bool {
        self.error(row).is_none() && same_value(row, &self.config, &Config::default())
    }

    /// Takes the view, sort, columns and panels of `config`, the arrangement a session
    /// reached by hand.
    pub(super) fn take_arrangement_from(&mut self, config: &Config) {
        self.config.view = config.view;
        self.config.sort = config.sort;
        self.config.columns = config.columns.clone();
        self.config.panels = config.panels;
    }

    /// Cycles a choice, flips a switch or nudges a number; other rows have no such step.
    pub(super) fn step(&mut self, row: SettingRow, step: Step) {
        let offset = isize::from(step.offset());
        let config = &mut self.config;
        match row {
            SettingRow::View => config.view = config.view.shifted_by(offset),
            SettingRow::Sort => config.sort = config.sort.shifted_by(offset),
            SettingRow::TrackUnread => config.track_unread = !config.track_unread,
            SettingRow::TrackCost => config.track_cost = !config.track_cost,
            SettingRow::DetailFollow => config.follow_detail = !config.follow_detail,
            SettingRow::NotifyEnabled => config.notify.enabled = !config.notify.enabled,
            SettingRow::NotifyBell => config.notify.bell = !config.notify.bell,
            SettingRow::AllowFromDashboard => {
                config.allow_from_dashboard = !config.allow_from_dashboard;
            }
            SettingRow::HideIdleAfterMins => {
                self.nudge_number(TextField::HideIdleAfterMins, step);
            }
            SettingRow::HistoryDays => self.nudge_number(TextField::HistoryDays, step),
            SettingRow::HistoryLimit => self.nudge_number(TextField::HistoryLimit, step),
            SettingRow::NotifyAfterSecs => self.nudge_number(TextField::NotifyAfterSecs, step),
            SettingRow::NotifyCommand
            | SettingRow::OpenCommand
            | SettingRow::Columns
            | SettingRow::HiddenPanels
            | SettingRow::NotifyOn => {}
        }
    }

    fn nudge_number(&mut self, field: TextField, step: Step) {
        let Ok(current) = self.text(field).trim().parse::<u64>() else {
            return;
        };
        let nudged = current
            .saturating_add_signed(i64::from(step.offset()))
            .max(field.smallest_number());
        self.set_text(field, nudged.to_string());
    }

    pub(super) fn checklist_items(&self, checklist: Checklist) -> Vec<ChecklistItem> {
        match checklist {
            Checklist::Columns => Column::ALL
                .iter()
                .map(|&column| ChecklistItem {
                    label: column.name(),
                    is_checked: self.config.columns.contains(column),
                    is_locked: column.is_always_shown(),
                })
                .collect(),
            Checklist::HiddenPanels => Panel::ALL
                .iter()
                .map(|&panel| ChecklistItem {
                    label: panel.name(),
                    is_checked: !self.config.panels.is_visible(panel),
                    is_locked: false,
                })
                .collect(),
            Checklist::NotifyOn => NotifyState::ALL
                .iter()
                .map(|&state| ChecklistItem {
                    label: state.name(),
                    is_checked: self.config.notify.on.contains(&state),
                    is_locked: false,
                })
                .collect(),
        }
    }

    pub(super) fn toggle_checklist_item(&mut self, checklist: Checklist, index: usize) {
        match checklist {
            Checklist::Columns => {
                if let Some(&column) = Column::ALL.get(index) {
                    self.config.columns.toggle(column);
                }
            }
            Checklist::HiddenPanels => {
                if let Some(&panel) = Panel::ALL.get(index) {
                    self.config.panels.toggle(panel);
                }
            }
            Checklist::NotifyOn => {
                if let Some(&state) = NotifyState::ALL.get(index) {
                    self.config.notify.on =
                        toggled_in_declared_order(&self.config.notify.on, state);
                }
            }
        }
    }
}

fn toggled_in_declared_order(current: &[NotifyState], toggled: NotifyState) -> Vec<NotifyState> {
    NotifyState::ALL
        .iter()
        .copied()
        .filter(|state| current.contains(state) != (*state == toggled))
        .collect()
}

fn text_of(config: &Config, field: TextField) -> String {
    match field {
        TextField::HideIdleAfterMins => config.hide_idle_after_mins.to_string(),
        TextField::HistoryDays => config.history.days.to_string(),
        TextField::HistoryLimit => config.history.limit.to_string(),
        TextField::NotifyAfterSecs => config.notify.after.as_secs().to_string(),
        TextField::NotifyCommand => join_command(&config.notify.command),
        TextField::OpenCommand => config
            .open_command
            .as_ref()
            .map(OpenCommandTemplate::to_line)
            .unwrap_or_default(),
    }
}

/// Parses `text` and, when it is valid, stores it in `config`.
fn set_field(config: &mut Config, field: TextField, text: &str) -> Result<(), String> {
    match field {
        TextField::HideIdleAfterMins => config.hide_idle_after_mins = parse_whole_number(text)?,
        TextField::HistoryDays => config.history.days = parse_positive_number(text)?,
        TextField::HistoryLimit => {
            config.history.limit =
                usize::try_from(parse_positive_number(text)?).map_err(|error| error.to_string())?;
        }
        TextField::NotifyAfterSecs => {
            config.notify.after = Duration::from_secs(parse_whole_number(text)?);
        }
        TextField::NotifyCommand => {
            config.notify.command = split_command(text).map_err(|error| format!("{error:#}"))?;
        }
        TextField::OpenCommand if text.trim().is_empty() => config.open_command = None,
        TextField::OpenCommand => {
            config.open_command =
                Some(OpenCommandTemplate::parse(text).map_err(|error| format!("{error:#}"))?);
        }
    }
    Ok(())
}

fn parse_positive_number(text: &str) -> Result<u64, String> {
    match parse_whole_number(text)? {
        0 => Err("must be at least 1".into()),
        number => Ok(number),
    }
}

fn parse_whole_number(text: &str) -> Result<u64, String> {
    text.trim()
        .parse()
        .map_err(|error: std::num::ParseIntError| format!("must be a whole number ({error})"))
}

fn same_value(row: SettingRow, left: &Config, right: &Config) -> bool {
    match row {
        SettingRow::View => left.view == right.view,
        SettingRow::Sort => left.sort == right.sort,
        SettingRow::TrackUnread => left.track_unread == right.track_unread,
        SettingRow::TrackCost => left.track_cost == right.track_cost,
        SettingRow::HideIdleAfterMins => left.hide_idle_after_mins == right.hide_idle_after_mins,
        SettingRow::HistoryDays => left.history.days == right.history.days,
        SettingRow::HistoryLimit => left.history.limit == right.history.limit,
        SettingRow::Columns => left.columns == right.columns,
        SettingRow::HiddenPanels => left.panels == right.panels,
        SettingRow::DetailFollow => left.follow_detail == right.follow_detail,
        SettingRow::NotifyEnabled => left.notify.enabled == right.notify.enabled,
        SettingRow::NotifyOn => left.notify.on == right.notify.on,
        SettingRow::NotifyAfterSecs => left.notify.after == right.notify.after,
        SettingRow::NotifyBell => left.notify.bell == right.notify.bell,
        SettingRow::NotifyCommand => left.notify.command == right.notify.command,
        SettingRow::AllowFromDashboard => left.allow_from_dashboard == right.allow_from_dashboard,
        SettingRow::OpenCommand => left.open_command == right.open_command,
    }
}
