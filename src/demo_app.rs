//! The fictional sessions wired into an [`App`], for `examples/demo.rs`.

use crate::app::{App, ViewMode};
use crate::cost_ledger::{CostLedger, Day};
use crate::demo;
use crate::marks::{self, MarksStore};
use crate::provider::FixedProvider;

/// An app showing the fictional sessions, with their cost, marks and history.
pub fn app() -> App {
    App::new(vec![Box::new(FixedProvider(demo::realistic_sessions()))])
        .with_view(ViewMode::Tree)
        .with_approval_from_dashboard(true)
        .with_cost_ledger(observed_cost_ledger())
        .with_marks_store(marks_store())
        .with_fixed_history(demo::history_rows())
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
