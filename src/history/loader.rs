use std::sync::mpsc::Receiver;
use std::thread;

use super::ended_session::{EndedSession, read_ended_session};
use super::listing::TranscriptFile;

pub(crate) const CHUNK_SIZE: usize = 20;

/// What the background worker needs: the transcripts to read, newest first, and the
/// number of rows the screen has asked to see resolved.
#[derive(Debug)]
pub struct HistoryLoad {
    pub files: Vec<TranscriptFile>,
    pub demand: Receiver<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTranscript {
    pub session_id: String,
    pub outcome: Result<EndedSession, String>,
}

/// Reads transcripts in chunks of [`CHUNK_SIZE`], newest first, and pauses once the demanded
/// rows are done until more are demanded. `deliver` returns false when nobody listens any
/// more, which ends the worker, as does the screen dropping its demand sender.
pub(crate) fn spawn(
    load: HistoryLoad,
    mut deliver: impl FnMut(Vec<ResolvedTranscript>) -> bool + Send + 'static,
) {
    thread::spawn(move || {
        let mut resolved_count = 0;
        let mut demanded_count = CHUNK_SIZE;
        while resolved_count < load.files.len() {
            if resolved_count >= demanded_count {
                let Ok(newly_demanded_count) = load.demand.recv() else {
                    return;
                };
                demanded_count = demanded_count.max(newly_demanded_count);
                continue;
            }
            let chunk_end = (resolved_count + CHUNK_SIZE).min(load.files.len());
            let chunk = load.files[resolved_count..chunk_end]
                .iter()
                .map(resolve)
                .collect();
            if !deliver(chunk) {
                return;
            }
            resolved_count = chunk_end;
        }
    });
}

fn resolve(file: &TranscriptFile) -> ResolvedTranscript {
    ResolvedTranscript {
        session_id: file.session_id.clone(),
        outcome: read_ended_session(&file.path).map_err(|error| format!("{error:#}")),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::model::EpochMillis;

    const WAIT: Duration = Duration::from_secs(5);

    fn files(directory: &Path, count: usize) -> Vec<TranscriptFile> {
        (0..count)
            .map(|index| {
                let path = directory.join(format!("s{index}.jsonl"));
                std::fs::write(&path, "{\"type\":\"user\"}\n").expect("transcript");
                TranscriptFile {
                    path,
                    session_id: format!("s{index}"),
                    modified_at: EpochMillis(0),
                }
            })
            .collect()
    }

    #[test]
    fn rows_beyond_the_demanded_chunk_wait_until_demanded() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (demand_sender, demand) = mpsc::channel();
        let (chunk_sender, chunks) = mpsc::channel();
        let files = files(directory.path(), CHUNK_SIZE + 5);
        spawn(HistoryLoad { files, demand }, move |chunk| {
            chunk_sender.send(chunk).is_ok()
        });

        let first = chunks.recv_timeout(WAIT).expect("first chunk");
        assert_eq!(first.len(), CHUNK_SIZE);
        assert!(chunks.recv_timeout(Duration::from_millis(200)).is_err());

        demand_sender.send(CHUNK_SIZE + 1).expect("demand");
        let second = chunks.recv_timeout(WAIT).expect("second chunk");
        assert_eq!(second.len(), 5);
        assert_eq!(second[0].session_id, format!("s{CHUNK_SIZE}"));
    }

    #[test]
    fn an_unreadable_transcript_is_reported_in_its_chunk() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (_demand_sender, demand) = mpsc::channel();
        let (chunk_sender, chunks) = mpsc::channel();
        let missing = TranscriptFile {
            path: directory.path().join("gone.jsonl"),
            session_id: "gone".into(),
            modified_at: EpochMillis(0),
        };
        let load = HistoryLoad {
            files: vec![missing],
            demand,
        };
        spawn(load, move |chunk| chunk_sender.send(chunk).is_ok());

        let chunk = chunks.recv_timeout(WAIT).expect("chunk");

        assert!(chunk[0].outcome.is_err());
    }
}
