use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};

use crate::model::ChatLog;
use crate::pending_request::{PendingRequest, RequestOrigin};

use super::attention::TranscriptActivity;
use super::background_tasks::BackgroundTasks;
use super::chat::ChatTail;
use super::jsonl_follower::{JsonlFollower, LineSink};
use super::last_answer::LastAnswer;
use super::pending_tool_calls::PendingToolCalls;
use super::plan_file::looks_like_plan_file;
use super::prompt_text::{single_line_excerpt, typed_text};
use super::request_capture::{ToolCall, capture_request};
use super::tool_description::describe_tool_call;
use super::transcript_line::{
    AssistantBlock, AssistantMessage, BlockKind, LineKind, TranscriptLine, UserBlock, UserContent,
    is_same_reply,
};
use super::usage::{UsageLedger, UsageTotals};

const PROMPT_MAX_CHARS: usize = 200;
const RECENT_TURNS_KEPT: usize = 40;
const COMPACT_BOUNDARY_SUBTYPE: &str = "compact_boundary";

/// What lek needs from a session transcript, kept current as lines are appended.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct TranscriptSummary {
    pub git_branch: Option<String>,
    pub version: Option<String>,
    pub first_prompt: Option<String>,
    pub last_prompt: Option<String>,
    /// The model of the latest main-thread reply.
    pub model: Option<String>,
    pub compactions: u32,
    pub pr_url: Option<String>,
    titles: SessionTitles,
    usage: UsageLedger,
    context_tokens: Option<u64>,
    recent_turn_tokens: VecDeque<u64>,
    current_reply_id: Option<String>,
    last_answer: LastAnswer,
    pub(super) chat: ChatTail,
    pending_tools: PendingToolCalls,
    plan_file_path: Option<String>,
    background_tasks: BackgroundTasks,
    is_awaiting_reply: bool,
    has_failed_turn: bool,
    skipped_lines: usize,
}

#[derive(Debug, Default, Clone, PartialEq)]
struct SessionTitles {
    custom: Option<String>,
    generated: Option<String>,
    agent_name: Option<String>,
}

impl TranscriptSummary {
    /// The most recent tool call that has no result yet, e.g. `Edit src/main.rs`.
    pub(crate) fn current_task(&self) -> Option<&str> {
        self.pending_tools.latest_description()
    }

    /// Main-thread tool calls with no result yet that a prompt can be waiting on.
    pub(crate) fn pending_requests(&self) -> Vec<PendingRequest> {
        self.pending_tools.requests(&RequestOrigin::MainThread)
    }

    /// The plan file most recently named by a plan-mode attachment or written by a tool.
    pub(crate) fn plan_file_path(&self) -> Option<&str> {
        self.plan_file_path.as_deref()
    }

    /// Whether a background command or async agent has started and not yet reported back.
    pub(crate) fn has_background_work(&self) -> bool {
        self.background_tasks.has_open()
    }

    pub(crate) fn activity(&self) -> TranscriptActivity {
        if self.has_failed_turn {
            return TranscriptActivity::TurnFailed;
        }
        if !self.pending_tools.is_empty() {
            return TranscriptActivity::ToolPending;
        }
        if self.is_awaiting_reply {
            return TranscriptActivity::AwaitingReply;
        }
        if self.has_background_work() {
            return TranscriptActivity::BackgroundWork;
        }
        TranscriptActivity::Quiet
    }

    /// A title the user set wins over the generated one, which wins over the agent's name.
    pub(crate) fn title(&self) -> Option<&str> {
        preferred_title(
            self.titles.custom.as_deref(),
            self.titles.generated.as_deref(),
            self.titles.agent_name.as_deref(),
        )
    }

    /// Lines that were not blank but could not be parsed as a transcript entry.
    pub(crate) fn skipped_lines(&self) -> usize {
        self.skipped_lines
    }

    /// Main-thread usage only; subagent transcripts are separate files.
    pub(crate) fn usage(&self) -> &UsageTotals {
        self.usage.totals()
    }

    /// How many tokens the model read for the latest main-thread reply, or the size the
    /// context was compacted to since.
    pub(crate) fn context_tokens(&self) -> Option<u64> {
        self.context_tokens
    }

    /// Total tokens of each recent main-thread reply, oldest first.
    pub(crate) fn recent_turn_tokens(&self) -> Vec<u64> {
        self.recent_turn_tokens.iter().copied().collect()
    }

    /// The text of the latest main-thread reply that had any, truncated to a few KB.
    pub(crate) fn last_answer(&self) -> Option<&str> {
        self.last_answer.text()
    }

    /// The tail of the main-thread conversation, oldest first.
    pub(crate) fn recent_chat(&self) -> ChatLog {
        self.chat.log()
    }

    fn apply(&mut self, line: TranscriptLine) {
        if line.is_sidechain {
            return;
        }
        if let Some(version) = line.version.as_deref() {
            replace_if_changed(&mut self.version, version);
        }
        match line.kind {
            LineKind::User => self.apply_user_line(&line),
            LineKind::QueueOperation if line.operation.as_deref() == Some("enqueue") => {
                self.apply_queued_message(&line)
            }
            LineKind::Assistant => self.apply_assistant_line(&line),
            LineKind::System if line.subtype.as_deref() == Some(COMPACT_BOUNDARY_SUBTYPE) => {
                self.apply_compaction(&line)
            }
            LineKind::Attachment => {
                if let Some(path) = line.plan_file_path() {
                    self.plan_file_path = Some(path);
                }
            }
            LineKind::CustomTitle => self.titles.custom = non_empty(line.custom_title),
            LineKind::AiTitle => self.titles.generated = non_empty(line.ai_title),
            LineKind::AgentName => self.titles.agent_name = non_empty(line.agent_name),
            LineKind::PrLink => {
                if let Some(pr_url) = non_empty(line.pr_url) {
                    self.pr_url = Some(pr_url);
                }
            }
            _ => {}
        }
    }

