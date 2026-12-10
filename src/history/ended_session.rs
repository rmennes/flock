use std::path::{Path, PathBuf};

use anyhow::Context;

use super::transcript_ends::TranscriptEnds;
use crate::model::EpochMillis;
use crate::provider::claude::capped_text::CappedText;
use crate::provider::claude::chat::{LAST_ANSWER_MAX_BYTES, REPLY_TEXT_SEPARATOR};
use crate::provider::claude::prompt_text::{single_line_excerpt, typed_text};
use crate::provider::claude::timestamp::parse_utc_timestamp;
use crate::provider::claude::transcript::{answer_texts, preferred_title};
use crate::provider::claude::transcript_line::{BlockKind, LineKind, TranscriptLine, UserContent};

const FIRST_PROMPT_MAX_CHARS: usize = 600;

/// How a session's transcript ends. Guessed from the last entries, never known: the
/// transcript does not say why a session stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Finished,
    Errored,
    Interrupted,
}

impl Ending {
    pub fn label(self) -> &'static str {
        match self {
            Ending::Finished => "finished",
            Ending::Errored => "errored",
            Ending::Interrupted => "interrupted",
        }
    }
}

/// What the history screen shows of one ended session, read from the two ends of its
/// transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndedSession {
    pub title: Option<String>,
    pub first_prompt: Option<String>,
    pub last_answer: Option<String>,
    pub directory: Option<PathBuf>,
    pub branch: Option<String>,
    pub pr_url: Option<String>,
    pub started_at: Option<EpochMillis>,
    pub ended_at: Option<EpochMillis>,
    pub ending: Option<Ending>,
    /// A lower bound: lines read from both ends are counted once at most.
    pub unreadable_lines: usize,
}

impl EndedSession {
    pub fn duration_millis(&self) -> Option<u64> {
        self.ended_at?.0.checked_sub(self.started_at?.0)
    }
}

pub(super) fn read_ended_session(path: &Path) -> anyhow::Result<EndedSession> {
    let ends = TranscriptEnds::read(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(summarize(&ends))
}

fn summarize(ends: &TranscriptEnds) -> EndedSession {
    let mut session = EndedSession::default();
    let head_lines = parse_lines(ends.head_lines());
    let tail_lines = parse_lines(ends.tail_lines());
    session.unreadable_lines = head_lines.unreadable.max(tail_lines.unreadable);
    let (head_lines, tail_lines) = (head_lines.parsed, tail_lines.parsed);
    for line in &head_lines {
        session.observe_head(line);
    }
    for line in &tail_lines {
        session.observe_tail(line);
    }
    session.title = latest_title(&head_lines, &tail_lines);
    session.ending = infer_ending(&tail_lines);
    session
}

/// Among titles of the same kind the latest wins.
fn latest_title(head_lines: &[TranscriptLine], tail_lines: &[TranscriptLine]) -> Option<String> {
    let mut custom_title = None;
    let mut ai_title = None;
    let mut agent_name = None;
    for line in head_lines.iter().chain(tail_lines) {
        custom_title = non_empty(line.custom_title.as_deref()).or(custom_title);
        ai_title = non_empty(line.ai_title.as_deref()).or(ai_title);
        agent_name = non_empty(line.agent_name.as_deref()).or(agent_name);
    }
    preferred_title(custom_title, ai_title, agent_name).map(str::to_owned)
}

fn non_empty(title: Option<&str>) -> Option<&str> {
    title.filter(|title| !title.trim().is_empty())
}

struct ParsedLines<'a> {
    parsed: Vec<TranscriptLine<'a>>,
    unreadable: usize,
}

fn parse_lines(lines: Vec<&[u8]>) -> ParsedLines<'_> {
    let line_count = lines.len();
    let parsed: Vec<TranscriptLine> = lines
        .into_iter()
        .filter_map(TranscriptLine::parse)
        .collect();
    let unreadable = line_count - parsed.len();
    ParsedLines {
        parsed: parsed
            .into_iter()
            .filter(|line| !line.is_sidechain)
            .collect(),
        unreadable,
    }
}

