//! Assembles a snapshot from the server's routes.
//!
//! Subagents are sessions of their own on the server. lek shows the conversation the user
//! started, so whatever a subagent is doing or waiting for counts for its root session.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::PathBuf;

use anyhow::bail;

use super::api::{Api, new_agent};
use super::discovery::{loopback_address, read_registration, registration_path};
use super::wire::{ActiveSessions, Envelope, Form, PermissionRequest, Session};
use super::{OpenCodeServer, PendingPermission, ServerSession, Snapshot};
use crate::provider::liveness::ProcessStartTimes;

const RECENT_SESSION_LIMIT: &str = "100";
const MAX_SUBAGENT_DEPTH: usize = 16;

pub(in crate::provider::opencode) struct HttpServer {
    registration_path: Option<PathBuf>,
    is_running: fn(u32) -> anyhow::Result<bool>,
    agent: ureq::Agent,
}

impl HttpServer {
    pub(in crate::provider::opencode) fn new() -> Self {
        Self {
            registration_path: registration_path(
                std::env::var_os("XDG_STATE_HOME"),
                dirs::home_dir(),
            ),
            is_running: is_process_running,
            agent: new_agent(),
        }
    }

    #[cfg(test)]
    pub(super) fn with_registration(
        path: PathBuf,
        is_running: fn(u32) -> anyhow::Result<bool>,
    ) -> Self {
        Self {
            registration_path: Some(path),
            is_running,
            agent: new_agent(),
        }
    }
}

fn is_process_running(pid: u32) -> anyhow::Result<bool> {
    Ok(ProcessStartTimes::of_processes(&[pid])?
        .identify(pid, None)
        .is_some())
}

impl HttpServer {
    /// The API of the registered server and its version; `None` when none is running.
    fn connect(&self) -> anyhow::Result<Option<(Api<'_>, Option<String>)>> {
        let Some(path) = &self.registration_path else {
            bail!("cannot look for an OpenCode server: set HOME or XDG_STATE_HOME");
        };
        let Some(registration) = read_registration(path)? else {
            return Ok(None);
        };
        if !(self.is_running)(registration.pid)? {
            return Ok(None);
        }
        let address = loopback_address(&registration.url)?;
        let api = Api::new(&self.agent, address, registration.password.as_deref());
        Ok(Some((api, registration.version)))
    }
}

impl OpenCodeServer for HttpServer {
    fn snapshot(&mut self) -> anyhow::Result<Option<Snapshot>> {
        let Some((api, version)) = self.connect()? else {
            return Ok(None);
        };
        let active: Envelope<ActiveSessions> = match api.get("/api/session/active", &[]) {
            Ok(active) => active,
            // A stale registration whose PID now belongs to some other process.
            Err(error) if is_connection_refused(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut snapshot = read_sessions(&api, active.data)?;
        snapshot.version = version;
        Ok(Some(snapshot))
    }

    fn sessions_named(&mut self, session_ids: &[String]) -> anyhow::Result<Vec<ServerSession>> {
        let Some((api, _)) = self.connect()? else {
            return Ok(Vec::new());
        };
        let mut sessions = Vec::new();
        for session_id in session_ids {
            if let Some(session) = fetch_session(&api, session_id)?
                && session.parent_id.is_none()
            {
                sessions.push(session.into());
            }
        }
        Ok(sessions)
    }
}

fn is_connection_refused(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<ureq::Error>(),
        Some(ureq::Error::Io(cause)) if cause.kind() == io::ErrorKind::ConnectionRefused
    )
}

fn read_sessions(api: &Api<'_>, active: ActiveSessions) -> anyhow::Result<Snapshot> {
    let recent: Envelope<Vec<Session>> = api.get(
        "/api/session",
        &[
            ("limit", RECENT_SESSION_LIMIT),
            ("order", "desc"),
            ("archived", "false"),
            ("parentID", "null"),
        ],
    )?;
    let mut roots = RootSessions::new(recent.data);
    let mut snapshot = Snapshot::default();
    let mut active_directories = BTreeSet::new();
    for session_id in active.into_keys() {
        if let Some(lineage) = roots.trace(api, &session_id)? {
            active_directories.insert(lineage.directory);
            snapshot.active_session_ids.insert(lineage.root_id);
        }
    }
    for directory in &active_directories {
        let Some(directory) = directory.to_str() else {
            bail!("OpenCode session directory is not valid UTF-8");
        };
        let query = [("location[directory]", directory)];
        let permissions: Envelope<Vec<PermissionRequest>> =
            api.get("/api/permission/request", &query)?;
        for request in permissions.data {
            if let Some(lineage) = roots.trace(api, &request.session_id)? {
                snapshot.permissions.push(PendingPermission {
                    session_id: lineage.root_id,
                    action: request.action,
                });
            }
        }
        let forms: Envelope<Vec<Form>> = api.get("/api/form", &query)?;
        for form in forms.data {
            if let Some(lineage) = roots.trace(api, &form.session_id)? {
                snapshot.form_session_ids.insert(lineage.root_id);
            }
        }
    }
    snapshot.sessions = roots.sessions.into_values().map(Into::into).collect();
    snapshot
        .sessions
        .sort_by_cached_key(|session| (Reverse(session.updated_at), session.id.clone()));
    Ok(snapshot)
}

#[derive(Clone)]
struct Lineage {
    root_id: String,
    /// The session's own directory, which scopes its pending requests.
    directory: PathBuf,
}

/// The root sessions seen so far, fetching those the recent page did not include.
struct RootSessions {
    sessions: HashMap<String, Session>,
    subagents: HashMap<String, Lineage>,
}

impl RootSessions {
    fn new(recent: Vec<Session>) -> Self {
        Self {
            sessions: recent
                .into_iter()
                .map(|session| (session.id.clone(), session))
                .collect(),
            subagents: HashMap::new(),
        }
    }

    /// `None` when `session_id` names no session, such as one deleted a moment ago.
    fn trace(&mut self, api: &Api<'_>, session_id: &str) -> anyhow::Result<Option<Lineage>> {
        if let Some(lineage) = self.subagents.get(session_id) {
            return Ok(Some(lineage.clone()));
        }
        let mut current_id = session_id.to_owned();
        let mut own_directory = None;
        for _ in 0..MAX_SUBAGENT_DEPTH {
            let session = match self.sessions.remove(&current_id) {
                Some(known) => known,
                None => match fetch_session(api, &current_id)? {
                    Some(fetched) => fetched,
                    None => return Ok(None),
                },
            };
            let directory = own_directory.get_or_insert_with(|| session.directory().clone());
            if let Some(parent_id) = session.parent_id {
                current_id = parent_id;
                continue;
            }
            let lineage = Lineage {
                root_id: session.id.clone(),
                directory: directory.clone(),
            };
            if session_id != lineage.root_id {
                self.subagents
                    .insert(session_id.to_owned(), lineage.clone());
            }
            self.sessions.insert(session.id.clone(), session);
            return Ok(Some(lineage));
        }
        bail!("OpenCode subagents are nested deeper than {MAX_SUBAGENT_DEPTH} sessions")
    }
}

fn fetch_session(api: &Api<'_>, session_id: &str) -> anyhow::Result<Option<Session>> {
    // Forms can belong to something other than a session, and the id goes into the path.
    let is_session_id = session_id.starts_with("ses_")
        && session_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_');
    if !is_session_id {
        return Ok(None);
    }
    let found: Option<Envelope<Session>> =
        api.get_if_found(&format!("/api/session/{session_id}"), &[])?;
    Ok(found.map(|envelope| envelope.data))
}
