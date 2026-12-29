//! Sessions of OpenCode, read from its background server and paired with the windows that
//! are open on this machine.

mod git_branch;
mod memory;
mod pairing;
mod server;
mod window_command;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::Path;

use anyhow::Context;

use crate::model::{Agent, Attention, AttentionSource, EpochMillis, Session};
use crate::provider::Provider;
use crate::provider::windows::{LiveWindowLister, WindowLister};

use memory::{PairingMemory, Sighting};
use pairing::{DirectoryIndex, Placement, Windows};
use server::{HttpServer, OpenCodeServer, ServerSession, Snapshot};

const PROGRAM: &str = "opencode";

pub(super) fn default_provider() -> OpenCodeProvider {
    let window_lister = <LiveWindowLister>::default();
    OpenCodeProvider::new(Box::new(HttpServer::new()), Box::new(window_lister))
}

pub(super) struct OpenCodeProvider {
    server: Box<dyn OpenCodeServer>,
    window_lister: Box<dyn WindowLister>,
    memory: PairingMemory,
}

impl OpenCodeProvider {
    fn new(server: Box<dyn OpenCodeServer>, window_lister: Box<dyn WindowLister>) -> Self {
        Self {
            server,
            window_lister,
            memory: PairingMemory::default(),
        }
    }
}

impl Provider for OpenCodeProvider {
    fn name(&self) -> &'static str {
        PROGRAM
    }

    fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
        let Some(mut snapshot) = self
            .server
            .snapshot()
            .context("reading the OpenCode server")?
        else {
            return Ok(Vec::new());
        };
        let processes = self
            .window_lister
            .windows_of(PROGRAM)
            .context("listing OpenCode windows")?;
        let mut directories = DirectoryIndex::default();
        let windows = Windows::of(processes, &mut directories);
        let unlisted_ids = windows.named_ids_missing_from(&snapshot.sessions);
        if !unlisted_ids.is_empty() {
            let named = self
                .server
                .sessions_named(&unlisted_ids)
                .context("reading the sessions OpenCode windows name")?;
            snapshot.sessions.extend(named);
        }
        Ok(self.rows(&snapshot, &windows, &mut directories))
    }
}

impl OpenCodeProvider {
    fn rows(
        &mut self,
        snapshot: &Snapshot,
        windows: &Windows,
        directories: &mut DirectoryIndex,
    ) -> Vec<Session> {
        let open_windows = windows.processes();
        let claimed_ids = windows.claimed_session_ids(&snapshot.sessions, directories);
        let mut listed_ids = HashSet::new();
        let mut sessions = Vec::new();
        for session in &snapshot.sessions {
            let state = State::of(session, snapshot);
            let directory = directories.resolve(&session.directory);
            let latest_turn_nearby = latest_turn_in(&directory, &snapshot.sessions, directories);
            let has_window = claimed_ids.contains(session.id.as_str())
                || self
                    .memory
                    .is_held(session, &open_windows, latest_turn_nearby);
            if !state.is_unfinished() && !(was_prompted(session) && has_window) {
                continue;
            }
            listed_ids.insert(session.id.as_str());
            let turn_end = session.idle_at.filter(|_| !state.is_unfinished());
            let sighting = Sighting {
                latest_turn_nearby,
                ..windows.sighting_of(&session.id, &directory, turn_end)
            };
            self.memory.note(session, sighting, &open_windows);
            let doubt = self.memory.doubt_about(session, &open_windows);
            let placement = windows.placement_of(&session.id, &directory, doubt);
            let version = snapshot.version.as_deref();
            sessions.push(build_session(session, state, placement, version));
        }
        self.memory.forget_all_but(&listed_ids);
        sessions
    }
}

struct State {
    attention: Attention,
    waiting_reason: Option<String>,
}

impl State {
    fn of(session: &ServerSession, snapshot: &Snapshot) -> Self {
        let permission = snapshot
            .permissions
            .iter()
            .find(|permission| permission.session_id == session.id);
        if let Some(permission) = permission {
            return Self {
                attention: Attention::NeedsPermission,
                waiting_reason: Some(format!("permission: {}", permission.action)),
            };
        }
        if snapshot.form_session_ids.contains(&session.id) {
            return Self {
                attention: Attention::NeedsAnswer,
                waiting_reason: Some("form".to_owned()),
            };
        }
        let attention = if snapshot.active_session_ids.contains(&session.id) {
            Attention::Working
        } else if session.has_failed {
            Attention::Errored
        } else {
            Attention::Idle
        };
        Self {
            attention,
            waiting_reason: None,
        }
    }

    /// Working or waiting on the user, so worth a row even without a window.
    fn is_unfinished(&self) -> bool {
        self.attention == Attention::Working || self.attention.is_inbox()
    }
}

fn latest_turn_in(
    directory: &Path,
    sessions: &[ServerSession],
    directories: &mut DirectoryIndex,
) -> Option<EpochMillis> {
    sessions
        .iter()
        .filter(|session| directories.resolve(&session.directory) == directory)
        .filter_map(|session| session.idle_at)
        .max()
}

fn was_prompted(session: &ServerSession) -> bool {
    session.idle_at.is_some() || session.has_failed
}

fn build_session(
    session: &ServerSession,
    state: State,
    placement: Placement,
    version: Option<&str>,
) -> Session {
    let mut problems = Vec::new();
    let git_branch = git_branch::branch_of(&session.directory).unwrap_or_else(|error| {
        problems.push(format!("{error:#}"));
        None
    });
    let status_updated_at = if state.is_unfinished() {
        Some(session.updated_at)
    } else {
        session.idle_at
    };
    Session {
        agent: Agent::OpenCode,
        process: placement.process,
        session_id: session.id.clone(),
        name: directory_name(&session.directory),
        title: session.title.clone().filter(|title| !title.is_empty()),
        model: session.model.clone(),
        cwd: session.directory.clone(),
        git_branch,
        version: version.map(str::to_owned),
        started_at: session.created_at,
        status_updated_at,
        attention: state.attention,
        attention_source: AttentionSource::Reported,
        waiting_reason: state.waiting_reason,
        location: placement.location,
        problems,
        ..Session::default()
    }
}

fn directory_name(directory: &Path) -> String {
    directory.file_name().map_or_else(
        || directory.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
