use std::sync::mpsc::{self, Sender};

use super::ended_session::EndedSession;
use super::listing::TranscriptFile;
use super::loader::{CHUNK_SIZE, HistoryLoad, ResolvedTranscript};
use super::resume::resume_command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    Loading,
    Loaded(EndedSession),
    Unreadable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub file: TranscriptFile,
    pub state: RowState,
}

/// The open history screen: the listed transcripts, filled in as the background worker
/// resolves them, and the selection.
#[derive(Debug)]
pub struct HistoryScreen {
    rows: Vec<HistoryRow>,
    selected_row: usize,
    demand: Option<Sender<usize>>,
    demanded_count: usize,
}

impl HistoryScreen {
    /// Rows start unresolved; the returned load is for the worker that resolves them.
    pub fn lazy(files: Vec<TranscriptFile>) -> (Self, HistoryLoad) {
        let (demand_sender, demand) = mpsc::channel();
        let rows = files
            .iter()
            .map(|file| HistoryRow {
                file: file.clone(),
                state: RowState::Loading,
            })
            .collect();
        let screen = Self {
            rows,
            selected_row: 0,
            demand: Some(demand_sender),
            demanded_count: CHUNK_SIZE,
        };
        (screen, HistoryLoad { files, demand })
    }

    /// Rows that are already resolved, so no worker is involved.
    pub fn resolved(rows: Vec<HistoryRow>) -> Self {
        Self {
            rows,
            selected_row: 0,
            demand: None,
            demanded_count: 0,
        }
    }

    pub fn rows(&self) -> &[HistoryRow] {
        &self.rows
    }

    pub fn selected_index(&self) -> Option<usize> {
        (!self.rows.is_empty()).then_some(self.selected_row)
    }

    pub fn selected_row(&self) -> Option<&HistoryRow> {
        self.rows.get(self.selected_row)
    }

    pub fn select_next(&mut self) {
        let last_index = self.rows.len().saturating_sub(1);
        self.select(self.selected_row.saturating_add(1).min(last_index));
    }

    pub fn select_previous(&mut self) {
        self.select(self.selected_row.saturating_sub(1));
    }

    pub fn select_first(&mut self) {
        self.select(0);
    }

    pub fn select_last(&mut self) {
        self.select(self.rows.len().saturating_sub(1));
    }

    pub fn apply(&mut self, chunk: Vec<ResolvedTranscript>) {
        for resolved in chunk {
            let Some(row) = self
                .rows
                .iter_mut()
                .find(|row| row.file.session_id == resolved.session_id)
            else {
                continue;
            };
            row.state = match resolved.outcome {
                Ok(session) => RowState::Loaded(session),
                Err(error) => RowState::Unreadable(error),
            };
        }
    }

    /// `None` until the transcript has been read, because only it knows the directory.
    pub fn selected_resume_command(&self) -> Option<String> {
        let row = self.selected_row()?;
        let RowState::Loaded(session) = &row.state else {
            return None;
        };
        let directory = session.directory.as_ref()?;
        Some(resume_command(directory, &row.file.session_id))
    }

    fn select(&mut self, index: usize) {
        self.selected_row = index;
        self.demand_rows_through(index + 1 + CHUNK_SIZE);
    }

    fn demand_rows_through(&mut self, count: usize) {
        if count <= self.demanded_count {
            return;
        }
        self.demanded_count = count;
        if let Some(demand) = &self.demand {
            demand.send(count).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::model::EpochMillis;

    fn file(session_id: &str) -> TranscriptFile {
        TranscriptFile {
            path: PathBuf::from(format!("/projects/{session_id}.jsonl")),
            session_id: session_id.into(),
            modified_at: EpochMillis(0),
        }
    }

    fn files(count: usize) -> Vec<TranscriptFile> {
        (0..count).map(|index| file(&format!("s{index}"))).collect()
    }

    fn resolved(session_id: &str, directory: Option<&str>) -> ResolvedTranscript {
        ResolvedTranscript {
            session_id: session_id.into(),
            outcome: Ok(EndedSession {
                directory: directory.map(PathBuf::from),
                ..EndedSession::default()
            }),
        }
    }

    #[test]
    fn rows_start_unresolved_and_fill_in_when_their_chunk_arrives() {
        let (mut screen, _load) = HistoryScreen::lazy(files(2));

        screen.apply(vec![resolved("s1", None)]);

        assert_eq!(screen.rows()[0].state, RowState::Loading);
        assert!(matches!(screen.rows()[1].state, RowState::Loaded(_)));
    }

    #[test]
    fn a_failed_read_marks_only_its_row_unreadable() {
        let (mut screen, _load) = HistoryScreen::lazy(files(2));

        screen.apply(vec![ResolvedTranscript {
            session_id: "s0".into(),
            outcome: Err("permission denied".into()),
        }]);

        assert_eq!(
            screen.rows()[0].state,
            RowState::Unreadable("permission denied".into())
        );
        assert_eq!(screen.rows()[1].state, RowState::Loading);
    }

    #[test]
    fn the_selection_stops_at_both_ends() {
        let (mut screen, _load) = HistoryScreen::lazy(files(2));

        screen.select_previous();
        assert_eq!(screen.selected_index(), Some(0));
        screen.select_next();
        screen.select_next();
        assert_eq!(screen.selected_index(), Some(1));
    }

    #[test]
    fn moving_the_selection_demands_a_chunk_beyond_it() {
        let (mut screen, load) = HistoryScreen::lazy(files(100));

        screen.select_last();

        assert_eq!(load.demand.try_recv(), Ok(100 + CHUNK_SIZE));
    }

    #[test]
    fn the_resume_command_needs_the_directory_from_the_transcript() {
        let (mut screen, _load) = HistoryScreen::lazy(files(1));
        assert_eq!(screen.selected_resume_command(), None);

        screen.apply(vec![resolved("s0", Some("/work/webapp"))]);

        assert_eq!(
            screen.selected_resume_command().as_deref(),
            Some("cd /work/webapp && claude --resume s0")
        );
    }

    #[test]
    fn a_screen_without_rows_has_no_selection() {
        let (screen, _load) = HistoryScreen::lazy(Vec::new());

        assert_eq!(screen.selected_index(), None);
    }
}
