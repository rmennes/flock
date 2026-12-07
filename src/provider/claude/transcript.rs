use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::attention::TranscriptActivity;

const TAIL_WINDOW_BYTES: u64 = 2 * 1024 * 1024;
const HEAD_SCAN_BYTES: u64 = 1024 * 1024;
const PROMPT_MAX_CHARS: usize = 200;
const TOOL_ARGUMENT_MAX_CHARS: usize = 60;

/// Prefixes of user-role lines that Claude Code writes for local commands, shell escapes and
/// interruptions. They are not text the user typed to the model.
const SYNTHETIC_PROMPT_PREFIXES: [&str; 10] = [
    "<local-command-stdout>",
    "<local-command-stderr>",
    "<local-command-caveat>",
    "<command-name>",
    "<command-message>",
    "<bash-input>",
    "<bash-stdout>",
    "<bash-stderr>",
    "<task-notification>",
    "[Request interrupted",
];

/// Tool input keys that best describe what a tool call is doing, most descriptive first.
const TOOL_ARGUMENT_KEYS: [&str; 9] = [
    "file_path",
    "notebook_path",
    "path",
    "command",
    "pattern",
    "url",
    "query",
    "skill",
    "description",
];

/// What flock needs from a session transcript, kept current as lines are appended.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct TranscriptSummary {
    pub git_branch: Option<String>,
    pub version: Option<String>,
    pub first_prompt: Option<String>,
    pub last_prompt: Option<String>,
    pending_tools: Vec<PendingTool>,
    is_awaiting_reply: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct PendingTool {
    id: String,
    description: String,
}

impl TranscriptSummary {
    /// The most recent tool call that has no result yet, e.g. `Edit src/main.rs`.
    pub fn current_task(&self) -> Option<&str> {
        self.pending_tools
            .last()
            .map(|tool| tool.description.as_str())
    }

    pub fn activity(&self) -> TranscriptActivity {
        if !self.pending_tools.is_empty() {
            return TranscriptActivity::ToolPending;
        }
        if self.is_awaiting_reply {
            return TranscriptActivity::AwaitingReply;
        }
        TranscriptActivity::Quiet
    }

    fn apply(&mut self, entry: TranscriptEntry) {
        if entry.is_sidechain {
            return;
        }
        if let Some(version) = entry.version {
            self.version = Some(version);
        }
        match entry.kind.as_str() {
            "user" => self.apply_user_entry(entry.git_branch, entry.is_meta, entry.message),
            "assistant" => self.apply_assistant_message(entry.message),
            _ => {}
        }
    }

    fn apply_user_entry(
        &mut self,
        git_branch: Option<String>,
        is_meta: bool,
        message: Option<Message>,
    ) {
        if let Some(branch) = git_branch.filter(|branch| !branch.is_empty()) {
            self.git_branch = Some(branch);
        }
        let Some(content) = message.and_then(|message| message.content) else {
            return;
        };
        for answered_id in content.tool_result_ids() {
            self.pending_tools.retain(|tool| tool.id != answered_id);
        }
        if is_meta {
            return;
        }
        let Some(prompt) = content.typed_prompt() else {
            return;
        };
        self.first_prompt.get_or_insert_with(|| prompt.clone());
        self.last_prompt = Some(prompt);
        self.pending_tools.clear();
        self.is_awaiting_reply = true;
    }