impl EndedSession {
    fn observe_head(&mut self, line: &TranscriptLine) {
        self.observe_metadata(line);
        if self.started_at.is_none() {
            self.started_at = timestamp_of(line);
        }
        if self.first_prompt.is_none() {
            self.first_prompt = typed_prompt(line);
        }
    }

    fn observe_tail(&mut self, line: &TranscriptLine) {
        self.observe_metadata(line);
        if let Some(timestamp) = timestamp_of(line) {
            self.ended_at = Some(timestamp);
        }
        if let Some(answer) = answer_text(line) {
            self.last_answer = Some(answer);
        }
        if let Some(pr_url) = &line.pr_url {
            self.pr_url = Some(pr_url.clone());
        }
    }

    fn observe_metadata(&mut self, line: &TranscriptLine) {
        if let Some(directory) = line.cwd.as_deref().filter(|cwd| !cwd.is_empty()) {
            self.directory = Some(PathBuf::from(directory));
        }
        if let Some(branch) = line
            .git_branch
            .as_deref()
            .filter(|branch| !branch.is_empty())
        {
            self.branch = Some(branch.to_owned());
        }
    }
}

fn timestamp_of(line: &TranscriptLine) -> Option<EpochMillis> {
    parse_utc_timestamp(line.timestamp.as_deref()?)
}

fn typed_prompt(line: &TranscriptLine) -> Option<String> {
    if line.kind != LineKind::User || line.is_meta {
        return None;
    }
    let content = line.user_message()?.content()?;
    let typed = typed_text(&content)?;
    Some(single_line_excerpt(&typed, FIRST_PROMPT_MAX_CHARS))
}

fn answer_text(line: &TranscriptLine) -> Option<String> {
    if line.kind != LineKind::Assistant || line.is_api_error_message {
        return None;
    }
    let message = line.assistant_message()?;
    let blocks = message.blocks();
    let texts = answer_texts(&blocks);
    if texts.is_empty() {
        return None;
    }
    let mut answer = CappedText::new(LAST_ANSWER_MAX_BYTES);
    answer.push_str(&texts.join(REPLY_TEXT_SEPARATOR));
    Some(answer.as_str().to_owned())
}

/// Judges by the last user or assistant entry; everything else in a transcript is
/// bookkeeping that follows a turn.
fn infer_ending(tail_lines: &[TranscriptLine]) -> Option<Ending> {
    let last_entry = tail_lines
        .iter()
        .rev()
        .find(|line| matches!(line.kind, LineKind::User | LineKind::Assistant))?;
    if last_entry.kind == LineKind::Assistant {
        return Some(ending_of_assistant_entry(last_entry));
    }
    if has_failed_tool_result(last_entry) {
        return Some(Ending::Errored);
    }
    Some(Ending::Interrupted)
}

fn ending_of_assistant_entry(line: &TranscriptLine) -> Ending {
    if line.is_api_error_message {
        return Ending::Errored;
    }
    let stop_reason = line
        .assistant_message()
        .and_then(|message| message.stop_reason.map(|reason| reason.into_owned()));
    match stop_reason.as_deref() {
        Some("end_turn" | "stop_sequence") => Ending::Finished,
        _ => Ending::Interrupted,
    }
}

