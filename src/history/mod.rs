//! The history of sessions that have ended, read from Claude transcripts on disk. Listing
//! only stats files; a background worker then reads the two ends of each transcript, a chunk
//! at a time and only as far as the screen has scrolled.

mod ended_session;
mod listing;
pub(crate) mod loader;
mod resume;
mod screen;
mod transcript_ends;

pub(crate) use ended_session::{EndedSession, Ending};
pub(crate) use listing::{HistoryWindow, TranscriptFile, list_recent_transcripts};
pub(crate) use loader::{HistoryLoad, ResolvedTranscript};
pub(crate) use screen::{HistoryRow, HistoryScreen, RowState};
