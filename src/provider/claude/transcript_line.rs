//! The parts of a transcript line flock reads. Strings borrow from the line where they can,
//! and message bodies stay raw until a line's type shows they matter, so a pass over a large
//! transcript allocates little.

use std::borrow::Cow;
use std::collections::HashMap;

use serde::Deserialize;
use serde_json::value::RawValue;

use super::usage::ReplyTokens;

pub(crate) const SYNTHETIC_MODEL: &str = "<synthetic>";

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineKind {
    #[serde(rename = "user")]
    User,
    #[serde(rename = "assistant")]
    Assistant,
    #[serde(rename = "system")]
    System,
    #[serde(rename = "queue-operation")]
    QueueOperation,
    #[serde(rename = "custom-title")]
    CustomTitle,
    #[serde(rename = "ai-title")]
    AiTitle,
    #[serde(rename = "agent-name")]
    AgentName,
    #[serde(rename = "pr-link")]
    PrLink,
    #[serde(rename = "attachment")]
    Attachment,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockKind {
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "tool_use")]
    ToolUse,
    #[serde(rename = "tool_result")]
    ToolResult,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TranscriptLine<'a> {
    #[serde(rename = "type")]
    pub kind: LineKind,
    #[serde(borrow)]
    pub subtype: Option<Cow<'a, str>>,
    #[serde(default)]
    pub is_sidechain: bool,
    #[serde(default)]
    pub is_meta: bool,
    #[serde(default)]
    pub is_api_error_message: bool,
    #[serde(borrow)]
    pub cwd: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub version: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub git_branch: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub timestamp: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub message: Option<&'a RawValue>,
    #[serde(borrow)]
    pub operation: Option<Cow<'a, str>>,
    content: Option<&'a RawValue>,
    attachment: Option<&'a RawValue>,
    tool_use_result: Option<&'a RawValue>,
    pub custom_title: Option<String>,
    pub ai_title: Option<String>,
    pub agent_name: Option<String>,
    pub pr_url: Option<String>,
    pub compact_metadata: Option<CompactMetadata>,
}

impl<'a> TranscriptLine<'a> {
    pub(crate) fn parse(line: &'a [u8]) -> Option<Self> {
        serde_json::from_slice(line).ok()
    }

    pub(crate) fn assistant_message(&self) -> Option<AssistantMessage<'a>> {
        serde_json::from_str(self.message?.get()).ok()
    }

    /// The id of the background task or async agent this tool result started.
    pub(crate) fn started_background_task_id(&self) -> Option<String> {
        let result: BackgroundStart = serde_json::from_str(self.tool_use_result?.get()).ok()?;
        result
            .background_task_id
            .or(result.agent_id.filter(|_| result.is_async))
    }

    /// The plan file a plan-mode attachment names.
    pub(crate) fn plan_file_path(&self) -> Option<String> {
        let attachment: PlanModeAttachment = serde_json::from_str(self.attachment?.get()).ok()?;
        attachment
            .plan_file_path
            .filter(|_| attachment.kind == "plan_mode")
    }

    /// The text a queued message carries, such as a task notification.
    pub(crate) fn queued_text(&self) -> Option<String> {
        serde_json::from_str(self.content?.get()).ok()
    }

    pub(crate) fn user_message(&self) -> Option<UserMessage<'a>> {
        serde_json::from_str(self.message?.get()).ok()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanModeAttachment {
    #[serde(rename = "type", default)]
    kind: String,
    plan_file_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackgroundStart {
    background_task_id: Option<String>,
    agent_id: Option<String>,
    #[serde(default)]
    is_async: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompactMetadata {
    pub post_tokens: Option<u64>,
}

#[derive(Deserialize)]
pub(crate) struct AssistantMessage<'a> {
    #[serde(borrow)]
    pub id: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub model: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub stop_reason: Option<Cow<'a, str>>,
    usage: Option<RecordedUsage>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
}

impl<'a> AssistantMessage<'a> {
    pub(crate) fn is_synthetic(&self) -> bool {
        self.model.as_deref() == Some(SYNTHETIC_MODEL)
    }

    pub(crate) fn tokens(&self) -> Option<ReplyTokens> {
        self.usage.as_ref().map(RecordedUsage::reply_tokens)
    }

    pub(crate) fn blocks(&self) -> Vec<AssistantBlock<'a>> {
        self.content.and_then(parse_block_list).unwrap_or_default()
    }
}

