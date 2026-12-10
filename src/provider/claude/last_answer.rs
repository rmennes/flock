use super::capped_text::CappedText;
use super::chat::{LAST_ANSWER_MAX_BYTES, REPLY_TEXT_SEPARATOR};
use super::transcript_line::is_same_reply;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct LastAnswer {
    reply_id: Option<String>,
    text: CappedText,
}

impl Default for LastAnswer {
    fn default() -> Self {
        Self {
            reply_id: None,
            text: CappedText::new(LAST_ANSWER_MAX_BYTES),
        }
    }
}

impl LastAnswer {
    pub(super) fn text(&self) -> Option<&str> {
        Some(self.text.as_str()).filter(|text| !text.is_empty())
    }

    /// Text from another line of the same reply is appended; text from a new reply replaces
    /// the answer.
    pub(super) fn add_reply_text(&mut self, reply_id: Option<&str>, texts: &[&str]) {
        let is_same_reply = is_same_reply(self.reply_id.as_deref(), reply_id);
        if !is_same_reply {
            *self = Self {
                reply_id: reply_id.map(str::to_owned),
                ..Self::default()
            };
        }
        for text in texts {
            if !self.text.as_str().is_empty() {
                self.text.push_str(REPLY_TEXT_SEPARATOR);
            }
            self.text.push_str(text);
        }
    }
}
