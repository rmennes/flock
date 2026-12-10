use crate::pending_request::{PendingRequest, RequestOrigin};

use super::subagents::is_spawn_tool;

/// Tool calls a transcript has issued and not yet seen a result for.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct PendingToolCalls {
    calls: Vec<PendingCall>,
}

#[derive(Debug, Clone, PartialEq)]
struct PendingCall {
    request: PendingRequest,
    description: Option<String>,
}

impl PendingToolCalls {
    pub(super) fn record_call(&mut self, request: PendingRequest, description: Option<String>) {
        self.calls.push(PendingCall {
            request,
            description,
        });
    }

    pub(super) fn answer(&mut self, tool_use_id: &str) {
        self.calls
            .retain(|call| call.request.tool_use_id != tool_use_id);
    }

    pub(super) fn clear(&mut self) {
        self.calls.clear();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    pub(super) fn latest_description(&self) -> Option<&str> {
        self.calls.last()?.description.as_deref()
    }

    /// The calls a prompt can be waiting on, labelled with `origin`. Calls that spawn a
    /// subagent stay open while it runs, and nothing is asked of the user for them.
    pub(super) fn requests(&self, origin: &RequestOrigin) -> Vec<PendingRequest> {
        self.calls
            .iter()
            .filter(|call| !is_spawn_tool(&call.request.tool_name))
            .map(|call| PendingRequest {
                origin: origin.clone(),
                ..call.request.clone()
            })
            .collect()
    }
}
