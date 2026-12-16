use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::NotifyState;
use crate::model::Session;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub title: String,
    pub body: String,
    pub name: String,
    pub state: String,
    pub count: usize,
}

struct WatchedSession {
    name: String,
    state: NotifyState,
    since: Instant,
    is_settled: bool,
}

/// Decides which sessions to notify about. Pure: the caller supplies the clock and focus and
/// delivers whatever it returns.
pub(crate) struct NotificationPlanner {
    states: Vec<NotifyState>,
    grace_period: Duration,
    watched: HashMap<String, WatchedSession>,
    has_baseline: bool,
    states_added_since_last_track: Vec<NotifyState>,
}

impl NotificationPlanner {
    pub(crate) fn new(states: Vec<NotifyState>, grace_period: Duration) -> Self {
        Self {
            states,
            grace_period,
            watched: HashMap::new(),
            has_baseline: false,
            states_added_since_last_track: Vec::new(),
        }
    }

    /// Keeps what is already watched, so grace timers and settled sessions carry over; a
    /// session that only now falls in a notifiable state counts as baseline, not news.
    pub(crate) fn reconfigure(&mut self, states: Vec<NotifyState>, grace_period: Duration) {
        self.states_added_since_last_track = states
            .iter()
            .copied()
            .filter(|state| !self.states.contains(state))
            .collect();
        self.states = states;
        self.grace_period = grace_period;
    }

    /// Sessions already in a notifiable state on the first call are the baseline: the user
    /// has just opened flock and can see them. A session is settled once it was notified
    /// about, or came due while flock had focus, so each state entry notifies at most once.
    pub(crate) fn plan(
        &mut self,
        sessions: &[Session],
        now: Instant,
        is_focused: bool,
    ) -> Option<Notification> {
        self.track(sessions, now);
        let due = self.settle_due(now);
        if is_focused {
            return None;
        }
        notification_for(&due)
    }

    fn track(&mut self, sessions: &[Session], now: Instant) {
        let is_baseline = !self.has_baseline;
        self.has_baseline = true;
        let added_states = std::mem::take(&mut self.states_added_since_last_track);
        let mut previous = std::mem::take(&mut self.watched);
        for session in sessions {
            let Some(state) =
                NotifyState::of(session.attention).filter(|state| self.states.contains(state))
            else {
                continue;
            };
            let name = session.display_name().to_owned();
            let watched = match previous.remove(&session.session_id) {
                Some(existing) if existing.state == state => WatchedSession { name, ..existing },
                _ => WatchedSession {
                    name,
                    state,
                    since: now,
                    is_settled: is_baseline || added_states.contains(&state),
                },
            };
            self.watched.insert(session.session_id.clone(), watched);
        }
    }

    fn settle_due(&mut self, now: Instant) -> Vec<(String, NotifyState)> {
        let mut due: Vec<(String, NotifyState)> = self
            .watched
            .values_mut()
            .filter(|watched| {
                !watched.is_settled && now.duration_since(watched.since) >= self.grace_period
            })
            .map(|watched| {
                watched.is_settled = true;
                (watched.name.clone(), watched.state)
            })
            .collect();
        due.sort_by(|left, right| left.0.cmp(&right.0));
        due
    }
}

