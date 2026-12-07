mod attention;
mod config_roots;
mod liveness;
mod locations;
mod session_file;
mod transcript;

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::jump::{LiveProcessTable, ProcessTable};
use crate::model::{EpochMillis, Location, Session};
use crate::provider::Provider;

use attention::assess_attention;
use liveness::{ProcessIdentity, ProcessStartTimes};
use locations::LocationCache;
use session_file::SessionFile;
use transcript::{TranscriptSummary, TranscriptTail};

/// Sessions of Claude Code, read from the session files and transcripts it keeps in its
/// config directories.
pub struct ClaudeProvider {
    home: Option<PathBuf>,
    config_dir_override: Option<PathBuf>,
    transcripts_by_session_id: HashMap<String, TranscriptTail>,
    locations: LocationCache,
}

struct DiscoveredSession {
    config_root: PathBuf,
    file: SessionFile,
}

struct LiveSession {
    discovered: DiscoveredSession,
    process: ProcessIdentity,
}

impl ClaudeProvider {
    pub fn new() -> Self {
        Self::with_locations(
            dirs::home_dir(),
            std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from),
        )
    }

    fn with_locations(home: Option<PathBuf>, config_dir_override: Option<PathBuf>) -> Self {
        Self {
            home,
            config_dir_override,
            transcripts_by_session_id: HashMap::new(),
            locations: LocationCache::default(),
        }
    }

    fn config_roots(&self) -> anyhow::Result<Vec<PathBuf>> {
        config_roots::discover_config_roots(
            self.home.as_deref(),
            self.config_dir_override.as_deref(),
        )
        .context("listing Claude config directories")
    }

    fn summarize_transcript(
        &mut self,
        session: &DiscoveredSession,
    ) -> anyhow::Result<TranscriptSummary> {
        let session_id = &session.file.session_id;
        let tail = match self.transcripts_by_session_id.entry(session_id.clone()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(unknown) => {
                match locate_transcript(&session.config_root, &session.file)? {
                    Some(path) => unknown.insert(TranscriptTail::new(path)),
                    None => return Ok(TranscriptSummary::default()),
                }
            }
        };
        match tail.read_appended() {
            Ok(()) => Ok(tail.summary().clone()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.transcripts_by_session_id.remove(session_id);
                Ok(TranscriptSummary::default())
            }
            Err(error) => {
                Err(error).with_context(|| format!("reading transcript {}", tail.path().display()))
            }
        }
    }

    fn discover_live_sessions(&self) -> anyhow::Result<Vec<LiveSession>> {
        let mut discovered = Vec::new();
        for config_root in self.config_roots()? {
            discovered.extend(read_session_files(&config_root)?);
        }
        if discovered.is_empty() {
            return Ok(Vec::new());
        }
        let start_times = ProcessStartTimes::of_running_processes()?;
        Ok(discovered
            .into_iter()
            .filter_map(|session| {
                let process =
                    start_times.identify(session.file.pid, session.file.proc_start.as_deref())?;
                Some(LiveSession {
                    discovered: session,
                    process,
                })
            })
            .collect())
    }

    /// Failures are recorded on the session, so one unreadable session never hides the others.
    fn read_session(&mut self, live: &LiveSession, processes: &mut impl ProcessTable) -> Session {
        let mut collect_errors = Vec::new();
        let transcript = self
            .summarize_transcript(&live.discovered)
            .unwrap_or_else(|error| {
                collect_errors.push(format!("{error:#}"));
                self.last_known_summary(&live.discovered.file.session_id)
            });
        let location = self
            .locations
            .locate(&live.process, processes)
            .unwrap_or_else(|error| {
                collect_errors.push(format!("locating the window: {error:#}"));
                Location::Unknown
            });
        Session {
            location,
            collect_errors,
            ..build_session(&live.discovered.file, &transcript)
        }
    }

    fn forget_ended_sessions(&mut self, live_sessions: &[LiveSession]) {
        self.transcripts_by_session_id.retain(|session_id, _| {
            live_sessions
                .iter()
                .any(|session| &session.discovered.file.session_id == session_id)
        });
        let live_processes: Vec<&ProcessIdentity> = live_sessions
            .iter()
            .map(|session| &session.process)
            .collect();
        self.locations.retain_only(&live_processes);
    }

    fn last_known_summary(&self, session_id: &str) -> TranscriptSummary {
        self.transcripts_by_session_id
            .get(session_id)
            .map(|tail| tail.summary().clone())
            .unwrap_or_default()
    }
}

