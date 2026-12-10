use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::fs_util::{read_dir_if_present, read_to_string_if_present};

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
    let Some(entries) = read_dir_if_present(&sessions_dir)? else {
        return Ok(Vec::new());
    };
    let mut sessions = Vec::new();
    for entry in entries {
        let path = entry
            .with_context(|| format!("listing {}", sessions_dir.display()))?
            .path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let Some(json) = read_to_string_if_present(&path)? else {
            continue;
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
    let Some(project_dirs) = read_dir_if_present(&projects_dir)? else {
        return Ok(None);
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