fn notification_for(due: &[(String, NotifyState)]) -> Option<Notification> {
    let (first_name, first_state) = due.first()?;
    if due.len() == 1 {
        let state = first_state.description();
        return Some(Notification {
            title: format!("flock: {first_name}"),
            body: format!("{first_name} {state}"),
            name: first_name.clone(),
            state: state.to_owned(),
            count: 1,
        });
    }
    let names: Vec<&str> = due.iter().map(|(name, _)| name.as_str()).collect();
    let names = names.join(", ");
    Some(Notification {
        title: format!("flock: {} sessions need you", due.len()),
        body: names.clone(),
        name: names,
        state: "need you".to_owned(),
        count: due.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Attention;

    const GRACE: Duration = Duration::from_secs(10);

    fn session(id: &str, attention: Attention) -> Session {
        Session {
            session_id: id.to_owned(),
            name: id.to_owned(),
            attention,
            ..Session::default()
        }
    }

    fn planner() -> NotificationPlanner {
        NotificationPlanner::new(
            vec![
                NotifyState::Permission,
                NotifyState::Plan,
                NotifyState::Answer,
                NotifyState::Error,
            ],
            GRACE,
        )
    }

    fn after(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn a_session_that_stays_in_the_state_notifies_after_the_grace_period() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        let waiting = [session("a", Attention::NeedsPermission)];

        assert_eq!(planner.plan(&waiting, start, false), None);
        assert_eq!(planner.plan(&waiting, after(start, 9), false), None);
        let notification = planner
            .plan(&waiting, after(start, 10), false)
            .expect("due");

        assert_eq!(notification.body, "a needs permission");
        assert_eq!(notification.count, 1);
    }

    #[test]
    fn a_state_added_by_reconfiguring_does_not_notify_for_sessions_already_in_it() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        let finished = [session("a", Attention::Unread)];
        planner.plan(&finished, start, false);

        planner.reconfigure(vec![NotifyState::Finished], GRACE);

        assert_eq!(planner.plan(&finished, after(start, 60), false), None);
    }

    #[test]
    fn reconfiguring_keeps_the_grace_timer_of_a_session_still_waiting() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        let waiting = [session("a", Attention::NeedsPermission)];
        planner.plan(&waiting, start, false);

        planner.reconfigure(vec![NotifyState::Permission], Duration::from_secs(5));

        assert!(planner.plan(&waiting, after(start, 5), false).is_some());
    }

    #[test]
    fn answering_within_the_grace_period_means_no_notification() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        planner.plan(&[session("a", Attention::NeedsAnswer)], start, false);

        let working = [session("a", Attention::Working)];

        assert_eq!(planner.plan(&working, after(start, 11), false), None);
    }

    #[test]
    fn a_session_notifies_once_while_it_stays_in_the_state() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        let errored = [session("a", Attention::Errored)];
        planner.plan(&errored, start, false);
        planner
            .plan(&errored, after(start, 10), false)
            .expect("first");

        assert_eq!(planner.plan(&errored, after(start, 60), false), None);
    }

    #[test]
    fn a_session_that_starts_erroring_notifies_once_with_the_error_text() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[session("a", Attention::Working)], start, false);
        let errored = [session("a", Attention::Errored)];
        planner.plan(&errored, after(start, 1), false);

        let notification = planner
            .plan(&errored, after(start, 11), false)
            .expect("due");

        assert_eq!(notification.body, "a errored");
        assert_eq!(planner.plan(&errored, after(start, 60), false), None);
    }

    #[test]
    fn a_session_with_a_plan_ready_notifies_with_the_plan_text() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[session("a", Attention::Working)], start, false);
        let planned = [session("a", Attention::NeedsPlan)];
        planner.plan(&planned, after(start, 1), false);

        let notification = planner
            .plan(&planned, after(start, 11), false)
            .expect("due");

        assert_eq!(notification.body, "a plan ready");
    }

    #[test]
    fn re_entering_a_state_notifies_again() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        let errored = [session("a", Attention::Errored)];
        planner.plan(&errored, start, false);
        planner.plan(&errored, after(start, 10), false);
        planner.plan(&[session("a", Attention::Working)], after(start, 11), false);
        planner.plan(&errored, after(start, 12), false);

        let again = planner.plan(&errored, after(start, 22), false);

        assert!(again.is_some());
    }

    #[test]
    fn nothing_notifies_while_flock_has_focus() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, true);
        let waiting = [session("a", Attention::NeedsPermission)];
        planner.plan(&waiting, start, true);

        assert_eq!(planner.plan(&waiting, after(start, 10), true), None);
    }

    #[test]
    fn a_state_that_came_due_while_focused_does_not_notify_once_focus_is_lost() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, true);
        let waiting = [session("a", Attention::NeedsPermission)];
        planner.plan(&waiting, start, true);
        planner.plan(&waiting, after(start, 10), true);

        assert_eq!(planner.plan(&waiting, after(start, 11), false), None);
    }

    #[test]
    fn sessions_waiting_when_flock_starts_do_not_notify() {
        let start = Instant::now();
        let mut planner = planner();
        let waiting = [session("a", Attention::NeedsPermission)];
        planner.plan(&waiting, start, false);

        assert_eq!(planner.plan(&waiting, after(start, 30), false), None);
    }

    #[test]
    fn sessions_due_in_the_same_pass_become_one_notification() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        let waiting = [
            session("b", Attention::NeedsPermission),
            session("a", Attention::Errored),
            session("c", Attention::NeedsAnswer),
        ];
        planner.plan(&waiting, start, false);

        let notification = planner
            .plan(&waiting, after(start, 10), false)
            .expect("due");

        assert_eq!(notification.title, "flock: 3 sessions need you");
        assert_eq!(notification.name, "a, b, c");
        assert_eq!(notification.count, 3);
    }

    #[test]
    fn states_outside_the_configured_list_are_ignored() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        let finished = [session("a", Attention::Unread)];
        planner.plan(&finished, start, false);

        assert_eq!(planner.plan(&finished, after(start, 10), false), None);
    }

    #[test]
    fn finished_sessions_notify_when_finished_is_configured() {
        let start = Instant::now();
        let mut planner = NotificationPlanner::new(vec![NotifyState::Finished], GRACE);
        planner.plan(&[], start, false);
        let finished = [session("a", Attention::Unread)];
        planner.plan(&finished, start, false);

        let notification = planner
            .plan(&finished, after(start, 10), false)
            .expect("due");

        assert_eq!(notification.body, "a finished");
    }

    #[test]
    fn the_notification_uses_the_display_name() {
        let start = Instant::now();
        let mut planner = planner();
        planner.plan(&[], start, false);
        let titled = [Session {
            title: Some("Fix login".to_owned()),
            ..session("a", Attention::Errored)
        }];
        planner.plan(&titled, start, false);

        let notification = planner.plan(&titled, after(start, 10), false).expect("due");

        assert_eq!(notification.name, "Fix login");
    }
}
