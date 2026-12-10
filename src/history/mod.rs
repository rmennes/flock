//! The history of sessions that have ended, read from Claude transcripts on disk. Listing
//! only stats files; a background worker then reads the two ends of each transcript, a chunk
//! at a time and only as far as the screen has scrolled.

mod ended_session;
mod listing;
pub mod loader;
mod resume;
mod screen;
mod transcript_ends;

pub use ended_session::{EndedSession, Ending};
pub use listing::{HistoryWindow, TranscriptFile, list_recent_transcripts};
pub use loader::{HistoryLoad, ResolvedTranscript};
pub use resume::resume_command;
pub use screen::{HistoryRow, HistoryScreen, RowState};
