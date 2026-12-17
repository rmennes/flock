use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::fs_util::read_dir_if_present;
use crate::model::{EpochMillis, Subagent};
use crate::pending_request::{PendingRequest, RequestOrigin};

use super::chat::ChatTail;
use super::jsonl_follower::{JsonlFollower, LineSink};
use super::layout;
use super::pending_tool_calls::PendingToolCalls;
use super::prompt_text::typed_text;
use super::request_capture::{ToolCall, capture_request};
use super::spawn_order::in_spawn_order;
use super::subagent_meta::SubagentMetaFile;
use super::timestamp::parse_utc_timestamp;
use super::tool_description::{TOOL_ARGUMENT_KEYS, describe_tool_call};
use super::transcript::tool_result_ids;
use super::transcript_line::{
    AssistantBlock, AssistantMessage, BlockKind, LineKind, TranscriptLine, UserContent,
};
use super::usage::{UsageLedger, UsageTotals};

const META_FILE_EXTENSION: &str = "meta.json";
const END_TURN_STOP_REASON: &str = "end_turn";
/// `Agent` spawns a subagent; Claude Code versions before its rename called the tool `Task`.
const SPAWN_TOOL_NAMES: [&str; 2] = ["Agent", "Task"];

/// The subagents a session started. Claude Code writes each one's transcript to
/// `<session transcript without .jsonl>/subagents/agent-<id>.jsonl`, with its
/// `agent-<id>.meta.json` next to it.
#[derive(Debug)]
pub(super) struct SessionSubagents {
    subagents_dir: PathBuf,
    tracked_by_agent_id: HashMap<String, TrackedSubagent>,
}

#[derive(Debug)]
struct TrackedSubagent {
    follower: JsonlFollower,
    activity: SubagentActivity,
    meta_file: SubagentMetaFile,
}

#[derive(Debug)]
struct SubagentActivity {
    usage: UsageLedger,
    model: Option<String>,
    started_at: Option<EpochMillis>,
    last_activity_at: Option<EpochMillis>,
    has_ended_turn: bool,
    spawn_tool_use_ids: Vec<String>,
    pending_calls: PendingToolCalls,
    chat: ChatTail,
    skipped_lines: usize,
}

impl Default for SubagentActivity {
    fn default() -> Self {
        Self {
            usage: UsageLedger::default(),
            model: None,
            started_at: None,
            last_activity_at: None,
            has_ended_turn: false,
            spawn_tool_use_ids: Vec::new(),
            pending_calls: PendingToolCalls::default(),
            chat: ChatTail::for_subagent(),
            skipped_lines: 0,
        }
    }
}

pub(super) fn is_spawn_tool(tool_name: &str) -> bool {
    SPAWN_TOOL_NAMES.contains(&tool_name)
}

impl SessionSubagents {
    pub(super) fn of_session_transcript(session_transcript: &Path) -> Self {
        Self {
            subagents_dir: layout::subagents_dir(session_transcript),
            tracked_by_agent_id: HashMap::new(),
        }
    }

