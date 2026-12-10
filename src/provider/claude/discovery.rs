use std::io;
use std::path::{Path, PathBuf};

use anyhow::Context;

use super::layout;
use super::liveness::ProcessIdentity;
use super::session_file::SessionFile;

pub(super) struct DiscoveredSession {
    pub(super) config_root: PathBuf,
    pub(super) file: SessionFile,
}

pub(super) struct LiveSession {
    pub(super) discovered: DiscoveredSession,
    pub(super) process: ProcessIdentity,
}

pub(super) fn read_session_files(config_root: &Path) -> anyhow::Result<Vec<DiscoveredSession>> {
    let sessions_dir = config_root.join("sessions");
    let entries = match std::fs::read_dir(&sessions_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("listing {}", sessions_dir.display()));
        }
    };
    let mut sessions = Vec::new();
    for entry in entries {
        let path = entry
            .with_context(|| format!("listing {}", sessions_dir.display()))?
            .path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let json = match std::fs::read_to_string(&path) {
            Ok(json) => json,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", path.display()));
            }
        };
        // A file caught mid-write fails to parse; the next refresh reads the complete file.
        if let Ok(file) = SessionFile::parse(&json) {
            sessions.push(DiscoveredSession {
                config_root: config_root.to_path_buf(),
                file,
            });
        }
    }
    Ok(sessions)
}

/// Sessions started in a git worktree may keep their transcript under another project
/// directory, so every project directory is searched when the expected one has none.
pub(super) fn locate_transcript(
    config_root: &Path,
    file: &SessionFile,
) -> anyhow::Result<Option<PathBuf>> {
    let expected = layout::transcript_path(
        &layout::project_dir(config_root, &file.cwd),
        &file.session_id,
    );
    if expected.is_file() {
        return Ok(Some(expected));
    }
    let projects_dir = layout::projects_dir(config_root);
    let project_dirs = match std::fs::read_dir(&projects_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("listing {}", projects_dir.display()));
        }
    };
    for project_dir in project_dirs {
        let project_dir = project_dir
            .with_context(|| format!("listing {}", projects_dir.display()))?
            .path();
        let candidate = layout::transcript_path(&project_dir, &file.session_id);
        if candidate.is_file() {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}
