use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;

use crate::model::EpochMillis;

const SECONDS_PER_DAY: u64 = 86_400;
const TRANSCRIPT_EXTENSION: &str = "jsonl";
const SUBAGENT_FILE_PREFIX: &str = "agent-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryWindow {
    pub days: u64,
    pub limit: usize,
}

impl Default for HistoryWindow {
    fn default() -> Self {
        Self {
            days: 7,
            limit: 100,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptFile {
    pub path: PathBuf,
    pub session_id: String,
    pub modified_at: EpochMillis,
}

/// The newest transcripts under `<config root>/projects/*/` inside the window, newest first.
/// Only directory entries and their metadata are read, never file contents. Subagent
/// transcripts and the sessions in `live_session_ids` are left out.
pub(crate) fn list_recent_transcripts(
    config_roots: &[PathBuf],
    window: HistoryWindow,
    now: SystemTime,
    live_session_ids: &HashSet<String>,
) -> anyhow::Result<Vec<TranscriptFile>> {
    let oldest_allowed = now
        .checked_sub(Duration::from_secs(
            window.days.saturating_mul(SECONDS_PER_DAY),
        ))
        .unwrap_or(UNIX_EPOCH);
    let mut transcripts = Vec::new();
    for config_root in config_roots {
        collect_project_transcripts(
            &config_root.join("projects"),
            oldest_allowed,
            live_session_ids,
            &mut transcripts,
        )?;
    }
    transcripts.sort_by_key(|transcript| std::cmp::Reverse(transcript.modified_at));
    let mut seen_session_ids = HashSet::new();
    transcripts.retain(|transcript| seen_session_ids.insert(transcript.session_id.clone()));
    transcripts.truncate(window.limit);
    Ok(transcripts)
}

fn collect_project_transcripts(
    projects_dir: &Path,
    oldest_allowed: SystemTime,
    live_session_ids: &HashSet<String>,
    transcripts: &mut Vec<TranscriptFile>,
) -> anyhow::Result<()> {
    let Some(project_dirs) = read_dir_if_present(projects_dir)? else {
        return Ok(());
    };
    for project_dir in project_dirs {
        let project_dir =
            project_dir.with_context(|| format!("listing {}", projects_dir.display()))?;
        let Some(entries) = read_dir_if_present(&project_dir.path())? else {
            continue;
        };
        for entry in entries {
            let entry =
                entry.with_context(|| format!("listing {}", project_dir.path().display()))?;
            if let Some(transcript) = recent_transcript(&entry, oldest_allowed)?
                && !live_session_ids.contains(&transcript.session_id)
            {
                transcripts.push(transcript);
            }
        }
    }
    Ok(())
}

fn read_dir_if_present(directory: &Path) -> anyhow::Result<Option<std::fs::ReadDir>> {
    match std::fs::read_dir(directory) {
        Ok(entries) => Ok(Some(entries)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => Ok(None),
        Err(error) => Err(error).with_context(|| format!("listing {}", directory.display())),
    }
}

fn recent_transcript(
    entry: &std::fs::DirEntry,
    oldest_allowed: SystemTime,
) -> anyhow::Result<Option<TranscriptFile>> {
    let path = entry.path();
    if path
        .extension()
        .is_none_or(|extension| extension != TRANSCRIPT_EXTENSION)
    {
        return Ok(None);
    }
    let Some(session_id) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return Ok(None);
    };
    if session_id.starts_with(SUBAGENT_FILE_PREFIX) {
        return Ok(None);
    }
    let metadata = entry
        .metadata()
        .with_context(|| format!("reading metadata of {}", path.display()))?;
    let modified = metadata
        .modified()
        .with_context(|| format!("reading modification time of {}", path.display()))?;
    if !metadata.is_file() || modified < oldest_allowed {
        return Ok(None);
    }
    Ok(Some(TranscriptFile {
        session_id: session_id.to_owned(),
        modified_at: epoch_millis(modified),
        path,
    }))
}

fn epoch_millis(time: SystemTime) -> EpochMillis {
    let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    EpochMillis(u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File, FileTimes};

    use super::*;

    const NOW_SECONDS: u64 = 1_800_000_000;

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(NOW_SECONDS)
    }

    fn write_transcript(root: &Path, project: &str, name: &str, days_old: u64) -> PathBuf {
        let directory = root.join("projects").join(project);
        fs::create_dir_all(&directory).expect("project dir");
        let path = directory.join(name);
        let file = File::create(&path).expect("transcript");
        let modified = now() - Duration::from_secs(days_old * SECONDS_PER_DAY);
        file.set_times(FileTimes::new().set_modified(modified))
            .expect("set modification time");
        path
    }

    fn list(root: &Path, window: HistoryWindow, live: &[&str]) -> Vec<String> {
        let live_session_ids = live.iter().map(|id| (*id).to_owned()).collect();
        list_recent_transcripts(&[root.to_path_buf()], window, now(), &live_session_ids)
            .expect("lists")
            .into_iter()
            .map(|transcript| transcript.session_id)
            .collect()
    }

    #[test]
    fn transcripts_are_listed_newest_first() {
        let root = tempfile::tempdir().expect("temp root");
        write_transcript(root.path(), "-a", "older.jsonl", 3);
        write_transcript(root.path(), "-b", "newer.jsonl", 1);

        assert_eq!(
            list(root.path(), HistoryWindow::default(), &[]),
            ["newer", "older"]
        );
    }

    #[test]
    fn transcripts_older_than_the_window_are_left_out() {
        let root = tempfile::tempdir().expect("temp root");
        write_transcript(root.path(), "-a", "recent.jsonl", 6);
        write_transcript(root.path(), "-a", "stale.jsonl", 8);

        assert_eq!(list(root.path(), HistoryWindow::default(), &[]), ["recent"]);
    }

    #[test]
    fn the_limit_keeps_only_the_newest_transcripts() {
        let root = tempfile::tempdir().expect("temp root");
        for (name, days_old) in [("a", 1), ("b", 2), ("c", 3)] {
            write_transcript(root.path(), "-p", &format!("{name}.jsonl"), days_old);
        }
        let window = HistoryWindow { days: 7, limit: 2 };

        assert_eq!(list(root.path(), window, &[]), ["a", "b"]);
    }

    #[test]
    fn live_sessions_are_left_out() {
        let root = tempfile::tempdir().expect("temp root");
        write_transcript(root.path(), "-a", "running.jsonl", 0);
        write_transcript(root.path(), "-a", "ended.jsonl", 1);

        assert_eq!(
            list(root.path(), HistoryWindow::default(), &["running"]),
            ["ended"]
        );
    }

    #[test]
    fn subagent_transcripts_and_other_files_are_left_out() {
        let root = tempfile::tempdir().expect("temp root");
        write_transcript(root.path(), "-a", "agent-1234.jsonl", 0);
        write_transcript(root.path(), "-a", "notes.txt", 0);
        write_transcript(root.path(), "-a", "session.jsonl", 0);
        let nested = root.path().join("projects/-a/session/subagents");
        fs::create_dir_all(&nested).expect("nested dir");
        File::create(nested.join("agent-abc.jsonl")).expect("nested transcript");

        assert_eq!(
            list(root.path(), HistoryWindow::default(), &[]),
            ["session"]
        );
    }

    #[test]
    fn a_config_root_without_projects_lists_nothing() {
        let root = tempfile::tempdir().expect("temp root");

        assert!(list(root.path(), HistoryWindow::default(), &[]).is_empty());
    }

    #[test]
    fn a_session_present_in_two_config_roots_is_listed_once() {
        let first = tempfile::tempdir().expect("first root");
        let second = tempfile::tempdir().expect("second root");
        write_transcript(first.path(), "-a", "shared.jsonl", 2);
        write_transcript(second.path(), "-a", "shared.jsonl", 1);

        let listed = list_recent_transcripts(
            &[first.path().to_path_buf(), second.path().to_path_buf()],
            HistoryWindow::default(),
            now(),
            &HashSet::new(),
        )
        .expect("lists");

        assert_eq!(listed.len(), 1);
    }

    #[test]
    fn a_transcript_modified_exactly_at_the_window_edge_is_kept() {
        let root = tempfile::tempdir().expect("temp root");
        write_transcript(root.path(), "-a", "edge.jsonl", 7);

        assert_eq!(list(root.path(), HistoryWindow::default(), &[]), ["edge"]);
    }

    #[test]
    fn a_directory_named_like_a_transcript_is_left_out() {
        let root = tempfile::tempdir().expect("temp root");
        let folder = root.path().join("projects/-a/folder.jsonl");
        fs::create_dir_all(&folder).expect("directory");
        File::open(&folder)
            .expect("open directory")
            .set_times(FileTimes::new().set_modified(now()))
            .expect("set modification time");
        write_transcript(root.path(), "-a", "session.jsonl", 0);

        assert_eq!(
            list(root.path(), HistoryWindow::default(), &[]),
            ["session"]
        );
    }

    #[test]
    fn a_stray_file_among_the_project_directories_is_left_out() {
        let root = tempfile::tempdir().expect("temp root");
        write_transcript(root.path(), "-a", "session.jsonl", 0);
        File::create(root.path().join("projects/stray.jsonl")).expect("stray file");

        assert_eq!(
            list(root.path(), HistoryWindow::default(), &[]),
            ["session"]
        );
    }

    #[test]
    fn a_session_in_two_config_roots_is_listed_from_the_newer_copy() {
        let first = tempfile::tempdir().expect("first root");
        let second = tempfile::tempdir().expect("second root");
        write_transcript(first.path(), "-a", "shared.jsonl", 1);
        let newer_path = write_transcript(second.path(), "-a", "shared.jsonl", 0);

        let listed = list_recent_transcripts(
            &[first.path().to_path_buf(), second.path().to_path_buf()],
            HistoryWindow::default(),
            now(),
            &HashSet::new(),
        )
        .expect("lists");

        assert_eq!(listed[0].path, newer_path);
    }

    #[test]
    fn transcripts_from_every_project_and_config_root_are_collected() {
        let first = tempfile::tempdir().expect("first root");
        let second = tempfile::tempdir().expect("second root");
        write_transcript(first.path(), "-a", "one.jsonl", 1);
        write_transcript(first.path(), "-b", "two.jsonl", 2);
        write_transcript(second.path(), "-a", "three.jsonl", 3);

        let listed = list_recent_transcripts(
            &[first.path().to_path_buf(), second.path().to_path_buf()],
            HistoryWindow::default(),
            now(),
            &HashSet::new(),
        )
        .expect("lists");

        let session_ids: Vec<&str> = listed.iter().map(|file| file.session_id.as_str()).collect();
        assert_eq!(session_ids, ["one", "two", "three"]);
    }

    #[test]
    fn the_modification_time_is_reported_in_epoch_milliseconds() {
        let root = tempfile::tempdir().expect("temp root");
        write_transcript(root.path(), "-a", "session.jsonl", 1);

        let listed = list_recent_transcripts(
            &[root.path().to_path_buf()],
            HistoryWindow::default(),
            now(),
            &HashSet::new(),
        )
        .expect("lists");

        assert_eq!(
            listed[0].modified_at,
            EpochMillis((NOW_SECONDS - SECONDS_PER_DAY) * 1000)
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_projects_directory_is_an_error_naming_it() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().expect("temp root");
        let projects = root.path().join("projects");
        fs::create_dir_all(&projects).expect("projects dir");
        fs::set_permissions(&projects, fs::Permissions::from_mode(0o000)).expect("set mode");

        let result = list_recent_transcripts(
            &[root.path().to_path_buf()],
            HistoryWindow::default(),
            now(),
            &HashSet::new(),
        );

        fs::set_permissions(&projects, fs::Permissions::from_mode(0o755)).expect("restore mode");
        let error = result.expect_err("listing fails");
        assert!(format!("{error:#}").contains("projects"));
    }
}
