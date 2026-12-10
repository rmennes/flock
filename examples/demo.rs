//! Runs flock on fictional sessions, for trying the UI without live agents and for
//! recording the README screenshots. The sessions have no recorded process start time,
//! so flock refuses to kill them, and their prompt answers go to terminals that do not exist.

use flock::app::{App, ViewMode};
use flock::demo;
use flock::provider::FixedProvider;
use flock::tui;

fn main() -> anyhow::Result<()> {
    let provider = FixedProvider(demo::realistic_sessions());
    let mut app = App::new(vec![Box::new(provider)])
        .with_view(ViewMode::Tree)
        .with_approval_from_dashboard(true)
        .with_cost_ledger(demo::observed_cost_ledger())
        .with_marks_store(demo::marks_store())
        .with_fixed_history(demo::history_rows());
    tui::run(&mut app)
}
