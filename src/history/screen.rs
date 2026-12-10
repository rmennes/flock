use std::sync::mpsc::{self, Sender};

use crossterm::event::KeyEvent;

use super::ended_session::EndedSession;
use super::listing::TranscriptFile;
use super::loader::{CHUNK_SIZE, HistoryLoad, ResolvedTranscript};
use super::resume::resume_command;
use crate::search::QueryInput;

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
    visible_rows: Vec<usize>,
    query: QueryInput,
    is_editing_query: bool,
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
        let screen = Self::new(rows, Some(demand_sender), CHUNK_SIZE);
        (screen, HistoryLoad { files, demand })
    }

    /// Rows that are already resolved, so no worker is involved.
    pub fn resolved(rows: Vec<HistoryRow>) -> Self {
        Self::new(rows, None, 0)
    }

    fn new(rows: Vec<HistoryRow>, demand: Option<Sender<usize>>, demanded_count: usize) -> Self {
        Self {
            visible_rows: (0..rows.len()).collect(),
            rows,
            query: QueryInput::default(),
            is_editing_query: false,
            selected_row: 0,
            demand,
            demanded_count,
        }
    }

    /// Every listed row, whatever the filter.
    pub fn rows(&self) -> &[HistoryRow] {
        &self.rows
    }

    /// The rows matching the filter, in listing order.
    pub fn visible_rows(&self) -> impl Iterator<Item = &HistoryRow> {
        self.visible_rows.iter().map(|&index| &self.rows[index])
    }

    pub fn visible_count(&self) -> usize {
        self.visible_rows.len()
    }

    pub fn query(&self) -> &QueryInput {
        &self.query
    }

    pub fn is_editing_query(&self) -> bool {
        self.is_editing_query
    }

    pub fn is_filtered(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn is_query_bar_shown(&self) -> bool {
        self.is_editing_query || self.is_filtered()
    }

    pub fn selected_index(&self) -> Option<usize> {
        (!self.visible_rows.is_empty()).then_some(self.selected_row)
    }

    pub fn selected_row(&self) -> Option<&HistoryRow> {
        let index = self.visible_rows.get(self.selected_row)?;
        self.rows.get(*index)
    }

    pub fn select_next(&mut self) {
        self.select_by(1, Direction::Down);
    }

    pub fn select_previous(&mut self) {
        self.select_by(1, Direction::Up);
    }

    pub fn select_page_down(&mut self, page_height: usize) {
        self.select_by(page_height.max(1), Direction::Down);
    }

    pub fn select_page_up(&mut self, page_height: usize) {
        self.select_by(page_height.max(1), Direction::Up);
    }

    pub fn select_first(&mut self) {
        self.select(0);
    }

    pub fn select_last(&mut self) {
        self.select(self.visible_rows.len().saturating_sub(1));
    }

    pub fn start_editing_query(&mut self) {
        self.is_editing_query = true;
    }

    pub fn keep_filter(&mut self) {
        self.is_editing_query = false;
    }

    pub fn clear_query(&mut self) {
        self.is_editing_query = false;
        self.query.clear();
        self.refilter_selecting_first();
    }

    pub fn edit_query(&mut self, key: KeyEvent) {
        let previous_text = self.query.text().to_owned();
        self.query.handle_key(key);
        if self.query.text() != previous_text {
            self.refilter_selecting_first();
        }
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
        self.refilter_keeping_selection();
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

    fn select_by(&mut self, distance: usize, direction: Direction) {
        let last_position = self.visible_rows.len().saturating_sub(1);
        let position = match direction {
            Direction::Down => self
                .selected_row
                .saturating_add(distance)
                .min(last_position),
            Direction::Up => self.selected_row.saturating_sub(distance),
        };
        self.select(position);
    }

    fn select(&mut self, position: usize) {
        self.selected_row = position;
        let row_index = self.visible_rows.get(position).copied().unwrap_or(position);
        self.demand_rows_through(row_index + 1 + CHUNK_SIZE);
    }

    fn refilter_selecting_first(&mut self) {
        self.recompute_visible_rows();
        if self.is_filtered() {
            self.demand_rows_through(self.rows.len());
        }
        self.select(0);
    }

    fn refilter_keeping_selection(&mut self) {
        if !self.is_filtered() {
            return;
        }
        let selected_row_index = self.visible_rows.get(self.selected_row).copied();
        self.recompute_visible_rows();
        let position = selected_row_index
            .and_then(|index| {
                self.visible_rows
                    .iter()
                    .position(|&visible| visible == index)
            })
            .unwrap_or(self.selected_row);
        self.selected_row = position.min(self.visible_rows.len().saturating_sub(1));
    }

    fn recompute_visible_rows(&mut self) {
        let needle = self.query.text().to_lowercase();
        self.visible_rows = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row_matches(row, &needle))
            .map(|(index, _)| index)
            .collect();
    }

    fn demand_rows_through(&mut self, count: usize) {
        if count <= self.demanded_count {
            return;
        }
        self.demanded_count = count;
        let Some(demand) = &self.demand else {
            return;
        };
        if demand.send(count).is_err() {
            self.demand = None;
        }
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Up,
    Down,
}

fn row_matches(row: &HistoryRow, lowercase_needle: &str) -> bool {
    if lowercase_needle.is_empty() {
        return true;
    }
    let mut searchable_texts = vec![row.file.session_id.clone()];
    if let RowState::Loaded(session) = &row.state {
        searchable_texts.extend(session.title.clone());
        searchable_texts.extend(session.first_prompt.clone());
        searchable_texts.extend(session.branch.clone());
        searchable_texts.extend(
            session
                .directory
                .as_ref()
                .map(|directory| directory.to_string_lossy().into_owned()),
        );
    }
    searchable_texts
        .iter()
        .any(|text| text.to_lowercase().contains(lowercase_needle))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crossterm::event::{KeyCode, KeyModifiers};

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

    fn loaded_row(session_id: &str, title: &str, branch: &str) -> ResolvedTranscript {
        ResolvedTranscript {
            session_id: session_id.into(),
            outcome: Ok(EndedSession {
                title: Some(title.into()),
                branch: Some(branch.into()),
                directory: Some(PathBuf::from("/work/webapp")),
                ..EndedSession::default()
            }),
        }
    }

    fn filter_by(screen: &mut HistoryScreen, text: &str) {
        screen.start_editing_query();
        for typed in text.chars() {
            screen.edit_query(KeyEvent::new(KeyCode::Char(typed), KeyModifiers::NONE));
        }
    }

    fn visible_session_ids(screen: &HistoryScreen) -> Vec<&str> {
        screen
            .visible_rows()
            .map(|row| row.file.session_id.as_str())
            .collect()
    }

    #[test]
    fn paging_moves_by_the_page_height_and_stops_at_both_ends() {
        let (mut screen, _load) = HistoryScreen::lazy(files(10));

        screen.select_page_down(4);
        assert_eq!(screen.selected_index(), Some(4));
        screen.select_page_down(100);
        assert_eq!(screen.selected_index(), Some(9));
        screen.select_page_up(100);

        assert_eq!(screen.selected_index(), Some(0));
    }

    #[test]
    fn paging_demands_rows_beyond_the_new_selection() {
        let (mut screen, load) = HistoryScreen::lazy(files(100));

        screen.select_page_down(60);

        assert_eq!(load.demand.try_recv(), Ok(61 + CHUNK_SIZE));
    }

    #[test]
    fn filtering_keeps_the_rows_matching_title_branch_directory_or_id_ignoring_case() {
        let (mut screen, _load) = HistoryScreen::lazy(files(3));
        screen.apply(vec![
            loaded_row("s0", "Fix Login", "main"),
            loaded_row("s1", "Refactor", "feature/login"),
            loaded_row("s2", "Docs", "main"),
        ]);

        filter_by(&mut screen, "LOGIN");
        assert_eq!(visible_session_ids(&screen), ["s0", "s1"]);
        screen.clear_query();
        filter_by(&mut screen, "webapp");
        assert_eq!(visible_session_ids(&screen), ["s0", "s1", "s2"]);
        screen.clear_query();
        filter_by(&mut screen, "s2");

        assert_eq!(visible_session_ids(&screen), ["s2"]);
    }

    #[test]
    fn the_selection_indexes_the_filtered_rows() {
        let (mut screen, _load) = HistoryScreen::lazy(files(3));
        screen.apply(vec![
            loaded_row("s0", "alpha", "main"),
            loaded_row("s1", "beta", "main"),
            loaded_row("s2", "alpha two", "main"),
        ]);
        filter_by(&mut screen, "alpha");

        screen.select_last();

        assert_eq!(screen.selected_index(), Some(1));
        assert_eq!(
            screen.selected_resume_command().as_deref(),
            Some("cd /work/webapp && claude --resume s2")
        );
    }

    #[test]
    fn a_chunk_arriving_while_filtering_updates_the_matches_and_keeps_the_selection() {
        let (mut screen, _load) = HistoryScreen::lazy(files(3));
        filter_by(&mut screen, "alpha");
        assert!(visible_session_ids(&screen).is_empty());

        screen.apply(vec![
            loaded_row("s1", "alpha", "main"),
            loaded_row("s2", "alpha", "main"),
        ]);

        assert_eq!(visible_session_ids(&screen), ["s1", "s2"]);
        assert_eq!(screen.selected_index(), Some(0));
    }

    #[test]
    fn a_selected_row_stays_selected_when_a_chunk_changes_the_rows_before_it() {
        let (mut screen, _load) = HistoryScreen::lazy(files(3));
        filter_by(&mut screen, "s");
        screen.select_last();

        screen.apply(vec![loaded_row("s0", "alpha", "main")]);

        assert_eq!(
            screen
                .selected_row()
                .map(|row| row.file.session_id.as_str()),
            Some("s2")
        );
    }

    #[test]
    fn filtering_demands_every_row_so_loading_rows_can_match() {
        let (mut screen, load) = HistoryScreen::lazy(files(200));

        filter_by(&mut screen, "x");

        assert_eq!(load.demand.try_recv(), Ok(200));
    }

    #[test]
    fn clearing_the_query_restores_every_row() {
        let (mut screen, _load) = HistoryScreen::lazy(files(3));
        filter_by(&mut screen, "s1");

        screen.clear_query();

        assert_eq!(screen.visible_count(), 3);
        assert!(!screen.is_query_bar_shown());
    }

    #[test]
    fn keeping_the_filter_stops_editing_but_leaves_the_rows_filtered() {
        let (mut screen, _load) = HistoryScreen::lazy(files(3));
        filter_by(&mut screen, "s1");

        screen.keep_filter();

        assert!(!screen.is_editing_query());
        assert!(screen.is_query_bar_shown());
        assert_eq!(visible_session_ids(&screen), ["s1"]);
    }

    #[test]
    fn a_screen_without_rows_has_no_selection() {
        let (screen, _load) = HistoryScreen::lazy(Vec::new());

        assert_eq!(screen.selected_index(), None);
    }
}
