use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Context;

use super::jsonl_follower::{JsonlFollower, LineSink};
use super::transcript_line::TranscriptLine;
use super::usage::{UsageLedger, UsageTotals};

const SUBAGENT_FILE_PREFIX: &str = "agent-";
const SUBAGENT_FILE_EXTENSION: &str = "jsonl";

/// Token usage of the subagents a session started. Claude Code writes each subagent's
/// transcript to `<session transcript without .jsonl>/subagents/agent-*.jsonl`.
#[derive(Debug)]
pub struct SubagentUsage {
    subagents_dir: PathBuf,
    transcripts: HashMap<PathBuf, SubagentTranscript>,
}

#[derive(Debug)]
struct SubagentTranscript {
    follower: JsonlFollower,
    usage: SubagentLedger,
}

#[derive(Debug, Default)]
struct SubagentLedger(UsageLedger);

impl SubagentUsage {
    pub fn of_session_transcript(session_transcript: &Path) -> Self {
        Self {
            subagents_dir: session_transcript.with_extension("").join("subagents"),
            transcripts: HashMap::new(),
        }
    }

    /// Picks up new subagent transcripts and reads what every one of them appended.
    pub fn read_appended(&mut self) -> anyhow::Result<()> {
        for path in self.list_transcripts()? {
            let transcript =
                self.transcripts
                    .entry(path.clone())
                    .or_insert_with(|| SubagentTranscript {
                        follower: JsonlFollower::new(path.clone()),
                        usage: SubagentLedger::default(),
                    });
            match transcript.follower.read_appended(&mut transcript.usage) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.transcripts.remove(&path);
                }
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("reading subagent transcript {}", path.display())
                    });
                }
            }
        }
        Ok(())
    }

    pub fn totals(&self) -> UsageTotals {
        let mut totals = UsageTotals::default();
        for transcript in self.transcripts.values() {
            totals.add(transcript.usage.0.totals());
        }
        totals
    }

    fn list_transcripts(&self) -> anyhow::Result<Vec<PathBuf>> {
        let listing_context = || format!("listing {}", self.subagents_dir.display());
        let entries = match std::fs::read_dir(&self.subagents_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).with_context(listing_context),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let path = entry.with_context(listing_context)?.path();
            if is_subagent_transcript(&path) {
                paths.push(path);
            }
        }
        Ok(paths)
    }
}

fn is_subagent_transcript(path: &Path) -> bool {
    let has_prefix = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(SUBAGENT_FILE_PREFIX));
    has_prefix
        && path
            .extension()
            .is_some_and(|extension| extension == SUBAGENT_FILE_EXTENSION)
}

impl LineSink for SubagentLedger {
    fn apply_line(&mut self, line: &[u8]) {
        let Some(line) = TranscriptLine::parse(line).filter(|line| line.kind == "assistant") else {
            return;
        };
        let Some(message) = line
            .assistant_message()
            .filter(|message| !message.is_synthetic())
        else {
            return;
        };
        let Some(tokens) = message.tokens() else {
            return;
        };
        self.0.record(
            message.id.as_deref(),
            message.model.as_deref().unwrap_or_default(),
            tokens,
        );
    }

    fn reset(&mut self) {
        self.0 = UsageLedger::default();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn reply(id: &str, model: &str, input: u64, output: u64) -> String {
        json!({
            "type": "assistant", "isSidechain": true,
            "message": {
                "id": id, "model": model,
                "content": [{"type": "text", "text": "done"}],
                "usage": {"input_tokens": input, "output_tokens": output},
            },
        })
        .to_string()
            + "\n"
    }

    #[test]
    fn tokens_of_every_subagent_transcript_add_up() {
        let directory = tempfile::tempdir().expect("temp dir");
        let session_transcript = directory.path().join("s-1.jsonl");
        let subagents_dir = directory.path().join("s-1/subagents");
        std::fs::create_dir_all(&subagents_dir).expect("subagents dir");
        std::fs::write(
            subagents_dir.join("agent-a1.jsonl"),
            reply("msg_1", "claude-haiku-5-5", 100, 10)
                + &reply("msg_1", "claude-haiku-5-5", 100, 10),
        )
        .expect("write subagent");
        std::fs::write(
            subagents_dir.join("agent-b2.jsonl"),
            reply("msg_2", "claude-sonnet-5-5", 200, 20),
        )
        .expect("write subagent");
        std::fs::write(subagents_dir.join("agent-a1.meta.json"), "{}").expect("write meta");
        let mut usage = SubagentUsage::of_session_transcript(&session_transcript);

        usage.read_appended().expect("read subagents");

        assert_eq!(usage.totals().tokens().total(), 330);
        assert!(usage.totals().estimated_cost_usd().is_some());
    }

    #[test]
    fn a_subagent_started_later_is_picked_up() {
        let directory = tempfile::tempdir().expect("temp dir");
        let session_transcript = directory.path().join("s-1.jsonl");
        let mut usage = SubagentUsage::of_session_transcript(&session_transcript);
        usage.read_appended().expect("no subagents yet");
        assert_eq!(usage.totals().tokens().total(), 0);

        let subagents_dir = directory.path().join("s-1/subagents");
        std::fs::create_dir_all(&subagents_dir).expect("subagents dir");
        std::fs::write(
            subagents_dir.join("agent-c3.jsonl"),
            reply("msg_3", "claude-opus-5-5", 5, 5),
        )
        .expect("write subagent");
        usage.read_appended().expect("read subagents");

        assert_eq!(usage.totals().tokens().total(), 10);
    }
}
