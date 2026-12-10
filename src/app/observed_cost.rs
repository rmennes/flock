//! The observed cost ledger that records what sessions cost across restarts.

use std::path::PathBuf;

use super::App;
use crate::cost_ledger::{CostLedger, CostSummary, Day};

impl App {
    /// Turns on the observed cost ledger kept at `ledger_path`. When the file cannot be
    /// used, the ledger stays off and the footer says why.
    pub fn track_cost(mut self, ledger_path: Option<PathBuf>) -> Self {
        let Some(ledger_path) = ledger_path else {
            self.diagnostics.cost_error =
                Some("observed cost is off: set XDG_STATE_HOME or HOME".to_owned());
            return self;
        };
        match CostLedger::load(ledger_path, Day::today()) {
            Ok(ledger) => self.cost_ledger = Some(ledger),
            Err(error) => {
                self.diagnostics.cost_error = Some(format!("observed cost is off: {error:#}"))
            }
        }
        self
    }

    #[cfg(any(test, feature = "demo-support"))]
    pub(crate) fn with_cost_ledger(mut self, ledger: CostLedger) -> Self {
        self.cost_ledger = Some(ledger);
        self
    }

    pub fn observed_cost(&self) -> Option<CostSummary> {
        self.cost_ledger
            .as_ref()
            .map(|ledger| ledger.summary(Day::today()))
    }

    pub(super) fn record_observed_cost(&mut self) {
        let Some(ledger) = self.cost_ledger.as_mut() else {
            return;
        };
        let today = Day::today();
        ledger.record(&self.sessions, today);
        if !ledger.has_unsaved_changes() {
            return;
        }
        self.diagnostics.cost_error = ledger
            .save(today)
            .err()
            .map(|error| format!("observed cost not saved: {error:#}"));
    }
}
