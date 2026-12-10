//! Desktop notifications for sessions that need the user while flock is not in focus.

mod delivery;
mod notifier;
mod planner;

use std::time::Duration;

use crate::model::Attention;

pub(crate) use delivery::{Delivery, split_command};
pub use notifier::{Notifier, PendingNotification};
pub(crate) use planner::{Notification, NotificationPlanner};

/// The states a session can be notified about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyState {
    Permission,
    Answer,
    Error,
    Finished,
}

impl NotifyState {
    pub const ALL: [NotifyState; 4] = [
        NotifyState::Permission,
        NotifyState::Answer,
        NotifyState::Error,
        NotifyState::Finished,
    ];

    pub fn name(self) -> &'static str {
        match self {
            NotifyState::Permission => "permission",
            NotifyState::Answer => "answer",
            NotifyState::Error => "error",
            NotifyState::Finished => "finished",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.name() == name)
    }

    fn of(attention: Attention) -> Option<Self> {
        match attention {
            Attention::NeedsPermission => Some(NotifyState::Permission),
            Attention::NeedsAnswer => Some(NotifyState::Answer),
            Attention::Errored => Some(NotifyState::Error),
            Attention::Unread => Some(NotifyState::Finished),
            _ => None,
        }
    }

    fn description(self) -> &'static str {
        match self {
            NotifyState::Permission => "needs permission",
            NotifyState::Answer => "needs an answer",
            NotifyState::Error => "errored",
            NotifyState::Finished => "finished",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyConfig {
    pub enabled: bool,
    pub on: Vec<NotifyState>,
    pub after: Duration,
    pub bell: bool,
    pub command: String,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            on: vec![
                NotifyState::Permission,
                NotifyState::Answer,
                NotifyState::Error,
            ],
            after: Duration::from_secs(10),
            bell: false,
            command: String::new(),
        }
    }
}
