//! What lek reads from OpenCode's background server.

mod api;
mod discovery;
mod http;
#[cfg(test)]
mod tests;
mod wire;

use std::collections::HashSet;
use std::path::PathBuf;

use crate::model::EpochMillis;

pub(super) use http::HttpServer;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ServerSession {
    pub id: String,
    pub title: Option<String>,
    pub directory: PathBuf,
    pub model: Option<String>,
    pub created_at: EpochMillis,
    pub updated_at: EpochMillis,
    /// When the latest turn ended.
    pub idle_at: Option<EpochMillis>,
    pub has_failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingPermission {
    pub session_id: String,
    /// The kind of request, such as `shell`; never the command or path it is about.
    pub action: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub version: Option<String>,
    pub sessions: Vec<ServerSession>,
    pub active_session_ids: HashSet<String>,
    pub permissions: Vec<PendingPermission>,
    /// Sessions holding a question or other form.
    pub form_session_ids: HashSet<String>,
}

pub(super) trait OpenCodeServer: Send {
    /// `None` when no server is running, which is not an error; lek never starts one.
    fn snapshot(&mut self) -> anyhow::Result<Option<Snapshot>>;

    /// Those of `session_ids` that name a session the user started, however long ago it was
    /// last used.
    fn sessions_named(&mut self, session_ids: &[String]) -> anyhow::Result<Vec<ServerSession>>;
}