    fn apply_assistant_message(&mut self, message: Option<Message>) {
        self.is_awaiting_reply = false;
        let Some(MessageContent::Blocks(blocks)) = message.and_then(|message| message.content)
        else {
            return;
        };
        let tool_calls = blocks
            .into_iter()
            .filter(|block| block.kind == "tool_use")
            .filter_map(|block| {
                Some(PendingTool {
                    description: describe_tool_call(block.name.as_deref()?, block.input.as_ref()),
                    id: block.id?,
                })
            });
        self.pending_tools.extend(tool_calls);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptEntry {
    #[serde(rename = "type")]
    kind: String,
    git_branch: Option<String>,
    version: Option<String>,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_sidechain: bool,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<MessageContent>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum MessageContent {
    Text(String),
    Blocks(Vec<ContentBlock>),
}

#[derive(Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    id: Option<String>,
    name: Option<String>,
    input: Option<serde_json::Value>,
    tool_use_id: Option<String>,
}

impl MessageContent {
    fn tool_result_ids(&self) -> Vec<String> {
        let MessageContent::Blocks(blocks) = self else {
            return Vec::new();
        };
        blocks
            .iter()
            .filter(|block| block.kind == "tool_result")
            .filter_map(|block| block.tool_use_id.clone())
            .collect()
    }

    /// The text the user typed, or `None` for tool results and Claude Code's own synthetic
    /// user-role lines.
    fn typed_prompt(&self) -> Option<String> {
        let raw_text = match self {
            MessageContent::Text(text) => text.clone(),
            MessageContent::Blocks(blocks) => blocks
                .iter()
                .filter(|block| block.kind == "text")
                .filter_map(|block| block.text.as_deref())
                .collect::<Vec<_>>()
                .join(" "),
        };
        let trimmed = raw_text.trim_start();
        if trimmed.is_empty()
            || SYNTHETIC_PROMPT_PREFIXES
                .iter()
                .any(|prefix| trimmed.starts_with(prefix))
        {
            return None;
        }
        Some(single_line_excerpt(trimmed, PROMPT_MAX_CHARS))
    }
}

fn describe_tool_call(tool_name: &str, input: Option<&serde_json::Value>) -> String {
    let argument = input.and_then(|input| {
        TOOL_ARGUMENT_KEYS
            .iter()
            .find_map(|key| Some((*key, input.get(key)?.as_str()?)))
    });
    match argument {
        Some((key, path)) if key.ends_with("path") => {
            format!("{tool_name} {}", last_two_path_components(path))
        }
        Some((_, text)) => format!(
            "{tool_name} {}",
            single_line_excerpt(
                text.lines().next().unwrap_or_default(),
                TOOL_ARGUMENT_MAX_CHARS
            )
        ),
        None => tool_name.to_owned(),
    }
}

fn last_two_path_components(path: &str) -> String {
    let components: Vec<&str> = path.rsplit('/').take(2).collect();
    components.into_iter().rev().collect::<Vec<_>>().join("/")
}

/// Collapses whitespace, drops terminal control characters and truncates to `max_chars`.
fn single_line_excerpt(text: &str, max_chars: usize) -> String {
    let flattened: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    if flattened.chars().count() <= max_chars {
        return flattened;
    }
    let mut truncated: String = flattened.chars().take(max_chars - 1).collect();
    truncated.push('…');
    truncated
}

fn parse_entry(line: &[u8]) -> Option<TranscriptEntry> {
    serde_json::from_slice(line).ok()
}

/// Follows one transcript file, parsing only what was appended since the previous read.
#[derive(Debug)]
pub struct TranscriptTail {
    path: PathBuf,
    tail_window_bytes: u64,
    offset: u64,
    partial_line: Vec<u8>,
    is_skipping_to_next_line: bool,
    summary: TranscriptSummary,
}

impl TranscriptTail {
    pub fn new(path: PathBuf) -> Self {
        Self::with_tail_window(path, TAIL_WINDOW_BYTES)
    }

    fn with_tail_window(path: PathBuf, tail_window_bytes: u64) -> Self {
        Self {
            path,
            tail_window_bytes,
            offset: 0,
            partial_line: Vec::new(),
            is_skipping_to_next_line: false,
            summary: TranscriptSummary::default(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn summary(&self) -> &TranscriptSummary {
        &self.summary
    }

    /// Parses lines appended since the last call. A file that shrank was rewritten, so it is
    /// read again from the start. A large unread stretch is skipped down to the last
    /// `tail_window_bytes`; on first load the first prompt is still read from the head.
    pub fn read_appended(&mut self) -> io::Result<()> {
        let mut file = File::open(&self.path)?;
        let file_length = file.metadata()?.len();
        if file_length < self.offset {
            self.reset();
        }
        if file_length == self.offset {
            return Ok(());
        }
        let tail_start = file_length.saturating_sub(self.tail_window_bytes);
        if self.offset < tail_start {
            if self.offset == 0 {
                self.summary.first_prompt = read_first_prompt(&mut file)?;
            }
            self.skip_to(tail_start);
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut appended = Vec::new();
        file.take(file_length - self.offset)
            .read_to_end(&mut appended)?;
        self.offset += appended.len() as u64;
        self.consume(&appended);
        Ok(())
    }

    fn reset(&mut self) {
        *self = Self::with_tail_window(self.path.clone(), self.tail_window_bytes);
    }

    fn skip_to(&mut self, offset: u64) {
        self.offset = offset;
        self.partial_line.clear();
        self.is_skipping_to_next_line = true;
    }

    fn consume(&mut self, appended: &[u8]) {
        let mut unread = appended;
        if self.is_skipping_to_next_line {
            let Some(newline) = unread.iter().position(|byte| *byte == b'\n') else {
                return;
            };
            unread = &unread[newline + 1..];
            self.is_skipping_to_next_line = false;
        }
        self.partial_line.extend_from_slice(unread);
        let Some(last_newline) = self.partial_line.iter().rposition(|byte| *byte == b'\n') else {
            return;
        };
        let complete_lines: Vec<u8> = self.partial_line.drain(..=last_newline).collect();
        for line in complete_lines.split(|byte| *byte == b'\n') {
            if let Some(entry) = parse_entry(line) {
                self.summary.apply(entry);
            }
        }
    }
}

fn read_first_prompt(file: &mut File) -> io::Result<Option<String>> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = BufReader::new(file.take(HEAD_SCAN_BYTES));
    let mut line = Vec::new();
    let mut head_summary = TranscriptSummary::default();
    while head_summary.first_prompt.is_none() && head.read_until(b'\n', &mut line)? > 0 {
        if let Some(entry) = parse_entry(&line) {
            head_summary.apply(entry);
        }
        line.clear();
    }
    Ok(head_summary.first_prompt)
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::Write;

    use super::*;

    const FIXTURE: &str =
        include_str!("../../../tests/fixtures/claude/transcripts/conversation.jsonl");

    fn user_prompt(text: &str) -> String {
        serde_json::json!({
            "type": "user",
            "gitBranch": "main",
            "version": "2.1.337",
            "message": {"role": "user", "content": text},
        })
        .to_string()
            + "\n"
    }

    fn tool_use(id: &str, name: &str, input: serde_json::Value) -> String {
        serde_json::json!({
            "type": "assistant",
            "message": {"role": "assistant", "content": [
                {"type": "tool_use", "id": id, "name": name, "input": input}
            ]},
        })
        .to_string()
            + "\n"
    }

    fn tool_result(id: &str) -> String {
        serde_json::json!({
            "type": "user",
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": id, "content": "ok"}
            ]},
        })
        .to_string()
            + "\n"
    }

    fn append(path: &Path, text: &str) {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open transcript");
        file.write_all(text.as_bytes()).expect("append transcript");
    }

    fn transcript_in(directory: &tempfile::TempDir) -> PathBuf {
        directory.path().join("session.jsonl")
    }

    #[test]
    fn fixture_yields_branch_version_prompts_and_pending_edit() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        append(&path, FIXTURE);
        let mut tail = TranscriptTail::new(path);

        tail.read_appended().expect("read transcript");

        let summary = tail.summary();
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
        assert_eq!(summary.current_task(), Some("Edit src/login.rs"));
        assert_eq!(summary.activity(), TranscriptActivity::ToolPending);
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
        append(
            &path,
            &tool_use("t1", "Bash", serde_json::json!({"command": "ls"})),
        );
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
            &tool_use(
                "t1",
                "Bash",
                serde_json::json!({"command": "ls -la\necho done"}),
            ),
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
    fn unanswered_prompt_is_awaiting_reply() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        append(&path, &user_prompt("explain this"));
        let mut tail = TranscriptTail::new(path);

        tail.read_appended().expect("read prompt");

        assert_eq!(tail.summary().activity(), TranscriptActivity::AwaitingReply);
    }

    #[test]
    fn tool_results_and_local_commands_are_not_prompts() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        append(&path, &user_prompt("real question"));
        append(&path, &tool_result("t9"));
        append(&path, &user_prompt("<command-name>/clear</command-name>"));
        append(&path, &user_prompt("[Request interrupted by user]"));
        let mut tail = TranscriptTail::new(path);

        tail.read_appended().expect("read transcript");

        assert_eq!(tail.summary().last_prompt.as_deref(), Some("real question"));
    }

    #[test]
    fn long_prompts_are_flattened_and_truncated() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        append(
            &path,
            &user_prompt(&format!("line one\nline two {}", "x".repeat(400))),
        );
        let mut tail = TranscriptTail::new(path);

        tail.read_appended().expect("read prompt");

        let prompt = tail.summary().last_prompt.clone().expect("prompt");
        assert!(prompt.starts_with("line one line two x"), "{prompt}");
        assert_eq!(prompt.chars().count(), PROMPT_MAX_CHARS);
        assert!(prompt.ends_with('…'));
    }

    #[test]
    fn large_file_reads_first_prompt_from_head_and_the_rest_from_the_tail() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_in(&directory);
        append(&path, &user_prompt("the very first prompt"));
        append(
            &path,
            &tool_use(
                "early",
                "Read",
                serde_json::json!({"file_path": "/a/b/c.rs"}),
            ),
        );
        for index in 0..50 {
            append(&path, &user_prompt(&format!("filler prompt {index}")));
        }
        append(
            &path,
            &tool_use("late", "Grep", serde_json::json!({"pattern": "fn main"})),
        );
        let mut tail = TranscriptTail::with_tail_window(path, 512);

        tail.read_appended().expect("read large transcript");

        let summary = tail.summary();
        assert_eq!(
            summary.first_prompt.as_deref(),
            Some("the very first prompt")
        );
        assert_eq!(summary.last_prompt.as_deref(), Some("filler prompt 49"));
        assert_eq!(summary.current_task(), Some("Grep fn main"));
    }

    #[test]
    fn missing_transcript_is_reported_as_not_found() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut tail = TranscriptTail::new(transcript_in(&directory));

        let error = tail.read_appended().expect_err("file is missing");

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
