//! Desktop notifications for sessions that need the user while flock is not in focus.

mod delivery;
mod notifier;
mod planner;

use std::time::Duration;

use crate::model::Attention;
use crate::named_choice::NamedChoice;

pub(crate) use delivery::Delivery;
pub use notifier::Notifier;
pub(crate) use notifier::PendingNotification;
pub(crate) use planner::{Notification, NotificationPlanner};

/// The states a session can be notified about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyState {
    Permission,
    Plan,
    Answer,
    Error,
    Finished,
}

impl NamedChoice for NotifyState {
    const ALL: &'static [Self] = &[
        NotifyState::Permission,
        NotifyState::Plan,
        NotifyState::Answer,
        NotifyState::Error,
        NotifyState::Finished,
    ];

    fn name(self) -> &'static str {
        match self {
            NotifyState::Permission => "permission",
            NotifyState::Plan => "plan",
            NotifyState::Answer => "answer",
            NotifyState::Error => "error",
            NotifyState::Finished => "finished",
        }
    }
}

impl NotifyState {
    fn of(attention: Attention) -> Option<Self> {
        match attention {
            Attention::NeedsPermission => Some(NotifyState::Permission),
            Attention::NeedsPlan => Some(NotifyState::Plan),
            Attention::NeedsAnswer => Some(NotifyState::Answer),
            Attention::Errored => Some(NotifyState::Error),
            Attention::Unread => Some(NotifyState::Finished),
            _ => None,
        }
    }

    fn description(self) -> &'static str {
        match self {
            NotifyState::Permission => "needs permission",
            NotifyState::Plan => "plan ready",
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
    pub command: Vec<String>,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            on: vec![
                NotifyState::Permission,
                NotifyState::Plan,
                NotifyState::Answer,
                NotifyState::Error,
            ],
            after: Duration::from_secs(10),
            bell: false,
            command: Vec::new(),
        }
    }
}
