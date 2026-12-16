use std::collections::HashSet;

const TERMINAL_TASK_STATUSES: [&str; 4] = ["completed", "failed", "killed", "stopped"];

/// The background commands and async agents that have started and not yet reported back.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct BackgroundTasks {
    open_ids: HashSet<String>,
    finished_ids: HashSet<String>,
}

impl BackgroundTasks {
    /// A fast command can log its notification before the tool result that names it, so an id
    /// that already finished must not open again.
    pub(super) fn started(&mut self, task_id: String) {
        if self.finished_ids.contains(&task_id) {
            return;
        }
        self.open_ids.insert(task_id);
    }

    /// Applies a task notification. Notifications without a terminal status, such as monitor
    /// events, leave their task running.
    pub(super) fn finished(&mut self, notification: &str) {
        if let Some(task_id) = finished_task_id(notification) {
            self.open_ids.remove(task_id);
            self.finished_ids.insert(task_id.to_string());
        }
    }

    pub(super) fn has_open(&self) -> bool {
        !self.open_ids.is_empty()
    }
}

fn finished_task_id(notification: &str) -> Option<&str> {
    let status = tag_text(notification, "status")?;
    if !TERMINAL_TASK_STATUSES.contains(&status) {
        return None;
    }
    tag_text(notification, "task-id")
}

fn tag_text<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let (_, after_open) = text.split_once(&format!("<{tag}>"))?;
    let (inner, _) = after_open.split_once(&format!("</{tag}>"))?;
    Some(inner.trim())
}
