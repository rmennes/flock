//! Which window each OpenCode session is in. The server does not link the two, so they are
//! paired by the session named on a window's command line, or else by directory.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{EpochMillis, Location, SessionProcess};
use crate::provider::liveness;
use crate::provider::windows::AgentWindow;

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
}

impl Placement {
    fn among(windows: &[&Window]) -> Self {
        match windows {
            [] => Self {
                location: Location::Unknown,
                process: None,
            },
            [window] => Self {
                location: window.location.clone(),
                process: Some(window.process.clone()),
            },
            _ => Self {
                location: Location::Ambiguous {
                    window_count: windows.len(),
                },
                process: None,
            },
        }
    }
}

struct Window {
    process: SessionProcess,
    directory: PathBuf,
    location: Location,
    named_session_id: Option<String>,
}

/// The windows showing sessions of the background server.
pub(super) struct Windows(Vec<Window>);

impl Windows {
    pub(super) fn of(processes: Vec<AgentWindow>, directories: &mut DirectoryIndex) -> Self {
        let windows = processes.into_iter().filter_map(|window| {
            let command = WindowCommand::parse(&window.arguments)?;
            Some(Window {
                directory: directories.resolve(&started_in(&window.directory, command.directory)),
                process: window.process,
                location: window.location,
                named_session_id: command.session_id,
            })
        });
        Self(windows.collect())
    }

    /// The sessions some window is taken to be showing: the one it names, or else the one in
    /// its directory that was viewed last since it started. No two windows claim the same.
    pub(super) fn claimed_session_ids<'a>(
        &self,
        sessions: &'a [ServerSession],
        directories: &mut DirectoryIndex,
    ) -> HashSet<&'a str> {
        let mut claimed_ids = HashSet::new();
        let mut unnamed = Vec::new();
        for window in &self.0 {
            let named = sessions
                .iter()
                .find(|session| window.named_session_id.as_ref() == Some(&session.id));
            match named {
                Some(session) => {
                    claimed_ids.insert(session.id.as_str());
                }
                None => unnamed.push(window),
            }
        }
        // The newest window has the fewest candidates, so it chooses first.
        unnamed.sort_by_key(|window| std::cmp::Reverse(liveness::started_at(&window.process)));
        for window in unnamed {
            let Some(started_at) = liveness::started_at(&window.process) else {
                continue;
            };
            let last_viewed = sessions
                .iter()
                .filter(|session| !claimed_ids.contains(session.id.as_str()))
                .filter(|session| viewed_since(session, started_at))
                .filter(|session| directories.resolve(&session.directory) == window.directory)
                .max_by_key(|session| session.viewed_at);
            if let Some(session) = last_viewed {
                claimed_ids.insert(session.id.as_str());
            }
        }
        claimed_ids
    }

    pub(super) fn placement_of(&self, session_id: &str, directory: &Path) -> Placement {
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
            .collect();
        Placement::among(&in_directory)
    }
}

fn viewed_since(session: &ServerSession, moment: EpochMillis) -> bool {
    session
        .viewed_at
        .is_some_and(|viewed_at| viewed_at >= moment)
}

/// OpenCode may or may not have moved into its directory argument, so a relative one that
/// does not exist below the process's directory is taken to be that directory already.
fn started_in(process_directory: &Path, argument: Option<PathBuf>) -> PathBuf {
    argument
        .map(|argument| process_directory.join(argument))
        .filter(|directory| directory.is_dir())
        .unwrap_or_else(|| process_directory.to_path_buf())
}
