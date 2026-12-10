use std::collections::VecDeque;

use crate::model::Session;
use crate::provider::Provider;

/// Returns the next scripted batch on every collect, repeating the last one.
pub(super) struct ScriptedProvider(pub(super) VecDeque<Vec<Session>>);

impl Provider for ScriptedProvider {
    fn name(&self) -> &'static str {
        "scripted"
    }

    fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
        if self.0.len() > 1 {
            return Ok(self.0.pop_front().unwrap_or_default());
        }
        Ok(self.0.front().cloned().unwrap_or_default())
    }
}