fn has_failed_tool_result(line: &TranscriptLine) -> bool {
    let Some(UserContent::Blocks(blocks)) =
        line.user_message().and_then(|message| message.content())
    else {
        return false;
    };
    blocks
        .iter()
        .any(|block| block.kind == BlockKind::ToolResult && block.is_error)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use serde_json::json;

    use super::*;

    fn summarize_lines(lines: &[serde_json::Value]) -> EndedSession {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("session.jsonl");
        let mut file = std::fs::File::create(&path).expect("transcript");
        for line in lines {
            writeln!(file, "{line}").expect("write line");
        }
        read_ended_session(&path).expect("reads")
    }

    fn user_prompt(text: &str, timestamp: &str) -> serde_json::Value {
        json!({
            "type": "user", "cwd": "/work/webapp", "gitBranch": "main", "timestamp": timestamp,
            "message": {"role": "user", "content": text},
        })
    }

    fn assistant_reply(text: &str, stop_reason: &str, timestamp: &str) -> serde_json::Value {
        json!({
            "type": "assistant", "timestamp": timestamp, "gitBranch": "feat/login",
            "message": {
                "role": "assistant", "model": "claude-test", "stop_reason": stop_reason,
                "content": [{"type": "text", "text": text}],
            },
        })
    }

    #[test]
    fn a_normally_ended_reply_means_finished() {
        let session = summarize_lines(&[
            user_prompt("Add a form", "2026-12-07T10:00:00.000Z"),
            assistant_reply("Done.", "end_turn", "2026-12-07T10:05:00.000Z"),
            json!({"type": "system", "subtype": "turn_duration", "timestamp": "2026-12-07T10:05:01.000Z"}),
        ]);

        assert_eq!(session.ending, Some(Ending::Finished));
    }

    #[test]
    fn a_trailing_tool_call_means_interrupted() {
        let session = summarize_lines(&[
            user_prompt("Add a form", "2026-12-07T10:00:00.000Z"),
            json!({"type": "assistant", "message": {"role": "assistant", "stop_reason": "tool_use",
                "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {}}]}}),
        ]);

        assert_eq!(session.ending, Some(Ending::Interrupted));
    }

    #[test]
    fn a_trailing_prompt_means_interrupted() {
        let session = summarize_lines(&[user_prompt("Add a form", "2026-12-07T10:00:00.000Z")]);

        assert_eq!(session.ending, Some(Ending::Interrupted));
    }

    #[test]
    fn an_api_error_reply_means_errored() {
        let session = summarize_lines(&[
            user_prompt("Add a form", "2026-12-07T10:00:00.000Z"),
            json!({"type": "assistant", "isApiErrorMessage": true, "message": {
                "role": "assistant", "model": "<synthetic>", "stop_reason": "stop_sequence",
                "content": [{"type": "text", "text": "API Error: 529 overloaded"}]}}),
        ]);

        assert_eq!(session.ending, Some(Ending::Errored));
        assert_eq!(session.last_answer, None);
    }

    #[test]
    fn a_trailing_failed_tool_result_means_errored() {
        let session = summarize_lines(&[
            user_prompt("Run it", "2026-12-07T10:00:00.000Z"),
            json!({"type": "user", "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "boom", "is_error": true}]}}),
        ]);

        assert_eq!(session.ending, Some(Ending::Errored));
    }

    #[test]
    fn a_truncated_last_line_is_ignored_in_favour_of_the_entry_before_it() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("session.jsonl");
        let complete = assistant_reply("Done.", "end_turn", "2026-12-07T10:05:00.000Z");
        std::fs::write(
            &path,
            format!("{complete}\n{{\"type\":\"user\",\"message\":{{\"ro"),
        )
        .expect("write");

        let session = read_ended_session(&path).expect("reads");

        assert_eq!(session.ending, Some(Ending::Finished));
    }

    #[test]
    fn unparseable_lines_are_counted_once_even_when_head_and_tail_overlap() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("session.jsonl");
        let prompt = user_prompt("Add a form", "2026-12-07T10:00:00.000Z");
        std::fs::write(&path, format!("{{broken\n{prompt}\n\n[1, 2]\n")).expect("write");

        let session = read_ended_session(&path).expect("reads");

        assert_eq!(session.unreadable_lines, 2);
        assert_eq!(session.first_prompt.as_deref(), Some("Add a form"));
    }

    #[test]
    fn head_and_tail_supply_the_details() {
        let session = summarize_lines(&[
            user_prompt("Add a login form\nto settings", "2026-12-07T10:00:00.000Z"),
            json!({"type": "ai-title", "aiTitle": "Login form"}),
            assistant_reply("Done.", "end_turn", "2026-12-07T10:30:00.000Z"),
            json!({"type": "pr-link", "prUrl": "https://github.com/acme/webapp/pull/7"}),
        ]);

        assert_eq!(
            session.first_prompt.as_deref(),
            Some("Add a login form to settings")
        );
        assert_eq!(session.title.as_deref(), Some("Login form"));
        assert_eq!(session.last_answer.as_deref(), Some("Done."));
        assert_eq!(session.directory, Some(PathBuf::from("/work/webapp")));
        assert_eq!(session.branch.as_deref(), Some("feat/login"));
        assert_eq!(
            session.pr_url.as_deref(),
            Some("https://github.com/acme/webapp/pull/7")
        );
        assert_eq!(session.duration_millis(), Some(30 * 60_000));
    }

    #[test]
    fn a_custom_title_wins_over_an_ai_title() {
        let session = summarize_lines(&[
            json!({"type": "custom-title", "customTitle": "Mine"}),
            json!({"type": "ai-title", "aiTitle": "Generated"}),
        ]);

        assert_eq!(session.title.as_deref(), Some("Mine"));
    }

    #[test]
    fn a_whitespace_only_custom_title_yields_to_the_generated_title() {
        let session = summarize_lines(&[
            json!({"type": "ai-title", "aiTitle": "Generated"}),
            json!({"type": "custom-title", "customTitle": "   "}),
        ]);

        assert_eq!(session.title.as_deref(), Some("Generated"));
    }

    #[test]
    fn an_agent_name_is_the_title_when_nothing_else_is_set() {
        let session = summarize_lines(&[json!({"type": "agent-name", "agentName": "worker"})]);

        assert_eq!(session.title.as_deref(), Some("worker"));
    }

    #[test]
    fn whitespace_only_text_blocks_are_not_part_of_the_last_answer() {
        let reply = json!({
            "type": "assistant",
            "message": {
                "role": "assistant", "stop_reason": "end_turn",
                "content": [
                    {"type": "text", "text": "  \n"},
                    {"type": "text", "text": "Done."},
                ],
            },
        });

        let session = summarize_lines(&[reply]);

        assert_eq!(session.last_answer.as_deref(), Some("Done."));
    }

    #[test]
    fn harness_text_is_not_the_first_prompt() {
        let session = summarize_lines(&[
            user_prompt(
                "<local-command-stdout>ok</local-command-stdout>",
                "2026-12-07T10:00:00.000Z",
            ),
            user_prompt("The real prompt", "2026-12-07T10:00:01.000Z"),
        ]);

        assert_eq!(session.first_prompt.as_deref(), Some("The real prompt"));
    }

    #[test]
    fn a_huge_transcript_is_summarised_from_its_two_ends() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("session.jsonl");
        let mut file = std::fs::File::create(&path).expect("transcript");
        writeln!(
            file,
            "{}",
            user_prompt("First prompt", "2026-12-07T10:00:00.000Z")
        )
        .expect("write");
        let filler = json!({"type": "attachment", "padding": "z".repeat(100_000)});
        for _ in 0..60 {
            writeln!(file, "{filler}").expect("write");
        }
        writeln!(
            file,
            "{}",
            assistant_reply("The end.", "end_turn", "2026-12-07T12:00:00.000Z")
        )
        .expect("write");

        let session = read_ended_session(&path).expect("reads");

        assert_eq!(session.first_prompt.as_deref(), Some("First prompt"));
        assert_eq!(session.last_answer.as_deref(), Some("The end."));
        assert_eq!(session.ending, Some(Ending::Finished));
    }

    #[test]
    fn an_empty_transcript_has_no_details_and_no_ending() {
        let session = summarize_lines(&[]);

        assert_eq!(session, EndedSession::default());
    }

    #[test]
    fn a_stop_sequence_reply_means_finished() {
        let session = summarize_lines(&[
            user_prompt("Add a form", "2026-12-07T10:00:00.000Z"),
            assistant_reply("Done.", "stop_sequence", "2026-12-07T10:05:00.000Z"),
        ]);

        assert_eq!(session.ending, Some(Ending::Finished));
    }

    #[test]
    fn a_reply_cut_off_by_the_token_limit_means_interrupted() {
        let session = summarize_lines(&[
            user_prompt("Add a form", "2026-12-07T10:00:00.000Z"),
            assistant_reply("Half a thou", "max_tokens", "2026-12-07T10:05:00.000Z"),
        ]);

        assert_eq!(session.ending, Some(Ending::Interrupted));
    }

    #[test]
    fn a_reply_without_a_stop_reason_means_interrupted() {
        let session = summarize_lines(&[json!({
            "type": "assistant",
            "message": {"role": "assistant", "content": [{"type": "text", "text": "Hmm"}]},
        })]);

        assert_eq!(session.ending, Some(Ending::Interrupted));
    }

    #[test]
    fn a_trailing_tool_result_that_succeeded_means_interrupted() {
        let session = summarize_lines(&[
            user_prompt("Run it", "2026-12-07T10:00:00.000Z"),
            json!({"type": "user", "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "ok", "is_error": false}]}}),
        ]);

        assert_eq!(session.ending, Some(Ending::Interrupted));
    }

    #[test]
    fn a_failed_tool_result_followed_by_a_normal_reply_means_finished() {
        let session = summarize_lines(&[
            json!({"type": "user", "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "boom", "is_error": true}]}}),
            assistant_reply("Recovered.", "end_turn", "2026-12-07T10:05:00.000Z"),
        ]);

        assert_eq!(session.ending, Some(Ending::Finished));
    }

    #[test]
    fn bookkeeping_after_the_last_turn_does_not_decide_the_ending() {
        let session = summarize_lines(&[
            user_prompt("Add a form", "2026-12-07T10:00:00.000Z"),
            json!({"type": "ai-title", "aiTitle": "Form"}),
            json!({"type": "attachment"}),
        ]);

        assert_eq!(session.ending, Some(Ending::Interrupted));
    }

    #[test]
    fn a_transcript_without_any_turn_has_no_ending() {
        let session = summarize_lines(&[json!({"type": "ai-title", "aiTitle": "Form"})]);

        assert_eq!(session.ending, None);
    }

    #[test]
    fn sidechain_entries_do_not_decide_the_ending() {
        let mut subagent_reply =
            assistant_reply("Sub done.", "end_turn", "2026-12-07T10:06:00.000Z");
        subagent_reply["isSidechain"] = json!(true);
        let session = summarize_lines(&[
            user_prompt("Add a form", "2026-12-07T10:00:00.000Z"),
            subagent_reply,
        ]);

        assert_eq!(session.ending, Some(Ending::Interrupted));
        assert_eq!(session.last_answer, None);
    }

    #[test]
    fn unparseable_lines_in_the_middle_are_skipped() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("session.jsonl");
        let reply = assistant_reply("Done.", "end_turn", "2026-12-07T10:05:00.000Z");
        std::fs::write(&path, format!("not json\n{reply}\n[1,2]\n")).expect("write");

        let session = read_ended_session(&path).expect("reads");

        assert_eq!(session.ending, Some(Ending::Finished));
        assert_eq!(session.last_answer.as_deref(), Some("Done."));
    }

    #[test]
    fn the_latest_title_of_the_same_kind_wins() {
        let session = summarize_lines(&[
            json!({"type": "ai-title", "aiTitle": "First"}),
            json!({"type": "ai-title", "aiTitle": "Second"}),
        ]);

        assert_eq!(session.title.as_deref(), Some("Second"));
    }

    #[test]
    fn a_meta_prompt_is_not_the_first_prompt() {
        let mut meta_prompt = user_prompt("Caveat: injected", "2026-12-07T10:00:00.000Z");
        meta_prompt["isMeta"] = json!(true);
        let session = summarize_lines(&[
            meta_prompt,
            user_prompt("The real prompt", "2026-12-07T10:00:01.000Z"),
        ]);

        assert_eq!(session.first_prompt.as_deref(), Some("The real prompt"));
    }

    #[test]
    fn a_missing_transcript_is_an_error_naming_the_path() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("gone.jsonl");

        let error = read_ended_session(&path).expect_err("transcript is missing");

        assert!(format!("{error:#}").contains("gone.jsonl"));
    }

    #[test]
    fn a_trailing_error_flag_on_something_other_than_a_tool_result_is_not_an_error_ending() {
        let session = summarize_lines(&[
            user_prompt("Run it", "2026-12-07T10:00:00.000Z"),
            json!({"type": "user", "message": {"role": "user", "content": [
                {"type": "text", "text": "hello", "is_error": true}]}}),
        ]);

        assert_eq!(session.ending, Some(Ending::Interrupted));
    }
}
