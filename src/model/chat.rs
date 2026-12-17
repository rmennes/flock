/// A conversation's first entry followed by its latest ones, oldest first. `omitted` counts
/// the entries dropped between the first and the rest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatLog {
    pub entries: Vec<ChatEntry>,
    pub omitted: usize,
}

impl ChatLog {
    pub fn total(&self) -> usize {
        self.entries.len() + self.omitted
    }

    /// The first entry and the latest `tail_len` ones, with everything between counted as
    /// omitted.
    pub fn collapsed(&self, tail_len: usize) -> Self {
        let Some((first, rest)) = self.entries.split_first() else {
            return self.clone();
        };
        let tail_start = rest.len().saturating_sub(tail_len);
        let kept_entries = std::iter::once(first).chain(&rest[tail_start..]).cloned();
        let entries: Vec<ChatEntry> = kept_entries.collect();
        Self {
            omitted: self.total() - entries.len(),
            entries,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEntry {
    pub role: ChatRole,
    /// For a tool call, the tool name and its first argument, such as `Edit src/main.rs`.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
    Tool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat_of(texts: &[&str], omitted: usize) -> ChatLog {
        ChatLog {
            entries: texts
                .iter()
                .map(|text| ChatEntry {
                    role: ChatRole::User,
                    text: (*text).to_owned(),
                })
                .collect(),
            omitted,
        }
    }

    fn texts_of(chat: &ChatLog) -> Vec<&str> {
        chat.entries
            .iter()
            .map(|entry| entry.text.as_str())
            .collect()
    }

    #[test]
    fn collapsing_keeps_the_first_entry_and_the_latest_ones_and_counts_the_rest() {
        let chat = chat_of(&["a", "b", "c", "d", "e"], 3);

        let collapsed = chat.collapsed(2);

        assert_eq!(texts_of(&collapsed), ["a", "d", "e"]);
        assert_eq!(collapsed.omitted, 5);
        assert_eq!(collapsed.total(), chat.total());
    }

    #[test]
    fn collapsing_a_short_chat_changes_nothing() {
        let chat = chat_of(&["a", "b", "c"], 0);

        assert_eq!(chat.collapsed(10), chat);
    }

    #[test]
    fn collapsing_an_empty_chat_changes_nothing() {
        assert_eq!(ChatLog::default().collapsed(10), ChatLog::default());
    }
}