    /// Picks up new subagents, reads what every transcript appended and rereads meta files
    /// that changed.
    pub(super) fn read_appended(&mut self) -> anyhow::Result<()> {
        let transcripts = self.list_transcripts()?;
        for (agent_id, path) in &transcripts {
            let tracked = self
                .tracked_by_agent_id
                .entry(agent_id.clone())
                .or_insert_with(|| TrackedSubagent::new(path.clone()));
            match tracked.follower.read_appended(&mut tracked.activity) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("reading subagent transcript {}", path.display())
                    });
                }
            }
            tracked.meta_file.reload_if_changed()?;
        }
        self.tracked_by_agent_id
            .retain(|agent_id, _| transcripts.contains_key(agent_id));
        Ok(())
    }

    pub(super) fn totals(&self) -> UsageTotals {
        let mut totals = UsageTotals::default();
        for tracked in self.tracked_by_agent_id.values() {
            totals.add(tracked.activity.usage.totals());
        }
        totals
    }

    /// Tool calls without a result in subagents that are still running, spawning calls
    /// excluded, each labelled with the subagent that made it.
    pub(super) fn pending_requests(&self, process_started_at: EpochMillis) -> Vec<PendingRequest> {
        let mut requests = Vec::new();
        for (agent_id, tracked) in &self.tracked_by_agent_id {
            if !tracked.is_running(process_started_at) {
                continue;
            }
            let name = tracked
                .meta_file
                .meta()
                .agent_type
                .clone()
                .filter(|agent_type| !agent_type.is_empty())
                .unwrap_or_else(|| agent_id.clone());
            requests.extend(
                tracked
                    .activity
                    .pending_calls
                    .requests(&RequestOrigin::Subagent { name }),
            );
        }
        requests
    }

    /// How many transcript lines of all subagents could not be parsed.
    pub(super) fn skipped_lines(&self) -> usize {
        self.tracked_by_agent_id
            .values()
            .map(|tracked| tracked.activity.skipped_lines)
            .sum()
    }

    /// Every subagent in spawn order, each followed by the ones it spawned. Subagents run
    /// inside the session's process, so none still runs whose last activity predates the
    /// process start.
    pub(super) fn subagents(&self, process_started_at: EpochMillis) -> Vec<Subagent> {
        let subagents = self
            .tracked_by_agent_id
            .iter()
            .map(|(agent_id, tracked)| {
                let meta = tracked.meta_file.meta();
                let usage = tracked.activity.usage.totals();
                Subagent {
                    agent_id: agent_id.clone(),
                    agent_type: meta.agent_type.clone().unwrap_or_default(),
                    description: meta.description.clone(),
                    model: tracked
                        .activity
                        .model
                        .clone()
                        .or_else(|| meta.requested_model().map(str::to_owned)),
                    is_running: tracked.is_running(process_started_at),
                    parent_agent_id: self.parent_of(agent_id, tracked),
                    tokens: usage.tokens(),
                    estimated_cost_usd: usage.estimated_cost_usd(),
                    started_at: tracked.activity.started_at,
                    last_activity_at: tracked.activity.last_activity_at,
                    recent_chat: tracked.activity.chat.log(),
                }
            })
            .collect();
        in_spawn_order(subagents)
    }

    /// Meta files of older Claude Code versions name no parent; then a nested subagent's
    /// parent is the subagent whose transcript holds the spawning tool call. The search skips
    /// first-level subagents because a fork's transcript opens with a copy of the main
    /// thread, spawning calls included.
    fn parent_of(&self, agent_id: &str, subagent: &TrackedSubagent) -> Option<String> {
        let meta = subagent.meta_file.meta();
        if let Some(parent_agent_id) = &meta.parent_agent_id {
            return Some(parent_agent_id.clone());
        }
        if meta.spawn_depth <= 1 {
            return None;
        }
        let tool_use_id = meta.tool_use_id.as_deref()?;
        self.tracked_by_agent_id
            .iter()
            .filter(|(candidate_id, _)| candidate_id.as_str() != agent_id)
            .find(|(_, candidate)| {
                candidate
                    .activity
                    .spawn_tool_use_ids
                    .iter()
                    .any(|spawned| spawned == tool_use_id)
            })
            .map(|(candidate_id, _)| candidate_id.clone())
    }

    fn list_transcripts(&self) -> anyhow::Result<HashMap<String, PathBuf>> {
        let listing_context = || format!("listing {}", self.subagents_dir.display());
        let Some(entries) = read_dir_if_present(&self.subagents_dir)? else {
            return Ok(HashMap::new());
        };
        let mut transcripts = HashMap::new();
        for entry in entries {
            let path = entry.with_context(listing_context)?.path();
            if let Some(agent_id) = layout::subagent_id_of_transcript(&path) {
                transcripts.insert(agent_id, path);
            }
        }
        Ok(transcripts)
    }
}

impl TrackedSubagent {
    fn new(transcript: PathBuf) -> Self {
        Self {
            meta_file: SubagentMetaFile::new(transcript.with_extension(META_FILE_EXTENSION)),
            follower: JsonlFollower::new(transcript),
            activity: SubagentActivity::default(),
        }
    }

    /// `finished` is never written as `false`, so a missing flag alone is no proof of
    /// running: an idle teammate has ended its turn, and a subagent from an earlier process
    /// of a resumed session never got the flag.
    fn is_running(&self, process_started_at: EpochMillis) -> bool {
        let meta = self.meta_file.meta();
        if meta.finished || meta.stopped_by_user || self.activity.has_ended_turn {
            return false;
        }
        self.activity
            .last_activity_at
            .is_none_or(|last_activity_at| last_activity_at >= process_started_at)
    }
}

impl SubagentActivity {
    fn apply_reply(&mut self, message: &AssistantMessage, cwd: Option<&str>) {
        if let Some(model) = message.model.as_deref()
            && self.model.as_deref() != Some(model)
        {
            self.model = Some(model.to_owned());
        }
        if let Some(tokens) = message.tokens() {
            self.usage.record(
                message.id.as_deref(),
                self.model.as_deref().unwrap_or_default(),
                tokens,
            );
        }
        self.has_ended_turn = message.stop_reason.as_deref() == Some(END_TURN_STOP_REASON);
        let reply_id = message.id.as_deref();
        for block in message.blocks() {
            match block.kind {
                BlockKind::Text => {
                    if let Some(text) = block.text.as_deref().map(str::trim)
                        && !text.is_empty()
                    {
                        self.chat.add_reply_text(reply_id, text);
                    }
                }
                BlockKind::ToolUse => self.apply_tool_call(&block, cwd),
                _ => {}
            }
        }
    }