impl Default for ClaudeProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl Provider for ClaudeProvider {
    fn name(&self) -> &'static str {
        "claude"
    }

    fn watch_paths(&self) -> anyhow::Result<Vec<PathBuf>> {
        Ok(self
            .config_roots()?
            .into_iter()
            .map(|root| root.join("sessions"))
            .filter(|sessions_dir| sessions_dir.is_dir())
            .collect())
    }

    fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
        let live_sessions = self.discover_live_sessions()?;
        let mut processes = LiveProcessTable::new()?;
        let sessions = live_sessions
            .iter()
            .map(|session| self.read_session(session, &mut processes))
            .collect();
        self.forget_ended_sessions(&live_sessions);
        Ok(sessions)
    }
}

fn read_session_files(config_root: &Path) -> anyhow::Result<Vec<DiscoveredSession>> {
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

/// Finds `<root>/projects/<encoded cwd>/<session id>.jsonl`. Sessions started in a git
/// worktree may keep their transcript under another project directory, so every project
/// directory is searched when the expected one has none.
fn locate_transcript(config_root: &Path, file: &SessionFile) -> anyhow::Result<Option<PathBuf>> {
    let projects_dir = config_root.join("projects");
    let file_name = format!("{}.jsonl", file.session_id);
    let expected = projects_dir
        .join(encode_project_dir_name(&file.cwd))
        .join(&file_name);
    if expected.is_file() {
        return Ok(Some(expected));
    }
    let project_dirs = match std::fs::read_dir(&projects_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("listing {}", projects_dir.display()));
        }
    };
    for project_dir in project_dirs {
        let candidate = project_dir
            .with_context(|| format!("listing {}", projects_dir.display()))?
            .path()
            .join(&file_name);
        if candidate.is_file() {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// Claude Code names a project directory after its cwd with every character other than an
/// ASCII letter or digit replaced by `-`.
fn encode_project_dir_name(cwd: &Path) -> String {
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

fn build_session(file: &SessionFile, transcript: &TranscriptSummary) -> Session {
    let assessment = assess_attention(
        file.status.as_deref(),
        file.waiting_for.as_deref(),
        transcript.activity(),
    );
    Session {
        pid: file.pid,
        session_id: file.session_id.clone(),
        name: session_name(file),
        cwd: file.cwd.clone(),
        git_branch: transcript.git_branch.clone(),
        entrypoint: file.entrypoint.clone().unwrap_or_default(),
        version: file.version.clone().or_else(|| transcript.version.clone()),
        started_at: EpochMillis(file.started_at.unwrap_or_default()),
        status_updated_at: file.status_updated_at.map(EpochMillis),
        attention: assessment.attention,
        attention_source: assessment.source,
        waiting_reason: assessment.waiting_reason,
        current_task: transcript.current_task().map(str::to_owned),
        first_prompt: transcript.first_prompt.clone(),
        last_prompt: transcript.last_prompt.clone(),
        location: Location::Unknown,
        collect_errors: Vec::new(),
        ..Session::default()
    }
}

fn session_name(file: &SessionFile) -> String {
    file.name
        .clone()
        .filter(|name| !name.is_empty())
        .or_else(|| {
            file.cwd
                .file_name()
                .map(|directory| directory.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| file.cwd.display().to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::model::{Attention, AttentionSource};

    struct ConfigRoot {
        home: tempfile::TempDir,
    }

    impl ConfigRoot {
        fn new() -> Self {
            let home = tempfile::tempdir().expect("temp home");
            std::fs::create_dir_all(home.path().join(".claude/sessions")).expect("sessions dir");
            Self { home }
        }

        fn root(&self) -> PathBuf {
            self.home.path().join(".claude")
        }

        fn write_session(&self, file_name: &str, session: serde_json::Value) {
            std::fs::write(
                self.root().join("sessions").join(file_name),
                session.to_string(),
            )
            .expect("write session file");
        }

        fn write_transcript(&self, cwd: &str, session_id: &str, jsonl: &str) {
            let project_dir = self
                .root()
                .join("projects")
                .join(encode_project_dir_name(Path::new(cwd)));
            std::fs::create_dir_all(&project_dir).expect("project dir");
            std::fs::write(project_dir.join(format!("{session_id}.jsonl")), jsonl)
                .expect("write transcript");
        }

        fn provider(&self) -> ClaudeProvider {
            ClaudeProvider::with_locations(Some(self.home.path().to_path_buf()), None)
        }
    }

    fn own_pid() -> u32 {
        std::process::id()
    }

    #[test]
    fn live_waiting_session_is_reported_with_transcript_details() {
        let config = ConfigRoot::new();
        config.write_session(
            "1.json",
            json!({
                "pid": own_pid(), "sessionId": "s-1", "cwd": "/home/dev/projects/webapp",
                "entrypoint": "cli", "status": "waiting", "waitingFor": "permission prompt",
                "statusUpdatedAt": 1_000, "unknownFutureField": true
            }),
        );
        config.write_transcript(
            "/home/dev/projects/webapp",
            "s-1",
            include_str!("../../../tests/fixtures/claude/transcripts/conversation.jsonl"),
        );

        let sessions = config.provider().collect().expect("collect");

        assert_eq!(sessions.len(), 1);
        let session = &sessions[0];
        assert_eq!(session.name, "webapp");
        assert_eq!(session.attention, Attention::NeedsPermission);
        assert_eq!(session.attention_source, AttentionSource::Reported);
        assert_eq!(session.waiting_reason.as_deref(), Some("permission prompt"));
        assert_eq!(session.git_branch.as_deref(), Some("feature/login"));
        assert_eq!(session.current_task.as_deref(), Some("Edit src/login.rs"));
        assert_eq!(session.version.as_deref(), Some("2.1.337"));
        assert_eq!(session.status_updated_at, Some(EpochMillis(1_000)));
    }

    #[test]
    fn session_without_status_is_inferred_from_the_transcript() {
        let config = ConfigRoot::new();
        config.write_session(
            "1.json",
            json!({"pid": own_pid(), "sessionId": "s-legacy", "cwd": "/home/dev/projects/webapp"}),
        );
        config.write_transcript(
            "/home/dev/projects/webapp",
            "s-legacy",
            include_str!("../../../tests/fixtures/claude/transcripts/conversation.jsonl"),
        );

        let sessions = config.provider().collect().expect("collect");

        assert_eq!(sessions[0].attention, Attention::Working);
        assert_eq!(sessions[0].attention_source, AttentionSource::Inferred);
    }

    #[test]
    fn dead_and_reused_pids_and_non_json_files_are_skipped() {
        let config = ConfigRoot::new();
        config.write_session(
            "reused.json",
            json!({
                "pid": own_pid(), "sessionId": "s-reused", "cwd": "/tmp",
                "procStart": "Thu Jan  1 00:00:00 1970"
            }),
        );
        config.write_session(
            "dead.json",
            json!({"pid": 3_999_999, "sessionId": "s-dead", "cwd": "/tmp"}),
        );
        config.write_session("1.abcdef.key", json!({"not": "a session"}));
        config.write_session("torn.json", json!({"pid": own_pid()}));

        let sessions = config.provider().collect().expect("collect");

        assert!(sessions.is_empty(), "{sessions:?}");
    }

    #[test]
    fn unreadable_transcript_marks_only_its_own_session() {
        use std::os::unix::fs::PermissionsExt;

        let config = ConfigRoot::new();
        for session_id in ["s-readable", "s-unreadable"] {
            config.write_session(
                &format!("{session_id}.json"),
                json!({"pid": own_pid(), "sessionId": session_id, "cwd": "/tmp/repo"}),
            );
            config.write_transcript("/tmp/repo", session_id, "");
        }
        let unreadable = config.root().join("projects/-tmp-repo/s-unreadable.jsonl");
        std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o000))
            .expect("make transcript unreadable");

        let mut sessions = config.provider().collect().expect("collect");

        sessions.sort_by(|left, right| left.session_id.cmp(&right.session_id));
        assert_eq!(sessions.len(), 2);
        assert!(sessions[0].collect_errors.is_empty());
        assert_eq!(sessions[1].collect_errors.len(), 1);
        assert!(
            sessions[1].collect_errors[0].contains("reading transcript"),
            "{:?}",
            sessions[1].collect_errors
        );
    }

    #[test]
    fn name_from_the_session_file_wins_over_the_directory() {
        let config = ConfigRoot::new();
        config.write_session(
            "1.json",
            json!({"pid": own_pid(), "sessionId": "s-1", "cwd": "/tmp/repo", "name": "repo-fix"}),
        );

        let sessions = config.provider().collect().expect("collect");

        assert_eq!(sessions[0].name, "repo-fix");
    }

    #[test]
    fn recorded_session_files_map_to_the_expected_attention() {
        let cases = [
            (
                include_str!("../../../tests/fixtures/claude/sessions/waiting_permission.json"),
                Attention::NeedsPermission,
                AttentionSource::Reported,
            ),
            (
                include_str!("../../../tests/fixtures/claude/sessions/waiting_input_sdk.json"),
                Attention::NeedsAnswer,
                AttentionSource::Reported,
            ),
            (
                include_str!("../../../tests/fixtures/claude/sessions/idle_sdk.json"),
                Attention::Idle,
                AttentionSource::Reported,
            ),
            (
                include_str!("../../../tests/fixtures/claude/sessions/busy_cli.json"),
                Attention::Working,
                AttentionSource::Reported,
            ),
            (
                include_str!("../../../tests/fixtures/claude/sessions/legacy_no_status.json"),
                Attention::Idle,
                AttentionSource::Inferred,
            ),
        ];

        for (json, expected_attention, expected_source) in cases {
            let file = SessionFile::parse(json).expect("fixture parses");

            let session = build_session(&file, &TranscriptSummary::default());

            assert_eq!(
                (session.attention, session.attention_source),
                (expected_attention, expected_source),
                "{json}"
            );
        }
    }

    #[test]
    fn project_dir_name_replaces_every_non_alphanumeric_character() {
        assert_eq!(
            encode_project_dir_name(Path::new("/Users/dev/.config/my_app")),
            "-Users-dev--config-my-app"
        );
    }

    #[test]
    fn transcript_in_another_project_dir_is_found_by_session_id() {
        let config = ConfigRoot::new();
        config.write_transcript("/home/dev/projects/main-checkout", "s-wt", "");
        let file = SessionFile::parse(
            r#"{"pid":1,"sessionId":"s-wt","cwd":"/home/dev/projects/main-checkout/.worktrees/a"}"#,
        )
        .expect("session file");

        let located = locate_transcript(&config.root(), &file).expect("locate");

        assert_eq!(
            located,
            Some(
                config
                    .root()
                    .join("projects/-home-dev-projects-main-checkout/s-wt.jsonl")
            )
        );
    }
}