    fn apply_user_line(&mut self, line: &TranscriptLine) {
        if let Some(branch) = line
            .git_branch
            .as_deref()
            .filter(|branch| !branch.is_empty())
        {
            replace_if_changed(&mut self.git_branch, branch);
        }
        if let Some(task_id) = line.started_background_task_id() {
            self.background_tasks.started(task_id);
        }
        let Some(content) = line.user_message().and_then(|message| message.content()) else {
            return;
        };
        if let UserContent::Blocks(blocks) = &content {
            for answered_id in tool_result_ids(blocks) {
                self.pending_tools.answer(answered_id);
            }
        }
        if line.is_meta {
            return;
        }
        let Some(typed_text) = typed_text(&content) else {
            return;
        };
        let prompt = single_line_excerpt(&typed_text, PROMPT_MAX_CHARS);
        self.chat.add_prompt(&typed_text);
        self.first_prompt.get_or_insert_with(|| prompt.clone());
        self.last_prompt = Some(prompt);
        self.pending_tools.clear();
        self.is_awaiting_reply = true;
        self.has_failed_turn = false;
    }

    fn apply_queued_message(&mut self, line: &TranscriptLine) {
        let Some(text) = line.queued_text() else {
            return;
        };
        self.background_tasks.finished(&text);
    }

    fn apply_assistant_line(&mut self, line: &TranscriptLine) {
        self.is_awaiting_reply = false;
        self.has_failed_turn = line.is_api_error_message;
        let Some(message) = line
            .assistant_message()
            .filter(|message| !message.is_synthetic())
        else {
            return;
        };
        let reply_id = message.id.as_deref();
        let is_same_reply = is_same_reply(self.current_reply_id.as_deref(), reply_id);
        if let Some(model) = message.model.as_deref() {
            replace_if_changed(&mut self.model, model);
        }
        if let Some(tokens) = message.tokens() {
            self.usage
                .record(reply_id, self.model.as_deref().unwrap_or_default(), tokens);
            self.context_tokens = Some(tokens.prompt());
            self.record_turn_tokens(is_same_reply, tokens.total());
        }
        if !is_same_reply {
            self.current_reply_id = reply_id.map(str::to_owned);
        }
        self.apply_reply_content(&message, line.cwd.as_deref());
    }

    fn record_turn_tokens(&mut self, is_same_reply: bool, total_tokens: u64) {
        if is_same_reply {
            self.recent_turn_tokens.pop_back();
        }
        self.recent_turn_tokens.push_back(total_tokens);
        if self.recent_turn_tokens.len() > RECENT_TURNS_KEPT {
            self.recent_turn_tokens.pop_front();
        }
    }

    fn apply_reply_content(&mut self, message: &AssistantMessage, cwd: Option<&str>) {
        let reply_id = message.id.as_deref();
        let blocks = message.blocks();
        let answer_texts = answer_texts(&blocks);
        if !answer_texts.is_empty() {
            self.last_answer.add_reply_text(reply_id, &answer_texts);
        }
        for block in &blocks {
            match block.kind {
                BlockKind::Text => {
                    if let Some(text) = block.text.as_deref().map(str::trim)
                        && !text.is_empty()
                    {
                        self.chat.add_reply_text(reply_id, text);
                    }
                }
                BlockKind::ToolUse => self.apply_tool_call(block, cwd),
                _ => {}
            }
        }
    }

    fn apply_tool_call(&mut self, block: &AssistantBlock, cwd: Option<&str>) {
        let Some(tool_name) = block.name.as_deref() else {
            return;
        };
        let description = describe_tool_call(tool_name, block);
        self.chat.add_tool_call(&description.full);
        self.remember_plan_file_written_by(tool_name, block);
        if let Some(id) = block.id.as_deref() {
            let request = capture_request(&ToolCall {
                id,
                name: tool_name,
                input_json: block.input_json(),
                cwd,
            });
            self.pending_tools
                .record_call(request, Some(description.short));
        }
    }

    fn remember_plan_file_written_by(&mut self, tool_name: &str, block: &AssistantBlock) {
        if !matches!(tool_name, "Write" | "Edit" | "MultiEdit") {
            return;
        }
        if let Some((_, path)) = block.first_string_input(&["file_path"])
            && looks_like_plan_file(&path)
        {
            self.plan_file_path = Some(path);
        }
    }

    /// Context shrinks at a compaction; the next reply's usage reports the exact size.
    fn apply_compaction(&mut self, line: &TranscriptLine) {
        self.compactions += 1;
        if let Some(post_tokens) = line
            .compact_metadata
            .as_ref()
            .and_then(|metadata| metadata.post_tokens)
        {
            self.context_tokens = Some(post_tokens);
        }
    }
}

