use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::fs_util::{read_dir_if_present, read_to_string_if_present};
use crate::provider::liveness::ProcessIdentity;

use super::layout;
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn session_json(session_id: &str, cwd: &Path) -> String {
        format!(
            r#"{{"pid":7,"sessionId":"{session_id}","cwd":"{}"}}"#,
            cwd.display()
        )
    }

    fn write_session_file(config_root: &Path, file_name: &str, contents: &str) {
        let sessions_dir = config_root.join("sessions");
        fs::create_dir_all(&sessions_dir).expect("create sessions dir");
        fs::write(sessions_dir.join(file_name), contents).expect("write session file");
    }

    #[test]
    fn read_session_files_without_a_sessions_directory_finds_nothing() {
        let config_root = tempfile::tempdir().expect("tempdir");

        let sessions = read_session_files(config_root.path()).expect("absent directory is fine");

        assert!(sessions.is_empty());
    }

    #[test]
    fn read_session_files_skips_files_that_are_not_json() {
        let config_root = tempfile::tempdir().expect("tempdir");
        write_session_file(
            config_root.path(),
            "notes.txt",
            &session_json("a", Path::new("/tmp")),
        );

        let sessions = read_session_files(config_root.path()).expect("readable");

        assert!(sessions.is_empty());
    }

    #[test]
    fn read_session_files_skips_a_file_caught_mid_write() {
        let config_root = tempfile::tempdir().expect("tempdir");
        write_session_file(config_root.path(), "half.json", r#"{"pid":7,"sess"#);
        write_session_file(
            config_root.path(),
            "whole.json",
            &session_json("whole", Path::new("/tmp")),
        );

        let sessions = read_session_files(config_root.path()).expect("readable");

        let ids: Vec<_> = sessions
            .iter()
            .map(|session| session.file.session_id.as_str())
            .collect();
        assert_eq!(ids, ["whole"]);
    }

    fn session_file(session_id: &str, cwd: &Path) -> SessionFile {
        SessionFile::parse(&session_json(session_id, cwd)).expect("valid session file")
    }

    #[test]
    fn locate_transcript_prefers_the_project_directory_of_the_cwd() {
        let config_root = tempfile::tempdir().expect("tempdir");
        let file = session_file("abc", Path::new("/work/app"));
        let expected =
            layout::transcript_path(&layout::project_dir(config_root.path(), &file.cwd), "abc");
        fs::create_dir_all(expected.parent().expect("parent")).expect("create project dir");
        fs::write(&expected, "").expect("write transcript");
        for decoy in ["-a", "-b", "-c", "-d", "-e"] {
            let decoy_dir = layout::projects_dir(config_root.path()).join(decoy);
            fs::create_dir_all(&decoy_dir).expect("create decoy dir");
            fs::write(layout::transcript_path(&decoy_dir, "abc"), "").expect("write decoy");
        }

        let found = locate_transcript(config_root.path(), &file).expect("searchable");

        assert_eq!(found, Some(expected));
    }

    #[test]
    fn locate_transcript_searches_other_project_directories_for_a_worktree_session() {
        let config_root = tempfile::tempdir().expect("tempdir");
        let file = session_file("abc", Path::new("/work/app-worktree"));
        let elsewhere = layout::projects_dir(config_root.path()).join("-work-app");
        fs::create_dir_all(&elsewhere).expect("create project dir");
        let transcript = layout::transcript_path(&elsewhere, "abc");
        fs::write(&transcript, "").expect("write transcript");

        let found = locate_transcript(config_root.path(), &file).expect("searchable");

        assert_eq!(found, Some(transcript));
    }

    #[test]
    fn locate_transcript_is_none_when_no_project_directory_has_it() {
        let config_root = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(layout::projects_dir(config_root.path()).join("-other"))
            .expect("create project dir");
        let file = session_file("abc", Path::new("/work/app"));

        let found = locate_transcript(config_root.path(), &file).expect("searchable");

        assert_eq!(found, None);
    }

    #[test]
    fn locate_transcript_without_a_projects_directory_is_none() {
        let config_root = tempfile::tempdir().expect("tempdir");
        let file = session_file("abc", Path::new("/work/app"));

        let found = locate_transcript(config_root.path(), &file).expect("absent is fine");

        assert_eq!(found, None);
    }
}