    fn apply_tool_call(&mut self, block: &AssistantBlock, cwd: Option<&str>) {
        let (Some(id), Some(name)) = (block.id.as_deref(), block.name.as_deref()) else {
            return;
        };
        let description = describe_tool_call(name, block.first_string_input(&TOOL_ARGUMENT_KEYS));
        self.chat.add_tool_call(&description.full);
        if is_spawn_tool(name) {
            self.spawn_tool_use_ids.push(id.to_owned());
        }
        let request = capture_request(&ToolCall {
            id,
            name,
            input_json: block.input_json(),
            cwd,
        });
        self.pending_calls.record_call(request, None);
    }

    fn apply_user_line(&mut self, line: &TranscriptLine) {
        self.has_ended_turn = false;
        let Some(content) = line.user_message().and_then(|message| message.content()) else {
            return;
        };
        if let UserContent::Blocks(blocks) = &content {
            for answered_id in tool_result_ids(blocks) {
                self.pending_calls.answer(answered_id);
            }
        }
        if line.is_meta {
            return;
        }
        if let Some(prompt) = typed_text(&content) {
            self.chat.add_prompt(&prompt);
        }
    }
}

impl LineSink for SubagentActivity {
    fn apply_line(&mut self, line: &[u8]) {
        if line.trim_ascii().is_empty() {
            return;
        }
        let Some(line) = TranscriptLine::parse(line) else {
            self.skipped_lines += 1;
            return;
        };
        if let Some(timestamp) = line.timestamp.as_deref().and_then(parse_utc_timestamp) {
            self.started_at.get_or_insert(timestamp);
            self.last_activity_at = self.last_activity_at.max(Some(timestamp));
        }
        match line.kind {
            LineKind::User => self.apply_user_line(&line),
            LineKind::Assistant => {
                if let Some(message) = line
                    .assistant_message()
                    .filter(|message| !message.is_synthetic())
                {
                    self.apply_reply(&message, line.cwd.as_deref());
                }
            }
            _ => {}
        }
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::model::ChatRole;
    use crate::provider::claude::chat::SUBAGENT_CHAT_ENTRIES_KEPT;
    use crate::provider::claude::test_lines::{append, jsonl};

    const HAIKU: &str = "claude-haiku-5-5";

    struct SubagentsFixture {
        directory: tempfile::TempDir,
    }

    impl SubagentsFixture {
        fn new() -> Self {
            let directory = tempfile::tempdir().expect("temp dir");
            std::fs::create_dir_all(directory.path().join("s-1/subagents")).expect("subagents dir");
            Self { directory }
        }

        fn tracker(&self) -> SessionSubagents {
            SessionSubagents::of_session_transcript(&self.directory.path().join("s-1.jsonl"))
        }

        fn path_of(&self, file_name: &str) -> PathBuf {
            self.directory.path().join("s-1/subagents").join(file_name)
        }

        fn write_meta(&self, agent_id: &str, meta: serde_json::Value) {
            std::fs::write(
                self.path_of(&format!("agent-{agent_id}.meta.json")),
                meta.to_string(),
            )
            .expect("write meta");
        }

        fn append(&self, agent_id: &str, lines: &[String]) {
            append(
                &self.path_of(&format!("agent-{agent_id}.jsonl")),
                &lines.concat(),
            );
        }

        /// A subagent the main thread spawned with the `tool_use_id` call, which has received
        /// its prompt.
        fn start(&self, agent_id: &str, tool_use_id: &str, timestamp: &str) {
            self.write_meta(
                agent_id,
                json!({"agentType": "Explore", "toolUseId": tool_use_id, "spawnDepth": 1}),
            );
            self.append(agent_id, &[prompt_at(timestamp)]);
        }

        /// Like [`Self::start`] for a subagent another subagent spawned, in the meta format
        /// of Claude Code versions that did not record the parent.
        fn start_nested(&self, agent_id: &str, tool_use_id: &str, timestamp: &str) {
            self.write_meta(
                agent_id,
                json!({"agentType": "Explore", "toolUseId": tool_use_id, "spawnDepth": 2}),
            );
            self.append(agent_id, &[prompt_at(timestamp)]);
        }
    }

    fn prompt_at(timestamp: &str) -> String {
        jsonl(json!({
            "type": "user", "isSidechain": true, "timestamp": timestamp,
            "message": {"role": "user", "content": "look around"},
        }))
    }

    fn reply_at(timestamp: &str, stop_reason: &str, block: serde_json::Value) -> String {
        jsonl(json!({
            "type": "assistant", "isSidechain": true, "timestamp": timestamp,
            "message": {
                "id": format!("msg-{timestamp}"), "model": HAIKU, "stop_reason": stop_reason,
                "content": [block], "usage": {"input_tokens": 100, "output_tokens": 10},
            },
        }))
    }

    fn spawn_call_at(timestamp: &str, tool_use_id: &str) -> String {
        reply_at(
            timestamp,
            "tool_use",
            json!({"type": "tool_use", "id": tool_use_id, "name": "Agent",
                   "input": {"description": "dig deeper", "prompt": "..."}}),
        )
    }

    fn final_reply_at(timestamp: &str) -> String {
        reply_at(
            timestamp,
            END_TURN_STOP_REASON,
            json!({"type": "text", "text": "done"}),
        )
    }

    fn time(timestamp: &str) -> EpochMillis {
        parse_utc_timestamp(timestamp).expect("valid timestamp")
    }

    fn read(tracker: &mut SessionSubagents) -> Vec<Subagent> {
        tracker.read_appended().expect("read subagents");
        tracker.subagents(EpochMillis(0))
    }

    fn ids(subagents: &[Subagent]) -> Vec<&str> {
        subagents
            .iter()
            .map(|subagent| subagent.agent_id.as_str())
            .collect()
    }

    fn by_id<'a>(subagents: &'a [Subagent], agent_id: &str) -> &'a Subagent {
        subagents
            .iter()
            .find(|subagent| subagent.agent_id == agent_id)
            .expect("subagent listed")
    }

    #[test]
    fn subagent_fields_come_from_meta_and_transcript() {
        let fixture = SubagentsFixture::new();
        fixture.write_meta(
            "a1",
            json!({"agentType": "web-fetch", "description": "Read a page", "model": "sonnet",
                   "toolUseId": "toolu_1", "spawnDepth": 1}),
        );
        fixture.append(
            "a1",
            &[
                prompt_at("2026-12-07T10:00:00.000Z"),
                final_reply_at("2026-12-07T10:00:05.250Z"),
            ],
        );

        let subagents = read(&mut fixture.tracker());

        let subagent = &subagents[0];
        assert_eq!(subagent.agent_id, "a1");
        assert_eq!(subagent.agent_type, "web-fetch");
        assert_eq!(subagent.description.as_deref(), Some("Read a page"));
        assert_eq!(
            subagent.model.as_deref(),
            Some(HAIKU),
            "the replying model wins"
        );
        assert_eq!(subagent.parent_agent_id, None);
        assert_eq!(subagent.tokens.total(), 110);
        assert!(subagent.estimated_cost_usd.is_some());
        assert_eq!(subagent.started_at, Some(time("2026-12-07T10:00:00.000Z")));
        assert_eq!(
            subagent.last_activity_at,
            Some(time("2026-12-07T10:00:05.250Z"))
        );
    }

    #[test]
    fn the_requested_model_stands_in_until_the_first_reply() {
        let fixture = SubagentsFixture::new();
        fixture.write_meta("a1", json!({"agentType": "Plan", "model": "opus"}));
        fixture.write_meta("a2", json!({"agentType": "Plan", "model": "inherit"}));
        fixture.append("a1", &[prompt_at("2026-12-07T10:00:00Z")]);
        fixture.append("a2", &[prompt_at("2026-12-07T10:00:01Z")]);

        let subagents = read(&mut fixture.tracker());

        assert_eq!(by_id(&subagents, "a1").model.as_deref(), Some("opus"));
        assert_eq!(by_id(&subagents, "a2").model, None);
    }

    #[test]
    fn tokens_of_every_subagent_transcript_add_up() {
        let fixture = SubagentsFixture::new();
        let reply = final_reply_at("2026-12-07T10:00:00Z");
        fixture.append("a1", &[reply.clone(), reply]);
        fixture.append("b2", &[final_reply_at("2026-12-07T10:00:01Z")]);
        let mut tracker = fixture.tracker();

        tracker.read_appended().expect("read subagents");

        assert_eq!(tracker.totals().tokens().total(), 220);
        assert!(tracker.totals().estimated_cost_usd().is_some());
    }

    #[test]
    fn the_parent_comes_from_the_meta_file_or_else_from_the_spawning_tool_call() {
        let fixture = SubagentsFixture::new();
        fixture.start("parent", "toolu_main", "2026-12-07T10:00:00Z");
        fixture.append(
            "parent",
            &[
                spawn_call_at("2026-12-07T10:00:01Z", "toolu_named"),
                spawn_call_at("2026-12-07T10:00:02Z", "toolu_searched"),
            ],
        );
        fixture.write_meta(
            "named",
            json!({"agentType": "Explore", "toolUseId": "toolu_named", "spawnDepth": 2,
                   "parentAgentId": "parent"}),
        );
        fixture.append("named", &[prompt_at("2026-12-07T10:00:03Z")]);
        fixture.start_nested("searched", "toolu_searched", "2026-12-07T10:00:04Z");

        let subagents = read(&mut fixture.tracker());

        assert_eq!(by_id(&subagents, "parent").parent_agent_id, None);
        assert_eq!(
            by_id(&subagents, "named").parent_agent_id.as_deref(),
            Some("parent")
        );
        assert_eq!(
            by_id(&subagents, "searched").parent_agent_id.as_deref(),
            Some("parent")
        );
    }

    #[test]
    fn nested_subagents_follow_their_parent_in_spawn_order() {
        let fixture = SubagentsFixture::new();
        fixture.start("first", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.start("second", "toolu_2", "2026-12-07T10:00:01Z");
        fixture.append(
            "first",
            &[
                spawn_call_at("2026-12-07T10:00:02Z", "toolu_1a"),
                spawn_call_at("2026-12-07T10:00:04Z", "toolu_1b"),
            ],
        );
        fixture.start_nested("first-b", "toolu_1b", "2026-12-07T10:00:05Z");
        fixture.start_nested("first-a", "toolu_1a", "2026-12-07T10:00:03Z");
        fixture.append(
            "first-a",
            &[spawn_call_at("2026-12-07T10:00:06Z", "toolu_1a1")],
        );
        fixture.start_nested("first-a-1", "toolu_1a1", "2026-12-07T10:00:07Z");
        fixture.write_meta(
            "orphan",
            json!({"agentType": "Explore", "parentAgentId": "gone"}),
        );
        fixture.append("orphan", &[prompt_at("2026-12-07T10:00:08Z")]);

        let subagents = read(&mut fixture.tracker());

        assert_eq!(
            ids(&subagents),
            [
                "first",
                "first-a",
                "first-a-1",
                "first-b",
                "second",
                "orphan"
            ]
        );
    }

    #[test]
    fn a_fork_holding_the_main_thread_spawn_calls_is_nobodys_parent() {
        let fixture = SubagentsFixture::new();
        fixture.start("explorer", "toolu_explorer", "2026-12-07T10:00:00Z");
        fixture.write_meta(
            "fork",
            json!({"agentType": "fork", "isFork": true, "toolUseId": "toolu_fork", "spawnDepth": 1}),
        );
        fixture.append(
            "fork",
            &[
                spawn_call_at("2026-12-07T09:59:00Z", "toolu_explorer"),
                spawn_call_at("2026-12-07T10:00:01Z", "toolu_fork"),
                prompt_at("2026-12-07T10:00:02Z"),
            ],
        );

        let subagents = read(&mut fixture.tracker());

        assert_eq!(by_id(&subagents, "explorer").parent_agent_id, None);
        assert_eq!(by_id(&subagents, "fork").parent_agent_id, None);
    }

    #[test]
    fn a_parent_cycle_still_lists_every_subagent() {
        let fixture = SubagentsFixture::new();
        fixture.write_meta("x", json!({"agentType": "Explore", "parentAgentId": "y"}));
        fixture.write_meta("y", json!({"agentType": "Explore", "parentAgentId": "x"}));
        fixture.append("x", &[prompt_at("2026-12-07T10:00:00Z")]);
        fixture.append("y", &[prompt_at("2026-12-07T10:00:01Z")]);

        let subagents = read(&mut fixture.tracker());

        assert_eq!(ids(&subagents), ["x", "y"]);
    }

    #[test]
    fn a_subagent_without_the_finished_flag_mid_turn_is_running() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.append(
            "a1",
            &[reply_at(
                "2026-12-07T10:00:01Z",
                "tool_use",
                json!({"type": "tool_use", "id": "toolu_x", "name": "Bash", "input": {}}),
            )],
        );

        let subagents = read(&mut fixture.tracker());

        assert!(subagents[0].is_running);
    }

    fn bash_call_at(timestamp: &str, tool_use_id: &str) -> String {
        reply_at(
            timestamp,
            "tool_use",
            json!({"type": "tool_use", "id": tool_use_id, "name": "Bash",
                   "input": {"command": "ls"}}),
        )
    }

    fn result_of(tool_use_id: &str) -> String {
        jsonl(json!({
            "type": "user", "isSidechain": true,
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": tool_use_id, "content": "ok"}
            ]},
        }))
    }

    #[test]
    fn a_running_subagents_unanswered_call_is_a_request_labelled_with_its_name() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.append("a1", &[bash_call_at("2026-12-07T10:00:01Z", "toolu_x")]);
        let mut tracker = fixture.tracker();
        tracker.read_appended().expect("read subagents");

        let requests = tracker.pending_requests(EpochMillis(0));

        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].tool_use_id, "toolu_x");
        assert_eq!(
            requests[0].origin,
            RequestOrigin::Subagent {
                name: "Explore".into()
            }
        );
    }

    #[test]
    fn a_subagents_answered_and_spawning_calls_are_not_requests() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.append(
            "a1",
            &[
                bash_call_at("2026-12-07T10:00:01Z", "toolu_x"),
                result_of("toolu_x"),
                spawn_call_at("2026-12-07T10:00:02Z", "toolu_y"),
            ],
        );
        let mut tracker = fixture.tracker();
        tracker.read_appended().expect("read subagents");

        assert_eq!(tracker.pending_requests(EpochMillis(0)), vec![]);
    }

    #[test]
    fn a_finished_subagents_calls_are_not_requests() {
        let fixture = SubagentsFixture::new();
        fixture.write_meta("a1", json!({"agentType": "Explore", "finished": true}));
        fixture.append(
            "a1",
            &[
                prompt_at("2026-12-07T10:00:00Z"),
                bash_call_at("2026-12-07T10:00:01Z", "toolu_x"),
            ],
        );
        let mut tracker = fixture.tracker();
        tracker.read_appended().expect("read subagents");

        assert_eq!(tracker.pending_requests(EpochMillis(0)), vec![]);
    }

    #[test]
    fn finished_stopped_and_idle_subagents_are_not_running() {
        let fixture = SubagentsFixture::new();
        fixture.write_meta(
            "finished",
            json!({"agentType": "Explore", "finished": true}),
        );
        fixture.write_meta(
            "stopped",
            json!({"agentType": "Explore", "stoppedByUser": true}),
        );
        fixture.write_meta(
            "idle-teammate",
            json!({"agentType": "reviewer", "taskKind": "in_process_teammate", "spawnDepth": 0}),
        );
        for agent_id in ["finished", "stopped"] {
            fixture.append(agent_id, &[prompt_at("2026-12-07T10:00:00Z")]);
        }
        fixture.append(
            "idle-teammate",
            &[
                prompt_at("2026-12-07T10:00:00Z"),
                final_reply_at("2026-12-07T10:00:01Z"),
            ],
        );

        let subagents = read(&mut fixture.tracker());

        assert_eq!(subagents.len(), 3);
        assert!(
            subagents.iter().all(|subagent| !subagent.is_running),
            "{subagents:?}"
        );
    }

    #[test]
    fn a_teammate_that_gets_a_new_message_runs_again() {
        let fixture = SubagentsFixture::new();
        fixture.write_meta("mate", json!({"agentType": "reviewer", "spawnDepth": 0}));
        fixture.append(
            "mate",
            &[
                prompt_at("2026-12-07T10:00:00Z"),
                final_reply_at("2026-12-07T10:00:01Z"),
            ],
        );
        let mut tracker = fixture.tracker();
        assert!(!read(&mut tracker)[0].is_running);

        fixture.append("mate", &[prompt_at("2026-12-07T10:05:00Z")]);

        assert!(read(&mut tracker)[0].is_running);
    }

    #[test]
    fn a_subagent_last_active_before_the_process_started_is_not_running() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        let mut tracker = fixture.tracker();
        tracker.read_appended().expect("read subagents");

        let resumed = tracker.subagents(time("2026-12-07T11:00:00Z"));
        let original = tracker.subagents(time("2026-12-07T09:00:00Z"));

        assert!(!resumed[0].is_running);
        assert!(original[0].is_running);
    }

    #[test]
    fn a_subagent_appears_runs_and_later_finishes() {
        let fixture = SubagentsFixture::new();
        let mut tracker = fixture.tracker();
        assert!(read(&mut tracker).is_empty());

        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        let started = read(&mut tracker);
        assert_eq!(ids(&started), ["a1"]);
        assert!(started[0].is_running);
        assert_eq!(started[0].tokens.total(), 0);

        fixture.append("a1", &[final_reply_at("2026-12-07T10:01:00Z")]);
        fixture.write_meta(
            "a1",
            json!({"agentType": "Explore", "toolUseId": "toolu_1", "finished": true}),
        );
        let finished = read(&mut tracker);
        assert!(!finished[0].is_running);
        assert_eq!(finished[0].tokens.total(), 110);
        assert_eq!(
            finished[0].last_activity_at,
            Some(time("2026-12-07T10:01:00Z"))
        );
    }

    #[test]
    fn a_deleted_subagent_transcript_is_forgotten() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        let mut tracker = fixture.tracker();
        assert_eq!(read(&mut tracker).len(), 1);

        std::fs::remove_file(fixture.path_of("agent-a1.jsonl")).expect("delete transcript");

        assert!(read(&mut tracker).is_empty());
        assert_eq!(tracker.totals().tokens().total(), 0);
    }

    #[test]
    fn files_that_are_not_subagent_transcripts_are_ignored() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        for ignored in ["notes.jsonl", "agent-a2.txt", "agent-a3.meta.json"] {
            std::fs::write(fixture.path_of(ignored), "{}\n").expect("write file");
        }

        let subagents = read(&mut fixture.tracker());

        assert_eq!(ids(&subagents), ["a1"]);
    }

    #[test]
    fn a_missing_subagents_directory_means_no_subagents() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut tracker =
            SessionSubagents::of_session_transcript(&directory.path().join("s-1.jsonl"));

        assert!(read(&mut tracker).is_empty());
    }

    #[test]
    fn an_unreadable_subagent_transcript_is_an_error_naming_the_file() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        std::fs::set_permissions(
            fixture.path_of("agent-a1.jsonl"),
            std::fs::Permissions::from_mode(0o000),
        )
        .expect("make transcript unreadable");

        let error = fixture
            .tracker()
            .read_appended()
            .expect_err("transcript is unreadable");

        assert!(
            error
                .to_string()
                .starts_with("reading subagent transcript "),
            "{error:#}"
        );
        assert!(error.to_string().ends_with("agent-a1.jsonl"), "{error:#}");
    }

    #[test]
    fn the_model_of_the_latest_reply_is_the_one_shown() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.append("a1", &[final_reply_at("2026-12-07T10:00:01Z")]);
        let other_model_reply = jsonl(json!({
            "type": "assistant", "timestamp": "2026-12-07T10:00:02Z",
            "message": {
                "id": "msg-other", "model": "claude-opus-5-5", "stop_reason": "tool_use",
                "content": [{"type": "text", "text": "hm"}],
                "usage": {"input_tokens": 1, "output_tokens": 1},
            },
        }));
        fixture.append("a1", &[other_model_reply]);

        let subagents = read(&mut fixture.tracker());

        assert_eq!(subagents[0].model.as_deref(), Some("claude-opus-5-5"));
    }

    #[test]
    fn a_synthetic_reply_does_not_count_or_end_the_turn() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.append(
            "a1",
            &[jsonl(json!({
                "type": "assistant", "timestamp": "2026-12-07T10:00:01Z",
                "message": {
                    "id": "msg-synthetic", "model": "<synthetic>", "stop_reason": "end_turn",
                    "content": [{"type": "text", "text": "No response requested."}],
                    "usage": {"input_tokens": 500, "output_tokens": 50},
                },
            }))],
        );

        let subagents = read(&mut fixture.tracker());

        assert_eq!(subagents[0].tokens.total(), 0);
        assert!(subagents[0].is_running);
    }

    #[test]
    fn a_reply_without_a_stop_reason_does_not_end_the_turn() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.append("a1", &[final_reply_at("2026-12-07T10:00:01Z")]);
        fixture.append(
            "a1",
            &[jsonl(json!({
                "type": "assistant", "timestamp": "2026-12-07T10:00:02Z",
                "message": {
                    "id": "msg-streaming", "model": HAIKU,
                    "content": [{"type": "text", "text": "more"}],
                },
            }))],
        );

        let subagents = read(&mut fixture.tracker());

        assert!(subagents[0].is_running);
    }

    #[test]
    fn a_tool_call_without_an_id_is_not_a_request() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.append(
            "a1",
            &[reply_at(
                "2026-12-07T10:00:01Z",
                "tool_use",
                json!({"type": "tool_use", "name": "Bash", "input": {"command": "ls"}}),
            )],
        );
        let mut tracker = fixture.tracker();
        tracker.read_appended().expect("read subagents");

        assert_eq!(tracker.pending_requests(EpochMillis(0)), vec![]);
    }

    #[test]
    fn a_subagent_request_carries_the_working_directory_of_its_transcript() {
        let fixture = SubagentsFixture::new();
        fixture.start("a1", "toolu_1", "2026-12-07T10:00:00Z");
        fixture.append(
            "a1",
            &[jsonl(json!({
                "type": "assistant", "cwd": "/work/app", "timestamp": "2026-12-07T10:00:01Z",
                "message": {
                    "id": "msg-1", "model": HAIKU, "stop_reason": "tool_use",
                    "content": [{"type": "tool_use", "id": "toolu_x", "name": "Bash",
                                 "input": {"command": "ls"}}],
                },
            }))],
        );
        let mut tracker = fixture.tracker();
        tracker.read_appended().expect("read subagents");

        let requests = tracker.pending_requests(EpochMillis(0));

        assert_eq!(
            requests[0].detail,
            crate::pending_request::RequestDetail::Command {
                text: "ls".into(),
                cwd: Some("/work/app".into())
            }
        );
    }

    #[test]
    fn a_subagent_without_an_agent_type_is_labelled_with_its_id() {
        let fixture = SubagentsFixture::new();
        fixture.append("a1", &[bash_call_at("2026-12-07T10:00:01Z", "toolu_x")]);
        let mut tracker = fixture.tracker();
        tracker.read_appended().expect("read subagents");

        let requests = tracker.pending_requests(EpochMillis(0));

        assert_eq!(
            requests[0].origin,
            RequestOrigin::Subagent { name: "a1".into() }
        );
    }

    fn chat_of_only_subagent(fixture: &SubagentsFixture) -> Vec<(ChatRole, String)> {
        read(&mut fixture.tracker())[0]
            .recent_chat
            .entries
            .iter()
            .map(|entry| (entry.role, entry.text.clone()))
            .collect()
    }

    fn omitted_of_only_subagent(fixture: &SubagentsFixture) -> usize {
        read(&mut fixture.tracker())[0].recent_chat.omitted
    }

    #[test]
    fn a_subagents_chat_holds_its_prompt_replies_and_tool_calls_in_order() {
        let fixture = SubagentsFixture::new();
        let tool_result = jsonl(json!({
            "type": "user", "isSidechain": true, "timestamp": "2026-12-07T10:00:03Z",
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "src/main.rs"}
            ]},
        }));
        fixture.append(
            "a1",
            &[
                prompt_at("2026-12-07T10:00:00Z"),
                reply_at(
                    "2026-12-07T10:00:01Z",
                    "tool_use",
                    json!({"type": "text", "text": "Looking."}),
                ),
                reply_at(
                    "2026-12-07T10:00:02Z",
                    "tool_use",
                    json!({"type": "tool_use", "id": "toolu_1", "name": "Read",
                           "input": {"file_path": "src/main.rs"}}),
                ),
                tool_result,
                final_reply_at("2026-12-07T10:00:04Z"),
            ],
        );

        let chat = chat_of_only_subagent(&fixture);

        assert_eq!(
            chat,
            [
                (ChatRole::User, "look around".to_owned()),
                (ChatRole::Assistant, "Looking.".to_owned()),
                (ChatRole::Tool, "Read src/main.rs".to_owned()),
                (ChatRole::Assistant, "done".to_owned()),
            ]
        );
    }

    #[test]
    fn a_subagents_chat_keeps_a_tool_calls_whole_multi_line_argument() {
        let fixture = SubagentsFixture::new();
        fixture.append(
            "a1",
            &[
                prompt_at("2026-12-07T10:00:00Z"),
                reply_at(
                    "2026-12-07T10:00:01Z",
                    "tool_use",
                    json!({"type": "tool_use", "id": "toolu_1", "name": "Bash",
                           "input": {"command": "cd /repo/service\ncargo test"}}),
                ),
            ],
        );

        let chat = chat_of_only_subagent(&fixture);

        assert_eq!(
            chat[1],
            (
                ChatRole::Tool,
                "Bash cd /repo/service\ncargo test".to_owned()
            )
        );
    }

    #[test]
    fn a_subagents_chat_keeps_its_prompt_and_the_latest_entries() {
        let fixture = SubagentsFixture::new();
        let mut lines = vec![prompt_at("2026-12-07T09:59:59Z")];
        lines.extend((0..SUBAGENT_CHAT_ENTRIES_KEPT + 5).map(|index| {
            reply_at(
                &format!("2026-12-07T10:00:{index:02}Z"),
                "tool_use",
                json!({"type": "tool_use", "id": format!("toolu_{index}"), "name": "Bash",
                       "input": {"command": format!("step-{index}")}}),
            )
        }));
        fixture.append("a1", &lines);

        let chat = chat_of_only_subagent(&fixture);

        assert_eq!(chat.len(), SUBAGENT_CHAT_ENTRIES_KEPT);
        assert_eq!(chat[0], (ChatRole::User, "look around".to_owned()));
        assert_eq!(omitted_of_only_subagent(&fixture), 6);
        assert_eq!(chat[1].1, "Bash step-6");
        assert_eq!(chat[SUBAGENT_CHAT_ENTRIES_KEPT - 1].1, "Bash step-24");
    }

    #[test]
    fn a_subagents_chat_leaves_out_harness_text() {
        let fixture = SubagentsFixture::new();
        let reminder = jsonl(json!({
            "type": "user", "isSidechain": true, "timestamp": "2026-12-07T10:00:01Z",
            "message": {"role": "user", "content": "<system-reminder>be brief</system-reminder>"},
        }));
        fixture.append("a1", &[prompt_at("2026-12-07T10:00:00Z"), reminder]);

        let chat = chat_of_only_subagent(&fixture);

        assert_eq!(chat, [(ChatRole::User, "look around".to_owned())]);
    }
}
