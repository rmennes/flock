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
use super::{OpenCodeServer, PendingPermission, Snapshot};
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

impl OpenCodeServer for HttpServer {
    fn snapshot(&mut self) -> anyhow::Result<Option<Snapshot>> {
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
        let active: Envelope<ActiveSessions> = match api.get("/api/session/active", &[]) {
            Ok(active) => active,
            // A stale registration whose PID now belongs to some other process.
            Err(error) if is_connection_refused(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut snapshot = read_sessions(&api, active.data)?;
        snapshot.version = registration.version;
        Ok(Some(snapshot))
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
        if let Some(root) = roots.find(api, &session_id)? {
            active_directories.insert(root.directory);
            snapshot.active_session_ids.insert(root.id);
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
            if let Some(root) = roots.find(api, &request.session_id)? {
                snapshot.permissions.push(PendingPermission {
                    session_id: root.id,
                    action: request.action,
                });
            }
        }
        let forms: Envelope<Vec<Form>> = api.get("/api/form", &query)?;
        for form in forms.data {
            if let Some(root) = roots.find(api, &form.session_id)? {
                snapshot.form_session_ids.insert(root.id);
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
struct Root {
    id: String,
    directory: PathBuf,
}

/// The root sessions seen so far, fetching those the recent page did not include.
struct RootSessions {
    sessions: HashMap<String, Session>,
    root_of_subagent: HashMap<String, Root>,
}

impl RootSessions {
    fn new(recent: Vec<Session>) -> Self {
        Self {
            sessions: recent
                .into_iter()
                .map(|session| (session.id.clone(), session))
                .collect(),
            root_of_subagent: HashMap::new(),
        }
    }

    /// `None` when `session_id` names no session, such as one deleted a moment ago.
    fn find(&mut self, api: &Api<'_>, session_id: &str) -> anyhow::Result<Option<Root>> {
        let mut current_id = session_id.to_owned();
        for _ in 0..MAX_SUBAGENT_DEPTH {
            if let Some(root) = self.root_of_subagent.get(&current_id) {
                return Ok(Some(root.clone()));
            }
            let session = match self.sessions.remove(&current_id) {
                Some(known) => known,
                None => match fetch_session(api, &current_id)? {
                    Some(fetched) => fetched,
                    None => return Ok(None),
                },
            };
            if let Some(parent_id) = session.parent_id {
                current_id = parent_id;
                continue;
            }
            let root = Root {
                id: session.id.clone(),
                directory: session.directory().clone(),
            };
            if session_id != root.id {
                self.root_of_subagent
                    .insert(session_id.to_owned(), root.clone());
            }
            self.sessions.insert(root.id.clone(), session);
            return Ok(Some(root));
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