impl LineSink for TranscriptSummary {
    fn apply_line(&mut self, line: &[u8]) {
        if line.trim_ascii().is_empty() {
            return;
        }
        match TranscriptLine::parse(line) {
            Some(line) => self.apply(line),
            None => self.skipped_lines += 1,
        }
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// A title the user set wins over the generated one, which wins over the agent's name.
pub(crate) fn preferred_title<'a>(
    custom: Option<&'a str>,
    generated: Option<&'a str>,
    agent_name: Option<&'a str>,
) -> Option<&'a str> {
    custom.or(generated).or(agent_name)
}

/// The non-blank text blocks of a reply.
pub(crate) fn answer_texts<'a>(blocks: &'a [AssistantBlock<'_>]) -> Vec<&'a str> {
    blocks
        .iter()
        .filter(|block| block.kind == BlockKind::Text)
        .filter_map(|block| block.text.as_deref())
        .filter(|text| !text.trim().is_empty())
        .collect()
}

fn replace_if_changed(field: &mut Option<String>, value: &str) {
    if field.as_deref() != Some(value) {
        *field = Some(value.to_owned());
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

pub(super) fn tool_result_ids<'a>(blocks: &'a [UserBlock]) -> impl Iterator<Item = &'a str> {
    blocks
        .iter()
        .filter(|block| block.kind == BlockKind::ToolResult)
        .filter_map(|block| block.tool_use_id.as_deref())
}

/// Follows one transcript file. The first read streams the whole file once, so cumulative
/// totals are complete; later reads parse only what was appended.
#[derive(Debug)]
pub(crate) struct TranscriptTail {
    follower: JsonlFollower,
    summary: TranscriptSummary,
}

impl TranscriptTail {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            follower: JsonlFollower::new(path),
            summary: TranscriptSummary::default(),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        self.follower.path()
    }

    pub(crate) fn summary(&self) -> &TranscriptSummary {
        &self.summary
    }

    pub(crate) fn read_appended(&mut self) -> io::Result<()> {
        self.follower.read_appended(&mut self.summary)
    }
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::Write;

    use serde_json::json;

    use super::*;
    use crate::model::{ChatRole, TokenUsage};
    use crate::pending_request::RequestDetail;
    use crate::provider::claude::capped_text::TRUNCATION_MARKER;
    use crate::provider::claude::chat::{
        CHAT_ENTRY_MAX_BYTES, LAST_ANSWER_MAX_BYTES, SESSION_CHAT_ENTRIES_KEPT,
    };
    use crate::provider::claude::test_lines::{
        api_error_reply, append, assistant_reply, jsonl, text_block, tool_result, tool_use,
        usage_json, user_prompt,
    };
    use crate::provider::claude::transcript_line::SYNTHETIC_MODEL;

    const FIXTURE: &str =
        include_str!("../../../tests/fixtures/claude/transcripts/conversation.jsonl");
    const MODEL: &str = "claude-opus-5-5";

    fn user_blocks(texts: &[&str]) -> String {
        let blocks: Vec<serde_json::Value> = texts
            .iter()
            .map(|text| json!({"type": "text", "text": text}))
            .collect();
        jsonl(json!({"type": "user", "message": {"role": "user", "content": blocks}}))
    }

    fn background_bash_started(task_id: &str) -> String {
        jsonl(json!({
            "type": "user",
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "running in background"}
            ]},
            "toolUseResult": {"stdout": "", "backgroundTaskId": task_id},
        }))
    }

    fn async_agent_started(agent_id: &str) -> String {
        jsonl(json!({
            "type": "user",
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t2", "content": "launched"}
            ]},
            "toolUseResult": {"isAsync": true, "status": "async_launched", "agentId": agent_id},
        }))
    }

    fn task_notification(task_id: &str, status: Option<&str>) -> String {
        let status_tag = status
            .map(|status| format!("<status>{status}</status>"))
            .unwrap_or_default();
        jsonl(json!({
            "type": "queue-operation",
            "operation": "enqueue",
            "content": format!(
                "<task-notification>\n<task-id>{task_id}</task-id>\n{status_tag}\n</task-notification>"
            ),
        }))
    }

    fn thinking_block() -> serde_json::Value {
        json!({"type": "thinking", "thinking": ""})
    }

    fn append_bytes(path: &Path, bytes: &[u8]) {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open transcript");
        file.write_all(bytes).expect("append transcript");
    }

    fn transcript_in(directory: &tempfile::TempDir) -> PathBuf {
        directory.path().join("session.jsonl")
    }

    fn summary_of(transcript: &str) -> TranscriptSummary {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        append(&path, transcript);
        let mut tail = TranscriptTail::new(path);
        tail.read_appended().expect("read transcript");
        tail.summary().clone()
    }

    #[test]
    fn fixture_yields_branch_version_prompts_and_pending_edit() {
        let summary = summary_of(FIXTURE);

        assert_eq!(summary.git_branch.as_deref(), Some("feature/login"));
        assert_eq!(summary.version.as_deref(), Some("2.1.337"));
        assert_eq!(
            summary.first_prompt.as_deref(),
            Some("Add a login form to the settings page")
        );
        assert_eq!(
            summary.last_prompt.as_deref(),
            Some("Also validate the email field")
        );
        assert_eq!(summary.current_task(), Some("Edit src/login.rs +1 -1"));
        assert_eq!(summary.activity(), TranscriptActivity::ToolPending);
        assert_eq!(summary.last_answer(), Some("Adding validation."));
    }

    #[test]
    fn partial_last_line_waits_for_its_newline() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        let line = user_prompt("first question");
        let (head, rest) = line.split_at(line.len() / 2);
        append(&path, head);
        let mut tail = TranscriptTail::new(path.clone());

        tail.read_appended().expect("read half a line");
        assert_eq!(tail.summary().last_prompt, None);

        append(&path, rest);
        tail.read_appended().expect("read the rest");
        assert_eq!(
            tail.summary().last_prompt.as_deref(),
            Some("first question")
        );
    }

    #[test]
    fn shrunk_file_is_reread_from_the_start() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        append(
            &path,
            &user_prompt("an old and rather long prompt that gets rewritten"),
        );
        append(&path, &tool_use("t1", "Bash", json!({"command": "ls"})));
        let mut tail = TranscriptTail::new(path.clone());
        tail.read_appended().expect("read original");

        std::fs::write(&path, user_prompt("new")).expect("rewrite transcript");
        tail.read_appended().expect("read rewritten");

        assert_eq!(tail.summary().first_prompt.as_deref(), Some("new"));
        assert_eq!(tail.summary().current_task(), None);
    }

    #[test]
    fn tool_result_answers_the_pending_tool_use() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        append(&path, &user_prompt("list files"));
        append(
            &path,
            &tool_use("t1", "Bash", json!({"command": "ls -la\necho done"})),
        );
        let mut tail = TranscriptTail::new(path.clone());
        tail.read_appended().expect("read tool use");
        assert_eq!(tail.summary().current_task(), Some("Bash ls -la"));

        append(&path, &tool_result("t1"));
        tail.read_appended().expect("read tool result");

        assert_eq!(tail.summary().current_task(), None);
        assert_eq!(tail.summary().activity(), TranscriptActivity::Quiet);
    }

    #[test]
    fn tool_call_with_non_string_arguments_is_described_by_its_name() {
        let summary = summary_of(&tool_use("t1", "Agent", json!({"path": ["a", "b"]})));

        assert_eq!(summary.current_task(), Some("Agent"));
    }

    #[test]
    fn an_unanswered_tool_call_is_a_pending_request() {
        let summary = summary_of(&tool_use("t1", "Bash", json!({"command": "ls"})));

        let requests = summary.pending_requests();

        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].tool_use_id, "t1");
        assert_eq!(requests[0].tool_name, "Bash");
    }

    #[test]
    fn spawning_calls_are_not_pending_requests() {
        let transcript = [
            tool_use("t1", "Agent", json!({"prompt": "dig"})),
            tool_use("t2", "Task", json!({"prompt": "dig"})),
        ]
        .concat();

        assert_eq!(summary_of(&transcript).pending_requests(), vec![]);
    }

    #[test]
    fn answered_tool_calls_are_no_longer_pending_requests() {
        let transcript = [
            tool_use("t1", "Bash", json!({"command": "ls"})),
            tool_result("t1"),
        ]
        .concat();

        assert_eq!(summary_of(&transcript).pending_requests(), vec![]);
    }

    #[test]
    fn a_new_prompt_clears_pending_requests() {
        let transcript = [
            tool_use("t1", "Bash", json!({"command": "ls"})),
            user_prompt("never mind"),
        ]
        .concat();

        assert_eq!(summary_of(&transcript).pending_requests(), vec![]);
    }

    #[test]
    fn the_bash_working_directory_comes_from_the_transcript_line() {
        let line = jsonl(json!({
            "type": "assistant",
            "cwd": "/work/app",
            "message": {"role": "assistant", "content": [
                {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}}
            ]},
        }));

        let requests = summary_of(&line).pending_requests();

        assert_eq!(
            requests[0].detail,
            RequestDetail::Command {
                text: "ls".into(),
                cwd: Some("/work/app".into())
            }
        );
    }

    #[test]
    fn an_api_error_reply_fails_the_turn() {
        let transcript = [user_prompt("fix it"), api_error_reply("API Error: 529")].concat();

        assert_eq!(
            summary_of(&transcript).activity(),
            TranscriptActivity::TurnFailed
        );
    }

    #[test]
    fn an_api_error_reply_fails_the_turn_even_with_a_tool_call_unanswered() {
        let transcript = [
            user_prompt("fix it"),
            tool_use("t1", "Bash", json!({"command": "ls"})),
            api_error_reply("API Error: 529"),
        ]
        .concat();

        assert_eq!(
            summary_of(&transcript).activity(),
            TranscriptActivity::TurnFailed
        );
    }

    #[test]
    fn a_new_prompt_clears_a_failed_turn() {
        let transcript = [
            user_prompt("fix it"),
            api_error_reply("API Error: 529"),
            user_prompt("try again"),
        ]
        .concat();

        assert_eq!(
            summary_of(&transcript).activity(),
            TranscriptActivity::AwaitingReply
        );
    }

    #[test]
    fn a_later_reply_clears_a_failed_turn() {
        let transcript = [
            user_prompt("fix it"),
            api_error_reply("API Error: 529"),
            assistant_reply(
                "m1",
                "claude-opus-4-7",
                usage_json(1, 1, 0, 0),
                text_block("done"),
            ),
        ]
        .concat();

        assert_eq!(
            summary_of(&transcript).activity(),
            TranscriptActivity::Quiet
        );
    }

    #[test]
    fn an_api_error_reply_is_not_the_last_answer() {
        let transcript = [user_prompt("fix it"), api_error_reply("API Error: 529")].concat();

        assert_eq!(summary_of(&transcript).last_answer(), None);
    }

    #[test]
    fn unanswered_prompt_is_awaiting_reply() {
        let summary = summary_of(&user_prompt("explain this"));

        assert_eq!(summary.activity(), TranscriptActivity::AwaitingReply);
    }

    #[test]
    fn tool_results_and_local_commands_are_not_prompts() {
        let transcript = [
            user_prompt("real question"),
            tool_result("t9"),
            user_prompt("<command-name>/clear</command-name>"),
            user_prompt("[Request interrupted by user]"),
        ]
        .concat();

        let summary = summary_of(&transcript);

        assert_eq!(summary.last_prompt.as_deref(), Some("real question"));
    }

    #[test]
    fn harness_injected_messages_are_not_prompts() {
        let transcript = [
            user_prompt("real question"),
            user_prompt("<teammate-message teammate_id=\"lead\">do the thing</teammate-message>"),
            user_blocks(&["<system-reminder>be careful</system-reminder>"]),
            user_prompt("  <task-notification><task-id>1</task-id></task-notification>"),
        ]
        .concat();

        let summary = summary_of(&transcript);

        assert_eq!(summary.last_prompt.as_deref(), Some("real question"));
        assert_eq!(summary.activity(), TranscriptActivity::AwaitingReply);
    }

    #[test]
    fn a_reminder_block_next_to_typed_text_leaves_only_the_typed_text() {
        let summary = summary_of(&user_blocks(&[
            "<system-reminder>context</system-reminder>",
            "fix the build",
        ]));

        assert_eq!(summary.last_prompt.as_deref(), Some("fix the build"));
    }

    #[test]
    fn long_prompts_are_flattened_and_truncated() {
        let summary = summary_of(&user_prompt(&format!(
            "line one\nline two {}",
            "x".repeat(400)
        )));

        let prompt = summary.last_prompt.clone().expect("prompt");
        assert!(prompt.starts_with("line one line two x"), "{prompt}");
        assert_eq!(prompt.chars().count(), PROMPT_MAX_CHARS);
        assert!(prompt.ends_with('…'));
    }

    #[test]
    fn first_load_reads_the_whole_file() {
        let mut transcript = user_prompt("the very first prompt");
        for index in 0..2_000 {
            transcript += &user_prompt(&format!("filler prompt {index}"));
        }
        transcript += &tool_use("late", "Grep", json!({"pattern": "fn main"}));

        let summary = summary_of(&transcript);

        assert_eq!(
            summary.first_prompt.as_deref(),
            Some("the very first prompt")
        );
        assert_eq!(summary.last_prompt.as_deref(), Some("filler prompt 1999"));
        assert_eq!(summary.current_task(), Some("Grep \"fn main\""));
    }

    #[test]
    fn missing_transcript_is_reported_as_not_found() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut tail = TranscriptTail::new(transcript_in(&directory));

        let error = tail.read_appended().expect_err("file is missing");

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_reply_split_over_lines_is_counted_once() {
        let transcript = [
            assistant_reply("msg_1", MODEL, usage_json(10, 5, 100, 20), thinking_block()),
            assistant_reply(
                "msg_1",
                MODEL,
                usage_json(10, 5, 100, 20),
                text_block("Done."),
            ),
            assistant_reply(
                "msg_2",
                MODEL,
                usage_json(1, 2, 130, 0),
                text_block("Next."),
            ),
        ]
        .concat();

        let summary = summary_of(&transcript);

        assert_eq!(
            summary.usage().tokens(),
            TokenUsage {
                input: 11,
                output: 7,
                cache_read: 230,
                cache_write: 20
            }
        );
        assert_eq!(summary.recent_turn_tokens(), vec![135, 133]);
    }

    #[test]
    fn context_and_model_follow_the_latest_main_thread_reply() {
        let sidechain_reply = jsonl(json!({
            "type": "assistant", "isSidechain": true,
            "message": {"id": "msg_side", "model": "claude-haiku-5-5", "usage": usage_json(1, 1, 999_999, 0)},
        }));
        let transcript = [
            assistant_reply(
                "msg_1",
                "claude-sonnet-5-5",
                usage_json(10, 5, 100, 20),
                text_block("a"),
            ),
            assistant_reply("msg_2", MODEL, usage_json(3, 5, 400, 50), text_block("b")),
            sidechain_reply,
            assistant_reply(
                "msg_3",
                SYNTHETIC_MODEL,
                usage_json(0, 0, 0, 0),
                text_block("No response requested."),
            ),
        ]
        .concat();

        let summary = summary_of(&transcript);

        assert_eq!(summary.model.as_deref(), Some(MODEL));
        assert_eq!(summary.context_tokens(), Some(453));
        assert_eq!(summary.last_answer(), Some("b"));
    }

    #[test]
    fn unparseable_lines_are_counted_but_blank_lines_are_not() {
        let transcript = [
            user_prompt("hello"),
            "\n".to_owned(),
            "   \n".to_owned(),
            "{not json\n".to_owned(),
            "[1, 2]\n".to_owned(),
        ]
        .concat();

        let summary = summary_of(&transcript);

        assert_eq!(summary.skipped_lines(), 2);
        assert_eq!(summary.last_prompt.as_deref(), Some("hello"));
    }

    #[test]
    fn a_partial_last_line_is_not_counted_as_skipped_until_it_completes() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        let line = user_prompt("first question");
        let (head, rest) = line.split_at(line.len() / 2);
        append(&path, head);
        let mut tail = TranscriptTail::new(path.clone());

        tail.read_appended().expect("read half a line");
        assert_eq!(tail.summary().skipped_lines(), 0);

        append(&path, rest);
        tail.read_appended().expect("read the rest");
        assert_eq!(tail.summary().skipped_lines(), 0);
        assert_eq!(
            tail.summary().last_prompt.as_deref(),
            Some("first question")
        );
    }

    #[test]
    fn compactions_are_counted_and_shrink_the_context() {
        let compaction = |post_tokens: u64| {
            jsonl(json!({
                "type": "system", "subtype": "compact_boundary",
                "compactMetadata": {"trigger": "auto", "preTokens": 180_000, "postTokens": post_tokens},
            }))
        };
        let transcript = [
            assistant_reply(
                "msg_1",
                MODEL,
                usage_json(10, 5, 180_000, 0),
                text_block("a"),
            ),
            compaction(12_000),
            assistant_reply(
                "msg_2",
                MODEL,
                usage_json(10, 5, 150_000, 0),
                text_block("b"),
            ),
            compaction(9_000),
        ]
        .concat();

        let summary = summary_of(&transcript);

        assert_eq!(summary.compactions, 2);
        assert_eq!(summary.context_tokens(), Some(9_000));
    }

    #[test]
    fn a_title_the_user_set_wins_over_generated_and_agent_names() {
        let title_line = |kind: &str, field: &str, title: &str| {
            jsonl(json!({"type": kind, field: title, "sessionId": "s"}))
        };
        let agent_name = title_line("agent-name", "agentName", "worker");
        let generated = title_line("ai-title", "aiTitle", "Fix login form");
        let later_generated = title_line("ai-title", "aiTitle", "Fix login validation");
        let custom = title_line("custom-title", "customTitle", "login work");

        assert_eq!(summary_of(&agent_name).title(), Some("worker"));
        assert_eq!(
            summary_of(
                &[
                    agent_name.clone(),
                    generated.clone(),
                    later_generated.clone()
                ]
                .concat()
            )
            .title(),
            Some("Fix login validation")
        );
        assert_eq!(
            summary_of(&[custom, generated, agent_name].concat()).title(),
            Some("login work")
        );
    }

    #[test]
    fn the_latest_pr_link_wins() {
        let pr_link = |number: u32| {
            jsonl(json!({
                "type": "pr-link", "prNumber": number, "prRepository": "acme/app",
                "prUrl": format!("https://github.com/acme/app/pull/{number}"),
            }))
        };

        let summary = summary_of(&[pr_link(1), pr_link(2)].concat());

        assert_eq!(
            summary.pr_url.as_deref(),
            Some("https://github.com/acme/app/pull/2")
        );
    }

    #[test]
    fn last_answer_joins_the_text_of_one_reply_and_is_truncated() {
        let long_text = "y".repeat(LAST_ANSWER_MAX_BYTES);
        let transcript = [
            assistant_reply(
                "msg_1",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block("old answer"),
            ),
            assistant_reply(
                "msg_2",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block("first part"),
            ),
            assistant_reply("msg_2", MODEL, usage_json(1, 1, 0, 0), thinking_block()),
            assistant_reply(
                "msg_2",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block("second part"),
            ),
        ]
        .concat();

        assert_eq!(
            summary_of(&transcript).last_answer(),
            Some("first part\n\nsecond part")
        );
        let truncated = summary_of(&assistant_reply(
            "msg_3",
            MODEL,
            usage_json(1, 1, 0, 0),
            text_block(&long_text),
        ));
        let answer = truncated.last_answer().expect("answer");
        assert!(answer.len() <= LAST_ANSWER_MAX_BYTES);
        assert!(answer.ends_with(TRUNCATION_MARKER));
    }

    fn reply_blocks(id: &str, blocks: Vec<serde_json::Value>) -> String {
        jsonl(json!({
            "type": "assistant",
            "message": {"id": id, "model": MODEL, "role": "assistant", "content": blocks},
        }))
    }

    fn tool_use_block(id: &str, name: &str, input: serde_json::Value) -> serde_json::Value {
        json!({"type": "tool_use", "id": id, "name": name, "input": input})
    }

    fn chat_of(transcript: &str) -> Vec<(ChatRole, String)> {
        summary_of(transcript)
            .recent_chat()
            .entries
            .into_iter()
            .map(|entry| (entry.role, entry.text))
            .collect()
    }

    fn entry(role: ChatRole, text: &str) -> (ChatRole, String) {
        (role, text.to_owned())
    }

    #[test]
    fn chat_keeps_prompts_replies_and_tool_calls_in_transcript_order() {
        let transcript = [
            user_prompt("fix the build\nplease"),
            reply_blocks(
                "msg_1",
                vec![
                    thinking_block(),
                    text_block("Looking."),
                    tool_use_block("t1", "Bash", json!({"command": "cargo build\ncargo test"})),
                ],
            ),
            tool_result("t1"),
            assistant_reply(
                "msg_2",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block("Found it."),
            ),
            assistant_reply(
                "msg_2",
                MODEL,
                usage_json(1, 1, 0, 0),
                tool_use_block("t2", "Edit", json!({"file_path": "/repo/src/main.rs"})),
            ),
            tool_result("t2"),
            assistant_reply("msg_3", MODEL, usage_json(1, 1, 0, 0), text_block("Fixed.")),
        ]
        .concat();

        assert_eq!(
            chat_of(&transcript),
            [
                entry(ChatRole::User, "fix the build\nplease"),
                entry(ChatRole::Assistant, "Looking."),
                entry(ChatRole::Tool, "Bash cargo build\ncargo test"),
                entry(ChatRole::Assistant, "Found it."),
                entry(ChatRole::Tool, "Edit /repo/src/main.rs"),
                entry(ChatRole::Assistant, "Fixed."),
            ]
        );
    }

    #[test]
    fn an_mcp_call_reads_by_server_and_tool_with_its_arguments() {
        let transcript = tool_use(
            "t1",
            "mcp__plugin_atlassian_atlassian__getJiraIssue",
            json!({"cloudId": "c1", "issueIdOrKey": "ABC-1"}),
        );

        assert_eq!(
            chat_of(&transcript),
            [entry(
                ChatRole::Tool,
                "atlassian › getJiraIssue cloudId=c1 issueIdOrKey=ABC-1"
            )]
        );
        assert_eq!(
            summary_of(&transcript).current_task(),
            Some("atlassian › getJiraIssue c1")
        );
    }

    #[test]
    fn a_tool_call_in_the_chat_keeps_its_whole_multi_line_argument() {
        let transcript = tool_use(
            "t1",
            "Bash",
            json!({"command": "cd /Users/someone/git/project\ncargo build && cargo test"}),
        );

        assert_eq!(
            chat_of(&transcript),
            [entry(
                ChatRole::Tool,
                "Bash cd /Users/someone/git/project\ncargo build && cargo test"
            )]
        );
    }

    #[test]
    fn a_tool_call_in_the_chat_is_cut_at_one_kilobyte() {
        let transcript = tool_use("t1", "Bash", json!({"command": "é".repeat(2000)}));

        let chat = chat_of(&transcript);

        let text = &chat[0].1;
        assert_eq!(text.len(), 1024);
        assert!(text.starts_with("Bash éé"));
        assert!(text.ends_with('…'));
    }

    #[test]
    fn the_current_task_stays_the_short_form_of_a_long_multi_line_tool_call() {
        let long_command = format!("cargo build --{}\ncargo test", "x".repeat(100));

        let summary = summary_of(&tool_use("t1", "Bash", json!({"command": long_command})));

        let task = summary.current_task().expect("current task");
        assert_eq!(task.chars().count(), "Bash ".len() + 60);
        assert!(task.ends_with('…'));
        assert!(!task.contains('\n'));
    }

    #[test]
    fn the_current_task_shortens_a_path_while_the_chat_keeps_it_whole() {
        let transcript = tool_use("t1", "Edit", json!({"file_path": "/repo/src/main.rs"}));

        assert_eq!(
            summary_of(&transcript).current_task(),
            Some("Edit src/main.rs")
        );
    }

    #[test]
    fn chat_joins_text_of_one_reply_until_a_tool_call_comes_between() {
        let transcript = [
            assistant_reply(
                "msg_1",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block("First part."),
            ),
            assistant_reply("msg_1", MODEL, usage_json(1, 1, 0, 0), thinking_block()),
            assistant_reply(
                "msg_1",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block("Second part."),
            ),
            assistant_reply(
                "msg_1",
                MODEL,
                usage_json(1, 1, 0, 0),
                tool_use_block("t1", "Read", json!({"file_path": "a/b/c.rs"})),
            ),
            assistant_reply(
                "msg_1",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block("After the call."),
            ),
            assistant_reply(
                "msg_2",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block("Next reply."),
            ),
        ]
        .concat();

        assert_eq!(
            chat_of(&transcript),
            [
                entry(ChatRole::Assistant, "First part.\n\nSecond part."),
                entry(ChatRole::Tool, "Read a/b/c.rs"),
                entry(ChatRole::Assistant, "After the call."),
                entry(ChatRole::Assistant, "Next reply."),
            ]
        );
    }

    #[test]
    fn chat_leaves_out_harness_text_tool_results_and_side_threads() {
        let sidechain_reply = jsonl(json!({
            "type": "assistant", "isSidechain": true,
            "message": {"id": "msg_side", "model": MODEL, "content": [text_block("subagent work")]},
        }));
        let meta_prompt = jsonl(json!({
            "type": "user", "isMeta": true,
            "message": {"role": "user", "content": "Caveat: generated by a command"},
        }));
        let transcript = [
            user_prompt("<command-name>/clear</command-name>"),
            user_prompt("[Request interrupted by user]"),
            user_blocks(&["<system-reminder>be careful</system-reminder>", "real ask"]),
            meta_prompt,
            tool_result("t9"),
            sidechain_reply,
            assistant_reply(
                "msg_9",
                SYNTHETIC_MODEL,
                usage_json(0, 0, 0, 0),
                text_block("No response requested."),
            ),
            assistant_reply("msg_1", MODEL, usage_json(1, 1, 0, 0), text_block("  \n ")),
        ]
        .concat();

        assert_eq!(chat_of(&transcript), [entry(ChatRole::User, "real ask")]);
    }

    #[test]
    fn chat_keeps_the_first_prompt_and_the_latest_entries() {
        let transcript: String = (0..SESSION_CHAT_ENTRIES_KEPT + 3)
            .map(|index| user_prompt(&format!("prompt {index}")))
            .collect();

        let log = summary_of(&transcript).recent_chat();

        assert_eq!(log.entries.len(), SESSION_CHAT_ENTRIES_KEPT);
        assert_eq!(log.entries[0].text, "prompt 0");
        assert_eq!(log.entries[1].text, "prompt 4");
        assert_eq!(
            log.entries.last().map(|entry| entry.text.as_str()),
            Some(format!("prompt {}", SESSION_CHAT_ENTRIES_KEPT + 2).as_str())
        );
        assert_eq!(log.omitted, 3);
    }

    #[test]
    fn chat_entries_are_capped_and_stripped_of_control_characters() {
        let long_reply = "z".repeat(CHAT_ENTRY_MAX_BYTES);
        let transcript = [
            user_prompt("colour \u{1b}[31mred\u{7}\nnext line"),
            assistant_reply(
                "msg_1",
                MODEL,
                usage_json(1, 1, 0, 0),
                text_block(&long_reply),
            ),
            assistant_reply("msg_1", MODEL, usage_json(1, 1, 0, 0), text_block("more")),
        ]
        .concat();

        let chat = chat_of(&transcript);

        assert_eq!(chat[0], entry(ChatRole::User, "colour [31mred\nnext line"));
        let (role, reply) = &chat[1];
        assert_eq!(*role, ChatRole::Assistant);
        assert!(reply.len() <= CHAT_ENTRY_MAX_BYTES, "{}", reply.len());
        assert!(reply.ends_with(TRUNCATION_MARKER));
        assert_eq!(chat.len(), 2);
    }

    #[test]
    fn recent_turns_keep_only_the_latest_replies() {
        let transcript: String = (0..RECENT_TURNS_KEPT as u64 + 5)
            .map(|index| {
                assistant_reply(
                    &format!("msg_{index}"),
                    MODEL,
                    usage_json(index, 0, 0, 0),
                    thinking_block(),
                )
            })
            .collect();

        let turns = summary_of(&transcript).recent_turn_tokens();

        assert_eq!(turns.len(), RECENT_TURNS_KEPT);
        assert_eq!(turns.first(), Some(&5));
        assert_eq!(turns.last(), Some(&(RECENT_TURNS_KEPT as u64 + 4)));
    }

    #[test]
    fn incremental_reads_match_a_full_reparse() {
        let transcript = [
            FIXTURE.to_owned(),
            jsonl(json!({"type": "ai-title", "aiTitle": "Login form"})),
            assistant_reply("msg_a", MODEL, usage_json(10, 5, 100, 20), thinking_block()),
            assistant_reply("msg_a", MODEL, usage_json(10, 5, 100, 20), text_block("Part one.")),
            assistant_reply("msg_a", MODEL, usage_json(10, 5, 100, 20), text_block("Part two.")),
            jsonl(json!({"type": "system", "subtype": "compact_boundary", "compactMetadata": {"postTokens": 50}})),
            user_prompt("continue"),
            assistant_reply("msg_b", "claude-haiku-5-5", usage_json(3, 4, 5, 6), text_block("Done.")),
        ]
        .concat();
        let full = summary_of(&transcript);

        for chunk_bytes in [1, 7, 64, 333] {
            let directory = tempfile::tempdir().expect("temp dir");
            let path = transcript_in(&directory);
            let mut tail = TranscriptTail::new(path.clone());
            for chunk in transcript.as_bytes().chunks(chunk_bytes) {
                append_bytes(&path, chunk);
                tail.read_appended().expect("read chunk");
            }

            assert_eq!(tail.summary(), &full, "chunks of {chunk_bytes} bytes");
        }
        assert_eq!(full.usage().tokens().total(), 153);
        assert_eq!(full.compactions, 1);
    }

    #[test]
    fn background_command_is_work_until_its_notification_reports_it_finished() {
        let started = [
            user_prompt("run it"),
            background_bash_started("b1"),
            assistant_reply("r1", "m", json!({}), text_block("Started it.")),
        ]
        .concat();
        assert_eq!(
            summary_of(&started).activity(),
            TranscriptActivity::BackgroundWork
        );

        let finished = [started, task_notification("b1", Some("completed"))].concat();
        assert_eq!(summary_of(&finished).activity(), TranscriptActivity::Quiet);
    }

    #[test]
    fn background_command_finished_before_its_start_result_is_not_work() {
        let transcript = [
            user_prompt("run it"),
            task_notification("b1", Some("completed")),
            background_bash_started("b1"),
            assistant_reply("r1", "m", json!({}), text_block("Done.")),
        ]
        .concat();

        assert!(!summary_of(&transcript).has_background_work());
    }

    #[test]
    fn async_agent_is_work_until_it_is_killed_or_fails() {
        for status in ["failed", "killed", "stopped"] {
            let transcript = [
                async_agent_started("a1"),
                task_notification("a1", Some(status)),
            ]
            .concat();

            assert!(!summary_of(&transcript).has_background_work(), "{status}");
        }
        assert!(summary_of(&async_agent_started("a1")).has_background_work());
    }

    #[test]
    fn notification_without_a_terminal_status_keeps_the_task_running() {
        let transcript = [background_bash_started("m1"), task_notification("m1", None)].concat();

        assert!(summary_of(&transcript).has_background_work());
    }

    #[test]
    fn synchronous_agent_result_is_not_background_work() {
        let transcript = jsonl(json!({
            "type": "user",
            "message": {"role": "user", "content": []},
            "toolUseResult": {"isAsync": false, "agentId": "a2"},
        }));

        assert!(!summary_of(&transcript).has_background_work());
    }
}
