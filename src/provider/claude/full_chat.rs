use std::io;
use std::path::Path;

use crate::model::ChatLog;

use super::chat::ChatTail;
use super::jsonl_follower::JsonlFollower;
use super::transcript::TranscriptSummary;

/// Reads a whole transcript with the parser the live tail uses, so both count the same
/// entries. The log keeps the first entry and the newest ones up to the chat ceiling.
pub(crate) fn read_full_chat(path: &Path) -> io::Result<ChatLog> {
    let mut summary = TranscriptSummary::default();
    summary.chat = ChatTail::for_full_history();
    JsonlFollower::new(path.to_owned()).read_appended(&mut summary)?;
    Ok(summary.recent_chat())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::model::ChatRole;
    use crate::provider::claude::chat::FULL_CHAT_ENTRIES_KEPT;
    use crate::provider::claude::test_lines::{
        append, assistant_reply, text_block, usage_json, user_prompt,
    };
    use crate::provider::claude::transcript::TranscriptTail;

    const FIXTURE: &str =
        include_str!("../../../tests/fixtures/claude/transcripts/conversation.jsonl");

    fn transcript_with(directory: &tempfile::TempDir, text: &str) -> PathBuf {
        let path = directory.path().join("session.jsonl");
        append(&path, text);
        path
    }

    fn tail_total(path: &Path) -> usize {
        let mut tail = TranscriptTail::new(path.to_owned());
        tail.read_appended().expect("tail reads");
        tail.summary().recent_chat().total()
    }

    fn long_conversation(prompt_count: usize) -> String {
        (0..prompt_count)
            .map(|index| {
                user_prompt(&format!("prompt {index}"))
                    + &assistant_reply(
                        &format!("reply-{index}"),
                        "claude-opus-5-5",
                        usage_json(1, 1, 0, 0),
                        text_block(&format!("answer {index}")),
                    )
            })
            .collect()
    }

    #[test]
    fn the_loaded_history_has_as_many_entries_as_the_tail_counts_for_the_fixture() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_with(&directory, FIXTURE);

        let history = read_full_chat(&path).expect("history reads");

        assert_eq!(history.omitted, 0);
        assert_eq!(history.entries.len(), tail_total(&path));
    }

    #[test]
    fn the_loaded_history_has_as_many_entries_as_the_tail_counts_for_a_long_conversation() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = transcript_with(&directory, &long_conversation(40));

        let history = read_full_chat(&path).expect("history reads");

        assert!(tail_total(&path) > 11);
        assert_eq!(history.entries.len(), tail_total(&path));
    }

    #[test]
    fn a_history_beyond_the_ceiling_keeps_the_first_prompt_and_the_newest_entries() {
        let directory = tempfile::tempdir().expect("temp dir");
        let prompt_count = FULL_CHAT_ENTRIES_KEPT + 5;
        let path = transcript_with(&directory, &long_conversation(prompt_count));

        let history = read_full_chat(&path).expect("history reads");

        assert_eq!(history.entries.len(), FULL_CHAT_ENTRIES_KEPT);
        assert_eq!(history.total(), tail_total(&path));
        assert_eq!(history.entries[0].text, "prompt 0");
        let newest = history.entries.last().expect("entries");
        assert_eq!(newest.role, ChatRole::Assistant);
        assert_eq!(newest.text, format!("answer {}", prompt_count - 1));
    }

    #[test]
    fn a_missing_transcript_is_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");

        let error = read_full_chat(&directory.path().join("gone.jsonl")).expect_err("no file");

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
