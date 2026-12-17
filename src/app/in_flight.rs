//! What the event loop is running off the UI thread, so a second request waits for it.

#[derive(Debug, Default)]
pub(super) struct InFlightWork {
    pub(super) is_running_action: bool,
    pub(super) is_killing: bool,
    pub(super) is_sending_decision: bool,
    pub(super) is_collecting: bool,
    pub(super) has_queued_collection: bool,
    pub(super) chat_history_session_id: Option<String>,
    pub(super) jump_target: Option<String>,
}
