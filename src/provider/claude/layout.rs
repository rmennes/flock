//! Where Claude Code keeps session transcripts on disk:
//! `<config root>/projects/<encoded cwd>/<session id>.jsonl`, with subagent transcripts in
//! `<session id>/subagents/agent-<id>.jsonl` next to it.

use std::path::{Path, PathBuf};

const PROJECTS_DIR_NAME: &str = "projects";
const SUBAGENTS_DIR_NAME: &str = "subagents";
const TRANSCRIPT_EXTENSION: &str = "jsonl";
const SUBAGENT_FILE_PREFIX: &str = "agent-";

pub(crate) fn projects_dir(config_root: &Path) -> PathBuf {
    config_root.join(PROJECTS_DIR_NAME)
}

pub(crate) fn project_dir(config_root: &Path, cwd: &Path) -> PathBuf {
    projects_dir(config_root).join(encode_project_dir_name(cwd))
}

pub(crate) fn transcript_path(project_dir: &Path, session_id: &str) -> PathBuf {
    project_dir.join(format!("{session_id}.{TRANSCRIPT_EXTENSION}"))
}

/// Claude Code names a project directory after its cwd with every character other than an
/// ASCII letter or digit replaced by `-`.
pub(crate) fn encode_project_dir_name(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect()
}

pub(crate) fn subagents_dir(session_transcript: &Path) -> PathBuf {
    session_transcript
        .with_extension("")
        .join(SUBAGENTS_DIR_NAME)
}

/// The session id of a main-thread transcript file, or `None` for other files and subagent
/// transcripts.
pub(crate) fn session_id_of_transcript(path: &Path) -> Option<&str> {
    let file_stem = transcript_file_stem(path)?;
    if is_subagent_transcript_name(file_stem) {
        return None;
    }
    Some(file_stem)
}

pub(super) fn subagent_id_of_transcript(path: &Path) -> Option<String> {
    let file_stem = transcript_file_stem(path)?;
    Some(file_stem.strip_prefix(SUBAGENT_FILE_PREFIX)?.to_owned())
}

fn transcript_file_stem(path: &Path) -> Option<&str> {
    if path
        .extension()
        .is_none_or(|extension| extension != TRANSCRIPT_EXTENSION)
    {
        return None;
    }
    path.file_stem()?.to_str()
}

fn is_subagent_transcript_name(file_stem: &str) -> bool {
    file_stem.starts_with(SUBAGENT_FILE_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_dir_name_replaces_every_non_alphanumeric_character() {
        assert_eq!(
            encode_project_dir_name(Path::new("/Users/dev/.config/my_app")),
            "-Users-dev--config-my-app"
        );
    }
}
