use std::collections::VecDeque;

use crate::model::{ChatEntry, ChatLog, ChatRole};

use super::capped_text::CappedText;
use super::transcript_line::is_same_reply;

pub(crate) const SESSION_CHAT_ENTRIES_KEPT: usize = 11;
pub(crate) const SUBAGENT_CHAT_ENTRIES_KEPT: usize = 20;
pub(crate) const FULL_CHAT_ENTRIES_KEPT: usize = 3000;
pub(crate) const CHAT_ENTRY_MAX_BYTES: usize = 2 * 1024;
pub(crate) const TOOL_CALL_MAX_BYTES: usize = 1024;
pub(crate) const REPLY_TEXT_SEPARATOR: &str = "\n\n";
pub(crate) const LAST_ANSWER_MAX_BYTES: usize = 4 * 1024;

/// The first prompt and the latest prompts, reply texts and tool calls of a conversation, in
/// transcript order. Entries in between are dropped but still counted.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChatTail {
    entries: VecDeque<TailEntry>,
    entries_kept: usize,
    entries_added: usize,
}

impl Default for ChatTail {
    fn default() -> Self {
        Self::keeping(SESSION_CHAT_ENTRIES_KEPT)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct TailEntry {
    role: ChatRole,
    reply_id: Option<String>,
    text: CappedText,
}

impl ChatTail {
    pub(crate) fn for_subagent() -> Self {
        Self::keeping(SUBAGENT_CHAT_ENTRIES_KEPT)
    }

    pub(crate) fn for_full_history() -> Self {
        Self::keeping(FULL_CHAT_ENTRIES_KEPT)
    }

    fn keeping(entries_kept: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            entries_kept,
            entries_added: 0,
        }
    }

    pub(crate) fn log(&self) -> ChatLog {
        ChatLog {
            entries: self
                .entries
                .iter()
                .map(|entry| ChatEntry {
                    role: entry.role,
                    text: entry.text.as_str().to_owned(),
                })
                .collect(),
            omitted: self.entries_added - self.entries.len(),
        }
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
        self.entries_added += 1;
        if self.entries.len() > self.entries_kept {
            self.entries.remove(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(tail: &ChatTail) -> Vec<String> {
        tail.log()
            .entries
            .into_iter()
            .map(|entry| entry.text)
            .collect()
    }

    #[test]
    fn the_first_prompt_survives_when_more_than_the_cap_arrives() {
        let mut tail = ChatTail::default();
        for index in 0..SESSION_CHAT_ENTRIES_KEPT + 4 {
            tail.add_prompt(&format!("prompt {index}"));
        }

        let texts = texts(&tail);

        assert_eq!(texts.len(), SESSION_CHAT_ENTRIES_KEPT);
        assert_eq!(texts[0], "prompt 0");
        assert_eq!(texts[1], "prompt 5");
    }

    #[test]
    fn the_omitted_count_is_exact_for_a_session_and_a_subagent() {
        let mut session = ChatTail::default();
        let mut subagent = ChatTail::for_subagent();
        for index in 0..30 {
            session.add_tool_call(&format!("Bash {index}"));
            subagent.add_tool_call(&format!("Bash {index}"));
        }

        assert_eq!(session.log().omitted, 30 - SESSION_CHAT_ENTRIES_KEPT);
        assert_eq!(subagent.log().omitted, 30 - SUBAGENT_CHAT_ENTRIES_KEPT);
    }

    #[test]
    fn nothing_is_omitted_while_the_tail_has_room() {
        let mut tail = ChatTail::default();
        tail.add_prompt("ask");

        assert_eq!(tail.log().omitted, 0);
    }

    #[test]
    fn reply_text_joining_an_open_reply_does_not_count_as_a_new_message() {
        let mut tail = ChatTail::default();
        tail.add_prompt("ask");
        tail.add_reply_text(Some("msg_1"), "one");
        tail.add_reply_text(Some("msg_1"), "two");

        let log = tail.log();

        assert_eq!(log.total(), 2);
        assert_eq!(log.entries[1].text, "one\n\ntwo");
    }

    #[test]
    fn joined_reply_text_is_not_counted_after_entries_were_dropped() {
        let mut tail = ChatTail::default();
        for index in 0..SESSION_CHAT_ENTRIES_KEPT + 2 {
            tail.add_prompt(&format!("prompt {index}"));
        }
        tail.add_reply_text(Some("msg_1"), "one");
        tail.add_reply_text(Some("msg_1"), "two");

        assert_eq!(tail.log().total(), SESSION_CHAT_ENTRIES_KEPT + 3);
    }
}
