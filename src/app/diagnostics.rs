//! Standing problems the footer reports until the thing that failed works again.

#[derive(Debug, Default)]
pub(super) struct Diagnostics {
    pub(super) refresh_error: Option<String>,
    pub(super) watch_error: Option<String>,
    pub(super) seen_error: Option<String>,
    pub(super) marks_error: Option<String>,
    pub(super) cost_error: Option<String>,
}
