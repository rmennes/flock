//! The fictional sessions wired into an [`App`], for `examples/demo.rs`.

use std::time::{Duration, Instant};

use crate::app::{App, ViewMode};
use crate::cost_ledger::{CostLedger, Day};
use crate::demo;
use crate::marks::{self, MarksStore};
use crate::model::{Attention, EpochMillis, Session};
use crate::provider::{FixedProvider, Provider};

/// Long enough for a viewer to take in the calm dashboard before something changes.
const CALM_PERIOD: Duration = Duration::from_secs(4);

/// An app showing the fictional sessions, with their cost, marks and history.
pub fn app() -> App {
    App::new(vec![Box::new(FixedProvider(demo::realistic_sessions()))])
        .with_view(ViewMode::Tree)
        .allow_answering_prompts()
        .with_cost_ledger(observed_cost_ledger())
        .with_marks_store(marks_store())
        .with_fixed_history(demo::history_rows())
}

/// An app where nothing waits at first and then the webapp session asks for permission, for
/// recording the README animation. It pins nothing, so that session can reach the top.
pub fn story_app() -> App {
    App::new(vec![Box::new(StoryProvider::new())])
        .with_view(ViewMode::Tree)
        .with_cost_ledger(observed_cost_ledger())
}

struct StoryProvider {
    sessions: Vec<Session>,
    started: Instant,
}

impl StoryProvider {
    fn new() -> Self {
        Self {
            sessions: demo::realistic_sessions(),
            started: Instant::now(),
        }
    }
}

impl Provider for StoryProvider {
    fn name(&self) -> &'static str {
        "story"
    }

    fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
        let is_calm = self.started.elapsed() < CALM_PERIOD;
        let mut sessions = self.sessions.clone();
        for session in &mut sessions {
            if session.session_id == demo::WEBAPP_SESSION_ID && !is_calm {
                session.status_updated_at = Some(EpochMillis::now());
            } else if session.attention.needs_you() {
                keep_working(session);
            }
        }
        Ok(sessions)
    }
}

fn keep_working(session: &mut Session) {
    session.attention = Attention::Working;
    session.waiting_reason = None;
    session.pending_requests = Default::default();
}

/// Twelve days of observed cost, so the header shows the figure and when tracking began.
fn observed_cost_ledger() -> CostLedger {
    let today = Day::today();
    let daily_costs: Vec<(Day, f64)> = (0..12)
        .map(|days_ago| {
            (
                today.days_before(days_ago),
                28.0 + 11.5 * (days_ago % 4) as f64,
            )
        })
        .collect();
    CostLedger::in_memory(today.days_before(11), &daily_costs)
}

/// The connector session pinned, and the infra session nicknamed.
fn marks_store() -> MarksStore {
    MarksStore::in_memory(
        &[marks::session_key("7f2e-connector")],
        &[("e5f6-infra", "terraform cleanup")],
    )
}
