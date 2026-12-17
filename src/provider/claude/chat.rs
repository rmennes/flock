use std::collections::VecDeque;

use crate::model::{ChatEntry, ChatRole};

use super::capped_text::CappedText;
use super::transcript_line::is_same_reply;

pub(crate) const CHAT_ENTRIES_KEPT: usize = 20;
pub(crate) const CHAT_ENTRY_MAX_BYTES: usize = 2 * 1024;
pub(crate) const TOOL_CALL_MAX_BYTES: usize = 1024;
pub(crate) const REPLY_TEXT_SEPARATOR: &str = "\n\n";
pub(crate) const LAST_ANSWER_MAX_BYTES: usize = 4 * 1024;

/// The latest prompts, reply texts and tool calls of a conversation, in transcript order.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct ChatTail {
    entries: VecDeque<TailEntry>,
    keeps_first_entry: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct TailEntry {
    role: ChatRole,
    reply_id: Option<String>,
    text: CappedText,
}

impl ChatTail {
    /// A tail that never drops its first entry, so a subagent's prompt stays visible while
    /// the entries between it and the latest ones are dropped.
    pub(crate) fn keeping_first_entry() -> Self {
        Self {
            keeps_first_entry: true,
            ..Self::default()
        }
    }

    pub(crate) fn entries(&self) -> Vec<ChatEntry> {
        self.entries
            .iter()
            .map(|entry| ChatEntry {
                role: entry.role,
                text: entry.text.as_str().to_owned(),
            })
            .collect()
    }

    pub(crate) fn add_prompt(&mut self, prompt: &str) {
        self.push(ChatRole::User, None, prompt);
    }

    pub(crate) fn add_tool_call(&mut self, description: &str) {
        self.push(ChatRole::Tool, None, description);
    }

    /// Text that directly follows text of the same reply joins its entry, even when Claude
    /// Code wrote the two on separate lines.
    pub(crate) fn add_reply_text(&mut self, reply_id: Option<&str>, text: &str) {
        let open_reply = self.entries.back_mut().filter(|entry| {
            entry.role == ChatRole::Assistant && is_same_reply(entry.reply_id.as_deref(), reply_id)
        });
        match open_reply {
            Some(entry) => {
                entry.text.push_str(REPLY_TEXT_SEPARATOR);
                entry.text.push_str(text);
            }
            None => self.push(ChatRole::Assistant, reply_id, text),
        }
    }

    fn push(&mut self, role: ChatRole, reply_id: Option<&str>, text: &str) {
        let max_bytes = match role {
            ChatRole::Tool => TOOL_CALL_MAX_BYTES,
            ChatRole::User | ChatRole::Assistant => CHAT_ENTRY_MAX_BYTES,
        };
        let mut capped = CappedText::new(max_bytes);
        capped.push_str(text);
        self.entries.push_back(TailEntry {
            role,
            reply_id: reply_id.map(str::to_owned),
            text: capped,
        });
        if self.entries.len() <= CHAT_ENTRIES_KEPT {
            return;
        }
        if self.keeps_first_entry {
            self.entries.remove(1);
        } else {
            self.entries.pop_front();
        }
    }
}
