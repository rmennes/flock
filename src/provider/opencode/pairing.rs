//! Which window each OpenCode session is in. The server does not link the two, so they are
//! paired by the session named on a window's command line, or else by directory.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{EpochMillis, Location, SessionProcess};
use crate::provider::liveness;
use crate::provider::windows::AgentWindow;

use super::memory::{PairingMemory, WindowStart};
use super::server::ServerSession;
use super::window_command::WindowCommand;

/// Directories with symlinks resolved, so that a window in `/private/tmp` and a session in
/// `/tmp` compare equal.
#[derive(Default)]
pub(super) struct DirectoryIndex(HashMap<PathBuf, PathBuf>);

impl DirectoryIndex {
    pub(super) fn resolve(&mut self, directory: &Path) -> PathBuf {
        self.0
            .entry(directory.to_path_buf())
            // A deleted directory cannot be resolved, and then only its spelling can match.
            .or_insert_with(|| {
                fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf())
            })
            .clone()
    }
}

pub(super) struct Placement {
    pub(super) location: Location,
    /// `None` unless exactly one window can be the session's.
    pub(super) process: Option<SessionProcess>,
    /// Every window that could be the session's.
    candidates: Vec<(SessionProcess, WindowStart)>,
}

impl Placement {
    /// The candidates that can have run the turn that ended at `turn_end`, or all of them
    /// while a turn is unfinished.
    pub(super) fn windows_able_to_show(
        &self,
        turn_end: Option<EpochMillis>,
    ) -> Vec<SessionProcess> {
        self.candidates
            .iter()
            .filter(|(_, start)| {
                start.is_continuing
                    || turn_end
                        .is_none_or(|end| start.at.is_none_or(|started_at| started_at <= end))
            })
            .map(|(process, _)| process.clone())
            .collect()
    }

    fn among(windows: &[&Window]) -> Self {
        let candidates = windows
            .iter()
            .map(|window| (window.process.clone(), window.start()))
            .collect();
        match windows {
            [] => Self {
                location: Location::Unknown,
                process: None,
                candidates,
            },
            [window] => Self {
                location: window.location.clone(),
                process: Some(window.process.clone()),
                candidates,
            },
            _ => Self {
                location: Location::Ambiguous {
                    window_count: windows.len(),
                },
                process: None,
                candidates,
            },
        }
    }
}

struct Window {
    process: SessionProcess,
    directory: PathBuf,
    location: Location,
    started_at: Option<EpochMillis>,
    named_session_id: Option<String>,
    is_continuing: bool,
}

/// The windows showing sessions of the background server.
pub(super) struct Windows(Vec<Window>);

impl Window {
    fn start(&self) -> WindowStart {
        WindowStart {
            at: self.started_at,
            is_continuing: self.is_continuing,
        }
    }
}

impl Windows {
    pub(super) fn of(processes: Vec<AgentWindow>, directories: &mut DirectoryIndex) -> Self {
        let windows = processes.into_iter().filter_map(|window| {
            let command = WindowCommand::parse(&window.arguments)?;
            Some(Window {
                directory: directories.resolve(&started_in(&window.directory, command.directory)),
                started_at: liveness::started_at(&window.process),
                process: window.process,
                location: window.location,
                named_session_id: command.session_id,
                is_continuing: command.is_continuing,
            })
        });
        Self(windows.collect())
    }

    pub(super) fn processes(&self) -> Vec<&SessionProcess> {
        self.0.iter().map(|window| &window.process).collect()
    }

    pub(super) fn named_ids_missing_from(&self, sessions: &[ServerSession]) -> Vec<String> {
        let named_ids: BTreeSet<&String> = self
            .0
            .iter()
            .filter_map(|window| window.named_session_id.as_ref())
            .filter(|&named_id| sessions.iter().all(|session| &session.id != named_id))
            .collect();
        named_ids.into_iter().cloned().collect()
    }

    /// The sessions some window is taken to be showing: the one it names, or else the one in
    /// its directory whose turn ended last since it started. A window continuing the last
    /// session with no such turn yet takes the one updated last among those that already
    /// existed. No two windows claim the same.
    pub(super) fn claimed_session_ids<'a>(
        &self,
        sessions: &'a [ServerSession],
        directories: &mut DirectoryIndex,
        memory: &PairingMemory,
    ) -> HashSet<&'a str> {
        let mut claimed_ids: HashSet<&str> = sessions
            .iter()
            .map(|session| session.id.as_str())
            .filter(|&id| {
                self.0
                    .iter()
                    .any(|window| window.named_session_id.as_deref() == Some(id))
            })
            .collect();
        // A window naming a session the server no longer lists counts as naming none.
        let mut unnamed: Vec<(&Window, EpochMillis)> = self
            .0
            .iter()
            .filter(|window| {
                !window
                    .named_session_id
                    .as_deref()
                    .is_some_and(|named_id| claimed_ids.contains(named_id))
            })
            .filter_map(|window| Some((window, window.started_at?)))
            .collect();
        // The newest window has the fewest candidates, so it chooses first.
        unnamed.sort_by_key(|&(_, started_at)| std::cmp::Reverse(started_at));
        let mut awaiting_a_turn = Vec::new();
        for (window, started_at) in unnamed {
            let finished_last = sessions
                .iter()
                .filter(|session| !claimed_ids.contains(session.id.as_str()))
                .filter(|session| session.idle_at.is_some_and(|idle_at| idle_at >= started_at))
                .filter(|session| directories.resolve(&session.directory) == window.directory)
                .filter(|session| memory.allows(&session.id, window.start()))
                .max_by_key(|session| session.idle_at);
            match finished_last {
                Some(session) => {
                    claimed_ids.insert(session.id.as_str());
                }
                None if window.is_continuing => awaiting_a_turn.push((window, started_at)),
                None => {}
            }
        }
        for (window, started_at) in awaiting_a_turn {
            let continued = sessions
                .iter()
                .filter(|session| !claimed_ids.contains(session.id.as_str()))
                .filter(|session| session.created_at < started_at)
                .filter(|session| directories.resolve(&session.directory) == window.directory)
                .max_by_key(|session| session.updated_at)
                // Not the next best one: the window shows the last session or none.
                .filter(|session| memory.allows(&session.id, window.start()));
            if let Some(session) = continued {
                claimed_ids.insert(session.id.as_str());
            }
        }
        claimed_ids
    }

    pub(super) fn placement_of(
        &self,
        session_id: &str,
        directory: &Path,
        memory: &PairingMemory,
    ) -> Placement {
        let naming: Vec<&Window> = self
            .0
            .iter()
            .filter(|window| window.named_session_id.as_deref() == Some(session_id))
            .collect();
        if !naming.is_empty() {
            return Placement::among(&naming);
        }
        let in_directory: Vec<&Window> = self
            .0
            .iter()
            .filter(|window| window.directory == directory)
            .filter(|window| memory.allows(session_id, window.start()))
            .collect();
        Placement::among(&in_directory)
    }
}

/// OpenCode may or may not have moved into its directory argument, so a relative one that
/// does not exist below the process's directory is taken to be that directory already.
fn started_in(process_directory: &Path, argument: Option<PathBuf>) -> PathBuf {
    argument
        .map(|argument| process_directory.join(argument))
        .filter(|directory| directory.is_dir())
        .unwrap_or_else(|| process_directory.to_path_buf())
}
