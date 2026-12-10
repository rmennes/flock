mod attention;
mod auto_compact;
pub(crate) mod capped_text;
pub(crate) mod chat;
pub(crate) mod config_roots;
mod jsonl_follower;
pub(crate) mod liveness;
mod locations;
mod pricing;
mod request_capture;
mod session_file;
mod settings;
mod subagent_meta;
mod subagents;
pub(crate) mod timestamp;
pub(crate) mod transcript;
pub(crate) mod transcript_line;
mod usage;

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::jump::{LiveProcessTable, ProcessTable};
use crate::model::{ContextUsage, EpochMillis, Location, Session};
use crate::pending_request::PendingRequests;
use crate::provider::Provider;

use attention::assess_attention;
use liveness::{ProcessIdentity, ProcessStartTimes};
use locations::LocationCache;
use session_file::SessionFile;
use settings::SessionSettings;
use subagents::SessionSubagents;
use transcript::{TranscriptSummary, TranscriptTail};

pub(crate) use pricing::base_model_id;

/// Sessions of Claude Code, read from the session files and transcripts it keeps in its
/// config directories.
pub(crate) struct ClaudeProvider {
    home: Option<PathBuf>,
    config_dir_override: Option<PathBuf>,
    /// Claude Code runs in other processes, so flock can only see this when the user exports
    /// it to every shell.
    auto_compact_window_override: Option<u64>,
    transcripts_by_session_id: HashMap<String, TranscriptTail>,
    subagents_by_session_id: HashMap<String, SessionSubagents>,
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
    pub(crate) fn new() -> Self {
        Self {
            auto_compact_window_override: std::env::var(auto_compact::WINDOW_ENV_VAR)
                .ok()
                .as_deref()
                .and_then(auto_compact::parse_window_env),
            ..Self::with_locations(
                dirs::home_dir(),
                std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from),
            )
        }
    }

    fn with_locations(home: Option<PathBuf>, config_dir_override: Option<PathBuf>) -> Self {
        Self {
            home,
            config_dir_override,
            auto_compact_window_override: None,
            transcripts_by_session_id: HashMap::new(),
            subagents_by_session_id: HashMap::new(),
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

    /// Reads the subagents of a session whose own transcript was located.
    fn read_subagents(&mut self, session_id: &str) -> anyhow::Result<()> {
        let Some(tail) = self.transcripts_by_session_id.get(session_id) else {
            return Ok(());
        };
        self.subagents_by_session_id
            .entry(session_id.to_owned())
            .or_insert_with(|| SessionSubagents::of_session_transcript(tail.path()))
            .read_appended()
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
        let session_id = &live.discovered.file.session_id;
        let mut collect_errors = Vec::new();
        let transcript = self
            .summarize_transcript(&live.discovered)
            .unwrap_or_else(|error| {
                collect_errors.push(format!("{error:#}"));
                self.last_known_summary(session_id)
            });
        if transcript.skipped_lines() > 0 {
            collect_errors.push(format!(
                "{} transcript lines could not be read",
                transcript.skipped_lines()
            ));
        }
        if let Err(error) = self.read_subagents(session_id) {
            collect_errors.push(format!("{error:#}"));
        }
        let known_subagents = self.subagents_by_session_id.get(session_id);
        let mut usage = transcript.usage().clone();
        if let Some(known_subagents) = known_subagents {
            usage.add(&known_subagents.totals());
        }
        let process_started_at = EpochMillis(live.discovered.file.started_at.unwrap_or_default());
        let subagents = known_subagents
            .map(|known_subagents| known_subagents.subagents(process_started_at))
            .unwrap_or_default();
        let mut pending_candidates = transcript.pending_requests();
        if let Some(known_subagents) = known_subagents {
            pending_candidates.extend(known_subagents.pending_requests(process_started_at));
        }
        collect_errors.extend(usage.unpriced_models().iter().map(|model| {
            format!("no list price known for model {model}, so the cost is not estimated")
        }));
        let settings = recorded_or(
            settings::read_session_settings(
                &live.discovered.config_root,
                &live.discovered.file.cwd,
            ),
            SessionSettings::default(),
            "reading Claude Code settings",
            &mut collect_errors,
        );
        let location = recorded_or(
            self.locations.locate(&live.process, processes),
            Location::Unknown,
            "locating the window",
            &mut collect_errors,
        );
        Session {
            process_start_time: Some(live.process.start_time.clone()),
            tokens: usage.tokens(),
            estimated_cost_usd: usage.estimated_cost_usd(),
            context: context_usage(&transcript, &settings, self.auto_compact_window_override),
            subagents,
            pending_requests: PendingRequests::from_candidates(pending_candidates),
            location,
            collect_errors,
            ..build_session(&live.discovered.file, &transcript)
        }
    }

    fn forget_ended_sessions(&mut self, live_sessions: &[LiveSession]) {
        let is_live = |session_id: &String| {
            live_sessions
                .iter()
                .any(|session| &session.discovered.file.session_id == session_id)
        };
        self.transcripts_by_session_id
            .retain(|session_id, _| is_live(session_id));
        self.subagents_by_session_id
            .retain(|session_id, _| is_live(session_id));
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
        title: transcript.title().map(str::to_owned),
        model: transcript.model.clone(),
        compactions: transcript.compactions,
        pr_url: transcript.pr_url.clone(),
        recent_turn_tokens: transcript.recent_turn_tokens(),
        first_prompt: transcript.first_prompt.clone(),
        last_prompt: transcript.last_prompt.clone(),
        last_answer: transcript.last_answer().map(str::to_owned),
        recent_chat: transcript.recent_chat(),
        location: Location::Unknown,
        collect_errors: Vec::new(),
        ..Session::default()
    }
}

/// A `[1m]` model in the user's settings selects the 1M window even when the transcript's
/// model name does not say so.
fn context_usage(
    transcript: &TranscriptSummary,
    settings: &SessionSettings,
    auto_compact_window_override: Option<u64>,
) -> Option<ContextUsage> {
    let used_tokens = transcript.context_tokens()?;
    let model = transcript.model.as_deref()?;
    let is_extended_context_selected = settings
        .model()
        .is_some_and(pricing::is_extended_context_model);
    let window_tokens =
        pricing::context_window_tokens(model, is_extended_context_selected, used_tokens);
    let configured_compact_tokens = auto_compact_window_override
        .or_else(|| settings.auto_compact_window_tokens(pricing::base_model_id(model)));
    Some(ContextUsage {
        used_tokens,
        window_tokens,
        auto_compact_window: auto_compact::resolve_window(window_tokens, configured_compact_tokens),
    })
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

/// Keeps a failed read from hiding the session: the error goes on the session and `fallback` stands in.
fn recorded_or<T>(
    result: anyhow::Result<T>,
    fallback: T,
    action: &str,
    collect_errors: &mut Vec<String>,
) -> T {
    result.unwrap_or_else(|error| {
        collect_errors.push(format!("{action}: {error:#}"));
        fallback
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::usage::ReplyTokens;
    use super::*;
    use crate::model::{Attention, AttentionSource, AutoCompactWindow, AutoCompactWindowSource};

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

        fn write_subagent_transcript(&self, cwd: &str, session_id: &str, jsonl: &str) {
            let subagents_dir = self
                .root()
                .join("projects")
                .join(encode_project_dir_name(Path::new(cwd)))
                .join(session_id)
                .join("subagents");
            std::fs::create_dir_all(&subagents_dir).expect("subagents dir");
            std::fs::write(subagents_dir.join("agent-a1.jsonl"), jsonl)
                .expect("write subagent transcript");
        }

        fn write_user_settings(&self, settings: serde_json::Value) {
            std::fs::write(self.root().join("settings.json"), settings.to_string())
                .expect("write settings");
        }

        /// A working directory inside the temporary home, so no real project settings apply.
        fn cwd(&self) -> String {
            self.home.path().join("work/repo").display().to_string()
        }

        fn write_live_session(&self, session_id: &str, transcript: &str) {
            self.write_session(
                &format!("{session_id}.json"),
                json!({"pid": own_pid(), "sessionId": session_id, "cwd": self.cwd()}),
            );
            self.write_transcript(&self.cwd(), session_id, transcript);
        }

        fn provider(&self) -> ClaudeProvider {
            ClaudeProvider::with_locations(Some(self.home.path().to_path_buf()), None)
        }
    }

    fn reply_with_usage(id: &str, model: &str, tokens: ReplyTokens) -> String {
        json!({
            "type": "assistant",
            "message": {
                "id": id, "model": model,
                "content": [{"type": "text", "text": "done"}],
                "usage": {
                    "input_tokens": tokens.input,
                    "cache_read_input_tokens": tokens.cache_read,
                    "output_tokens": tokens.output,
                },
            },
        })
        .to_string()
            + "\n"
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
    fn session_totals_include_subagent_tokens_and_cost() {
        let config = ConfigRoot::new();
        let main_reply = reply_with_usage(
            "msg_1",
            "claude-opus-5-5",
            ReplyTokens {
                input: 1_000,
                output: 100,
                ..ReplyTokens::default()
            },
        );
        let subagent_reply = reply_with_usage(
            "msg_9",
            "claude-haiku-5-5",
            ReplyTokens {
                input: 10_000,
                output: 1_000,
                ..ReplyTokens::default()
            },
        );
        config.write_live_session("s-1", &main_reply);
        config.write_subagent_transcript(&config.cwd(), "s-1", &subagent_reply);

        let session = config.provider().collect().expect("collect").remove(0);

        assert_eq!(session.tokens.input, 11_000);
        assert_eq!(session.tokens.output, 1_100);
        let expected_cost = (1_000.0 * 4.0 + 100.0 * 20.0 + 10_000.0 * 0.10 + 1_000.0 * 0.50) / 1e6;
        let cost = session.estimated_cost_usd.expect("all models priced");
        assert!(
            (cost - expected_cost).abs() < 1e-12,
            "{cost} != {expected_cost}"
        );
        assert_eq!(
            session.context.map(|context| context.used_tokens),
            Some(1_000),
            "context counts the main thread only"
        );
    }

    #[test]
    fn session_lists_its_subagents_and_chat_tail() {
        let config = ConfigRoot::new();
        let prompt = json!({"type": "user", "message": {"role": "user", "content": "explore"}});
        config.write_live_session(
            "s-1",
            &(prompt.to_string()
                + "\n"
                + &reply_with_usage(
                    "msg_1",
                    "claude-opus-5-5",
                    ReplyTokens {
                        input: 1,
                        output: 1,
                        ..ReplyTokens::default()
                    },
                )),
        );
        config.write_subagent_transcript(
            &config.cwd(),
            "s-1",
            &reply_with_usage(
                "msg_9",
                "claude-haiku-5-5",
                ReplyTokens {
                    input: 10,
                    output: 1,
                    ..ReplyTokens::default()
                },
            ),
        );
        let meta_path = config
            .root()
            .join("projects")
            .join(encode_project_dir_name(Path::new(&config.cwd())))
            .join("s-1/subagents/agent-a1.meta.json");
        std::fs::write(meta_path, r#"{"agentType":"Explore","finished":true}"#)
            .expect("write meta");

        let session = config.provider().collect().expect("collect").remove(0);

        assert_eq!(session.subagents.len(), 1);
        assert_eq!(session.subagents[0].agent_type, "Explore");
        assert_eq!(session.subagents[0].tokens.total(), 11);
        assert!(!session.subagents[0].is_running);
        let chat_texts: Vec<&str> = session
            .recent_chat
            .iter()
            .map(|entry| entry.text.as_str())
            .collect();
        assert_eq!(chat_texts, ["explore", "done"]);
    }

    #[test]
    fn configured_1m_model_widens_the_context_window() {
        let config = ConfigRoot::new();
        config.write_live_session(
            "s-1",
            &reply_with_usage(
                "msg_1",
                "claude-haiku-4-5-20251001",
                ReplyTokens {
                    input: 10,
                    cache_read: 49_990,
                    output: 5,
                    ..ReplyTokens::default()
                },
            ),
        );
        let standard = config.provider().collect().expect("collect").remove(0);
        config.write_user_settings(json!({"model": "haiku[1m]"}));

        let extended = config.provider().collect().expect("collect").remove(0);

        assert_eq!(
            standard.context.map(|context| context.percent()),
            Some(25.0)
        );
        assert_eq!(extended.context.map(|context| context.percent()), Some(5.0));
    }

    fn auto_compact_window_of(config: &ConfigRoot, model: &str) -> Option<AutoCompactWindow> {
        config.write_live_session(
            "s-1",
            &reply_with_usage(
                "msg_1",
                model,
                ReplyTokens {
                    input: 10,
                    cache_read: 100_000,
                    output: 5,
                    ..ReplyTokens::default()
                },
            ),
        );
        let session = config.provider().collect().expect("collect").remove(0);
        session.context.map(|context| context.auto_compact_window)
    }

    #[test]
    fn auto_compact_window_comes_from_the_models_settings() {
        let config = ConfigRoot::new();
        config.write_user_settings(json!({
            "modelSettings": {"claude-sonnet-5-5": {"autoCompactWindow": 1_000_000}},
        }));

        assert_eq!(
            auto_compact_window_of(&config, "claude-sonnet-5-5-20261001"),
            Some(AutoCompactWindow {
                tokens: 1_000_000,
                source: AutoCompactWindowSource::Configured,
            })
        );
        assert_eq!(
            auto_compact_window_of(&config, "claude-opus-5-5"),
            Some(AutoCompactWindow {
                tokens: 400_000,
                source: AutoCompactWindowSource::EstimatedDefault,
            })
        );
    }

    #[test]
    fn auto_compact_window_from_the_environment_wins_over_settings() {
        let config = ConfigRoot::new();
        config.write_user_settings(json!({"autoCompactWindow": 600_000}));
        config.write_live_session(
            "s-1",
            &reply_with_usage(
                "msg_1",
                "claude-opus-5-5",
                ReplyTokens {
                    input: 10,
                    cache_read: 100_000,
                    output: 5,
                    ..ReplyTokens::default()
                },
            ),
        );
        let mut provider = config.provider();
        provider.auto_compact_window_override = Some(300_000);

        let session = provider.collect().expect("collect").remove(0);

        assert_eq!(
            session
                .context
                .map(|context| context.auto_compact_window.tokens),
            Some(300_000)
        );
    }

    #[test]
    fn unknown_model_leaves_the_cost_unknown_and_is_reported_once() {
        let config = ConfigRoot::new();
        let transcript = [
            reply_with_usage(
                "msg_1",
                "claude-opus-5-5",
                ReplyTokens {
                    input: 10,
                    output: 1,
                    ..ReplyTokens::default()
                },
            ),
            reply_with_usage(
                "msg_2",
                "claude-unreleased",
                ReplyTokens {
                    input: 10,
                    output: 1,
                    ..ReplyTokens::default()
                },
            ),
            reply_with_usage(
                "msg_3",
                "claude-unreleased",
                ReplyTokens {
                    input: 10,
                    output: 1,
                    ..ReplyTokens::default()
                },
            ),
        ]
        .concat();
        config.write_live_session("s-1", &transcript);

        let session = config.provider().collect().expect("collect").remove(0);

        assert_eq!(session.estimated_cost_usd, None);
        assert_eq!(session.tokens.total(), 33);
        assert_eq!(
            session.collect_errors.len(),
            1,
            "{:?}",
            session.collect_errors
        );
        assert!(session.collect_errors[0].contains("claude-unreleased"));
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
    fn unreadable_transcript_lines_are_reported_once_with_a_count() {
        let config = ConfigRoot::new();
        config.write_session(
            "1.json",
            json!({"pid": own_pid(), "sessionId": "s-1", "cwd": "/tmp/repo"}),
        );
        config.write_transcript("/tmp/repo", "s-1", "{broken\n\n{also broken\n");

        let sessions = config.provider().collect().expect("collect");

        assert_eq!(
            sessions[0].collect_errors,
            ["2 transcript lines could not be read"]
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

    fn make_unreadable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;

        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000))
            .expect("make file unreadable");
    }

    fn transcript_path(config: &ConfigRoot, session_id: &str) -> PathBuf {
        config
            .root()
            .join("projects")
            .join(encode_project_dir_name(Path::new(&config.cwd())))
            .join(format!("{session_id}.jsonl"))
    }

    #[test]
    fn watch_paths_lists_the_sessions_directory_of_every_config_root_that_has_one() {
        let config = ConfigRoot::new();
        let override_root = tempfile::tempdir().expect("override root");
        std::fs::create_dir(override_root.path().join("sessions")).expect("sessions dir");
        let provider = ClaudeProvider::with_locations(
            Some(config.home.path().to_path_buf()),
            Some(override_root.path().to_path_buf()),
        );

        let paths = provider.watch_paths().expect("watch paths");

        assert_eq!(
            paths,
            [
                config.root().join("sessions"),
                override_root.path().join("sessions")
            ]
        );
    }

    #[test]
    fn watch_paths_skips_a_config_root_without_a_sessions_directory() {
        let config = ConfigRoot::new();
        let override_root = tempfile::tempdir().expect("override root");
        let provider = ClaudeProvider::with_locations(
            Some(config.home.path().to_path_buf()),
            Some(override_root.path().to_path_buf()),
        );

        let paths = provider.watch_paths().expect("watch paths");

        assert_eq!(paths, [config.root().join("sessions")]);
    }

    #[test]
    fn watch_paths_reports_a_home_directory_that_cannot_be_listed() {
        let missing_home = tempfile::tempdir()
            .expect("temp dir")
            .path()
            .join("no-such-home");
        let provider = ClaudeProvider::with_locations(Some(missing_home), None);

        let error = provider.watch_paths().expect_err("home is missing");

        assert_eq!(error.to_string(), "listing Claude config directories");
    }

    #[test]
    fn sessions_of_the_override_config_directory_are_found_beside_the_home_ones() {
        let config = ConfigRoot::new();
        config.write_live_session("s-home", "");
        let override_root = tempfile::tempdir().expect("override root");
        std::fs::create_dir(override_root.path().join("sessions")).expect("sessions dir");
        std::fs::write(
            override_root.path().join("sessions/s-override.json"),
            json!({"pid": own_pid(), "sessionId": "s-override", "cwd": "/tmp/other"}).to_string(),
        )
        .expect("write session file");
        let mut provider = ClaudeProvider::with_locations(
            Some(config.home.path().to_path_buf()),
            Some(override_root.path().to_path_buf()),
        );

        let mut session_ids: Vec<String> = provider
            .collect()
            .expect("collect")
            .into_iter()
            .map(|session| session.session_id)
            .collect();

        session_ids.sort();
        assert_eq!(session_ids, ["s-home", "s-override"]);
    }

    #[test]
    fn a_sessions_path_that_is_not_a_directory_fails_the_collection() {
        let config = ConfigRoot::new();
        std::fs::remove_dir(config.root().join("sessions")).expect("remove sessions dir");
        std::fs::write(config.root().join("sessions"), "").expect("sessions file");

        let error = config.provider().collect().expect_err("cannot list");

        assert!(format!("{error:#}").contains("listing"), "{error:#}");
    }

    #[test]
    fn a_session_whose_transcript_does_not_exist_is_reported_without_errors() {
        let config = ConfigRoot::new();
        config.write_session(
            "1.json",
            json!({"pid": own_pid(), "sessionId": "s-1", "cwd": config.cwd()}),
        );

        let session = config.provider().collect().expect("collect").remove(0);

        assert!(
            session.collect_errors.is_empty(),
            "{:?}",
            session.collect_errors
        );
        assert_eq!(session.tokens.total(), 0);
        assert_eq!(session.context, None);
    }

    #[test]
    fn a_transcript_deleted_after_it_was_read_resets_the_session_without_an_error() {
        let config = ConfigRoot::new();
        config.write_live_session(
            "s-1",
            &reply_with_usage(
                "msg_1",
                "claude-opus-5-5",
                ReplyTokens {
                    input: 100,
                    output: 10,
                    ..ReplyTokens::default()
                },
            ),
        );
        let mut provider = config.provider();
        assert_eq!(provider.collect().expect("collect")[0].tokens.total(), 110);
        std::fs::remove_file(transcript_path(&config, "s-1")).expect("delete transcript");

        let session = provider.collect().expect("collect").remove(0);

        assert_eq!(session.tokens.total(), 0);
        assert!(
            session.collect_errors.is_empty(),
            "{:?}",
            session.collect_errors
        );
    }

    #[test]
    fn a_transcript_that_becomes_unreadable_keeps_the_last_known_totals_and_reports_why() {
        let config = ConfigRoot::new();
        config.write_live_session(
            "s-1",
            &reply_with_usage(
                "msg_1",
                "claude-opus-5-5",
                ReplyTokens {
                    input: 100,
                    output: 10,
                    ..ReplyTokens::default()
                },
            ),
        );
        let mut provider = config.provider();
        provider.collect().expect("collect");
        make_unreadable(&transcript_path(&config, "s-1"));

        let session = provider.collect().expect("collect").remove(0);

        assert_eq!(session.tokens.total(), 110);
        assert_eq!(
            session.collect_errors.len(),
            1,
            "{:?}",
            session.collect_errors
        );
        assert!(
            session.collect_errors[0].starts_with("reading transcript "),
            "{:?}",
            session.collect_errors
        );
    }

    #[test]
    fn malformed_settings_are_reported_on_the_session_without_hiding_its_transcript() {
        let config = ConfigRoot::new();
        config.write_live_session(
            "s-1",
            &reply_with_usage(
                "msg_1",
                "claude-opus-5-5",
                ReplyTokens {
                    input: 100,
                    output: 10,
                    ..ReplyTokens::default()
                },
            ),
        );
        std::fs::write(config.root().join("settings.json"), "{not json").expect("settings");

        let session = config.provider().collect().expect("collect").remove(0);

        assert_eq!(session.tokens.total(), 110);
        assert_eq!(
            session.collect_errors.len(),
            1,
            "{:?}",
            session.collect_errors
        );
        assert!(
            session.collect_errors[0].starts_with("reading Claude Code settings: "),
            "{:?}",
            session.collect_errors
        );
    }

    #[test]
    fn an_unreadable_subagent_transcript_is_reported_on_its_session() {
        let config = ConfigRoot::new();
        config.write_live_session("s-1", "");
        config.write_subagent_transcript(&config.cwd(), "s-1", "");
        let subagent_transcript = transcript_path(&config, "s-1")
            .with_extension("")
            .join("subagents/agent-a1.jsonl");
        make_unreadable(&subagent_transcript);

        let session = config.provider().collect().expect("collect").remove(0);

        assert_eq!(
            session.collect_errors.len(),
            1,
            "{:?}",
            session.collect_errors
        );
        assert!(
            session.collect_errors[0].starts_with("reading subagent transcript "),
            "{:?}",
            session.collect_errors
        );
    }

    #[test]
    fn subagents_are_not_read_for_a_session_without_a_located_transcript() {
        let config = ConfigRoot::new();
        let mut provider = config.provider();

        provider
            .read_subagents("s-unknown")
            .expect("nothing to read");

        assert!(provider.subagents_by_session_id.is_empty());
    }

    #[test]
    fn state_of_a_session_that_ended_is_forgotten_while_live_ones_keep_theirs() {
        let config = ConfigRoot::new();
        for session_id in ["s-ended", "s-live"] {
            config.write_live_session(session_id, "");
            config.write_subagent_transcript(&config.cwd(), session_id, "");
        }
        let mut provider = config.provider();
        provider.collect().expect("collect");
        assert_eq!(provider.transcripts_by_session_id.len(), 2);
        std::fs::remove_file(config.root().join("sessions/s-ended.json")).expect("end session");

        provider.collect().expect("collect");

        let remaining_transcripts: Vec<&String> =
            provider.transcripts_by_session_id.keys().collect();
        let remaining_subagents: Vec<&String> = provider.subagents_by_session_id.keys().collect();
        assert_eq!(remaining_transcripts, ["s-live"]);
        assert_eq!(remaining_subagents, ["s-live"]);
    }
}
