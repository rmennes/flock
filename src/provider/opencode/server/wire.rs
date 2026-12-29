//! The server's responses, as far as lek reads them.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Deserialize;
use serde::de::IgnoredAny;

use super::ServerSession;
use crate::model::EpochMillis;

#[derive(Deserialize)]
pub(super) struct Envelope<T> {
    pub data: T,
}

pub(super) type ActiveSessions = HashMap<String, IgnoredAny>;

#[derive(Deserialize)]
pub(super) struct Session {
    pub id: String,
    #[serde(rename = "parentID")]
    pub parent_id: Option<String>,
    title: Option<String>,
    model: Option<Model>,
    outcome: Option<String>,
    time: Times,
    location: Location,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

#[derive(Deserialize)]
struct Times {
    created: u64,
    updated: u64,
    idle: Option<u64>,
    viewed: Option<u64>,
}

#[derive(Deserialize)]
struct Location {
    directory: PathBuf,
}

impl Session {
    pub(super) fn directory(&self) -> &PathBuf {
        &self.location.directory
    }
}

impl From<Session> for ServerSession {
    fn from(session: Session) -> Self {
        Self {
            id: session.id,
            title: session.title.filter(|title| !title.is_empty()),
            directory: session.location.directory,
            model: session.model.map(|model| model.id),
            created_at: EpochMillis(session.time.created),
            updated_at: EpochMillis(session.time.updated),
            idle_at: session.time.idle.map(EpochMillis),
            viewed_at: session.time.viewed.map(EpochMillis),
            has_failed: session.outcome.as_deref() == Some("failed"),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct PermissionRequest {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub action: String,
}

#[derive(Deserialize)]
pub(super) struct Form {
    #[serde(rename = "sessionID")]
    pub session_id: String,
}