#[derive(Deserialize)]
pub(crate) struct AssistantBlock<'a> {
    #[serde(rename = "type")]
    pub kind: BlockKind,
    #[serde(borrow)]
    pub text: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub id: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub name: Option<Cow<'a, str>>,
    #[serde(borrow)]
    input: Option<&'a RawValue>,
}

impl AssistantBlock<'_> {
    pub(crate) fn input_json(&self) -> Option<&str> {
        self.input.map(RawValue::get)
    }

    /// The first of `keys` that has a string value in the tool call's input, with that value.
    pub(crate) fn first_string_input(
        &self,
        keys: &[&'static str],
    ) -> Option<(&'static str, String)> {
        let fields: HashMap<Cow<'_, str>, &RawValue> =
            serde_json::from_str(self.input?.get()).ok()?;
        keys.iter().find_map(|key| {
            let value = serde_json::from_str(fields.get(*key)?.get()).ok()?;
            Some((*key, value))
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct UserMessage<'a> {
    #[serde(borrow)]
    content: Option<&'a RawValue>,
}

pub(crate) enum UserContent<'a> {
    Text(String),
    Blocks(Vec<UserBlock<'a>>),
}

#[derive(Deserialize)]
pub(crate) struct UserBlock<'a> {
    #[serde(rename = "type")]
    pub kind: BlockKind,
    #[serde(borrow)]
    pub text: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub tool_use_id: Option<Cow<'a, str>>,
    #[serde(default)]
    pub is_error: bool,
}

impl<'a> UserMessage<'a> {
    pub(crate) fn content(&self) -> Option<UserContent<'a>> {
        let raw = self.content?;
        if raw.get().starts_with('"') {
            return serde_json::from_str(raw.get()).ok().map(UserContent::Text);
        }
        parse_block_list(raw).map(UserContent::Blocks)
    }
}

fn parse_block_list<'a, Block: Deserialize<'a>>(raw: &'a RawValue) -> Option<Vec<Block>> {
    if !raw.get().starts_with('[') {
        return None;
    }
    serde_json::from_str(raw.get()).ok()
}

#[derive(Deserialize, Clone)]
struct RecordedUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_creation: Option<CacheCreation>,
}

#[derive(Deserialize, Clone)]
struct CacheCreation {
    ephemeral_5m_input_tokens: Option<u64>,
    ephemeral_1h_input_tokens: Option<u64>,
}

impl RecordedUsage {
    /// Cache writes without a TTL breakdown, and any part the breakdown leaves out, are
    /// counted as 5-minute writes, the API default.
    fn reply_tokens(&self) -> ReplyTokens {
        let cache_write_total = self.cache_creation_input_tokens.unwrap_or_default();
        let cache_write_1h = self
            .cache_creation
            .as_ref()
            .and_then(|breakdown| breakdown.ephemeral_1h_input_tokens)
            .unwrap_or_default();
        let cache_write_5m = self
            .cache_creation
            .as_ref()
            .and_then(|breakdown| breakdown.ephemeral_5m_input_tokens)
            .unwrap_or_default()
            .max(cache_write_total.saturating_sub(cache_write_1h));
        ReplyTokens {
            input: self.input_tokens.unwrap_or_default(),
            output: self.output_tokens.unwrap_or_default(),
            cache_read: self.cache_read_input_tokens.unwrap_or_default(),
            cache_write_5m,
            cache_write_1h,
        }
    }
}
/// Claude Code writes one reply over several lines that share its message id.
pub(crate) fn is_same_reply(current_id: Option<&str>, reply_id: Option<&str>) -> bool {
    current_id.is_some() && current_id == reply_id
}
