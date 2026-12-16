use std::time::Instant;

use super::{Delivery, Notification, NotificationPlanner, NotifyConfig};
use crate::model::Session;

/// A notification to hand to the event loop, which delivers it off the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingNotification {
    pub notification: Notification,
    pub delivery: Delivery,
}

/// The planner plus what the app must remember between refreshes: focus, the notification
/// awaiting delivery and the last delivery failure.
pub struct Notifier {
    planner: NotificationPlanner,
    delivery: Delivery,
    is_focused: bool,
    pending: Option<PendingNotification>,
    delivery_error: Option<String>,
}

impl Notifier {
    pub fn new(config: &NotifyConfig) -> Self {
        Self {
            planner: NotificationPlanner::new(config.on.clone(), config.after),
            delivery: Delivery::new(config.bell, config.command.clone()),
            is_focused: false,
            pending: None,
            delivery_error: None,
        }
    }

    /// Applies new settings while keeping focus, the pending notification and which sessions
    /// were already notified about.
    pub fn reconfigure(&mut self, config: &NotifyConfig) {
        self.planner.reconfigure(config.on.clone(), config.after);
        self.delivery = Delivery::new(config.bell, config.command.clone());
    }

    pub fn set_focused(&mut self, is_focused: bool) {
        self.is_focused = is_focused;
    }

    pub fn observe(&mut self, sessions: &[Session], now: Instant) {
        let Some(notification) = self.planner.plan(sessions, now, self.is_focused) else {
            return;
        };
        self.pending = Some(PendingNotification {
            notification,
            delivery: self.delivery.clone(),
        });
    }

    pub fn take_pending(&mut self) -> Option<PendingNotification> {
        self.pending.take()
    }

    pub fn finish_delivery(&mut self, result: anyhow::Result<()>) {
        self.delivery_error = result
            .err()
            .map(|error| format!("notification not delivered: {error:#}"));
    }

    pub fn delivery_error(&self) -> Option<&str> {
        self.delivery_error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::model::Attention;

    fn notifier() -> Notifier {
        let config = NotifyConfig {
            enabled: true,
            after: Duration::from_secs(0),
            ..NotifyConfig::default()
        };
        Notifier::new(&config)
    }

    fn waiting_session() -> Session {
        Session {
            session_id: "a".to_owned(),
            name: "a".to_owned(),
            attention: Attention::NeedsPermission,
            ..Session::default()
        }
    }

    #[test]
    fn a_due_notification_is_handed_out_once() {
        let now = Instant::now();
        let mut notifier = notifier();
        notifier.observe(&[], now);
        notifier.observe(&[waiting_session()], now);

        assert!(notifier.take_pending().is_some());
        assert!(notifier.take_pending().is_none());
    }

    #[test]
    fn nothing_is_pending_while_the_terminal_is_focused() {
        let now = Instant::now();
        let mut notifier = notifier();
        notifier.set_focused(true);
        notifier.observe(&[], now);
        notifier.observe(&[waiting_session()], now);

        assert!(notifier.take_pending().is_none());
    }

    #[test]
    fn focus_survives_reconfiguring() {
        let now = Instant::now();
        let mut notifier = notifier();
        notifier.set_focused(true);
        notifier.observe(&[], now);

        notifier.reconfigure(&NotifyConfig {
            enabled: true,
            after: Duration::from_secs(0),
            bell: true,
            ..NotifyConfig::default()
        });
        notifier.observe(&[waiting_session()], now);

        assert!(notifier.take_pending().is_none());
    }

    #[test]
    fn reconfiguring_changes_how_the_next_notification_is_delivered() {
        let now = Instant::now();
        let mut notifier = notifier();
        notifier.observe(&[], now);

        notifier.reconfigure(&NotifyConfig {
            enabled: true,
            after: Duration::from_secs(0),
            bell: true,
            ..NotifyConfig::default()
        });
        notifier.observe(&[waiting_session()], now);

        let pending = notifier.take_pending().expect("a notification is due");
        assert_eq!(pending.delivery, Delivery::new(true, Vec::new()));
    }

    #[test]
    fn a_failed_delivery_is_reported_until_the_next_one_succeeds() {
        let mut notifier = notifier();

        notifier.finish_delivery(Err(anyhow::anyhow!("no notifier")));
        assert_eq!(
            notifier.delivery_error(),
            Some("notification not delivered: no notifier")
        );

        notifier.finish_delivery(Ok(()));
        assert_eq!(notifier.delivery_error(), None);
    }
}
