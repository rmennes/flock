use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Context;
use crossterm::event::{KeyCode, KeyEvent};

use super::{ActionStatusKind, App};
use crate::actions::{ActionRequest, ActionTask};
use crate::history::{
    HistoryLoad, HistoryRow, HistoryScreen, HistoryWindow, ResolvedTranscript, TranscriptFile,
    list_recent_transcripts,
};
use crate::provider::claude::config_roots::discover_config_roots;

#[derive(Default)]
pub(super) struct HistoryState {
    pub(super) screen: Option<HistoryScreen>,
    requested_load: Option<HistoryLoad>,
    window: HistoryWindow,
    fixed_rows: Option<Vec<HistoryRow>>,
}

impl App {
    pub fn with_history_window(mut self, window: HistoryWindow) -> Self {
        self.history.window = window;
        self
    }

    /// Makes `H` show these rows instead of reading transcripts, for the demo.
    #[cfg(any(test, feature = "demo-support"))]
    pub(crate) fn with_fixed_history(mut self, rows: Vec<HistoryRow>) -> Self {
        self.history.fixed_rows = Some(rows);
        self
    }

    /// The history screen, while it is open.
    pub fn history(&self) -> Option<&HistoryScreen> {
        self.history.screen.as_ref()
    }

    /// Hands the event loop the transcripts to read in the background, if the history
    /// screen was just opened.
    pub fn take_history_load(&mut self) -> Option<HistoryLoad> {
        self.history.requested_load.take()
    }

    pub fn apply_history_chunk(&mut self, chunk: Vec<ResolvedTranscript>) {
        if let Some(screen) = self.history.screen.as_mut() {
            screen.apply(chunk);
        }
    }

    pub(super) fn open_history(&mut self) {
        let config_dir_override = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        self.open_history_with(config_dir_override.as_deref());
    }

    fn open_history_with(&mut self, config_dir_override: Option<&Path>) {
        if let Some(rows) = self.history.fixed_rows.clone() {
            self.history.screen = Some(HistoryScreen::resolved(rows));
            return;
        }
        match self.list_history_transcripts(config_dir_override) {
            Ok(files) => {
                let (screen, load) = HistoryScreen::lazy(files);
                self.history.screen = Some(screen);
                self.history.requested_load = Some(load);
            }
            Err(error) => {
                let message = format!("cannot open history: {error:#}");
                self.show_action_status(ActionStatusKind::Failed, message);
            }
        }
    }

    pub(super) fn handle_history_key(&mut self, key: KeyEvent) {
        let page_height = self.table_page_height();
        let Some(screen) = self.history.screen.as_mut() else {
            return;
        };
        if screen.is_editing_query() {
            handle_history_query_key(screen, key, page_height);
            return;
        }
        match key.code {
            KeyCode::Esc if screen.is_filtered() => screen.clear_query(),
            KeyCode::Esc | KeyCode::Char('q' | 'H') => self.close_history(),
            KeyCode::Char('?') => self.is_help_open = true,
            KeyCode::Char('/') => screen.start_editing_query(),
            KeyCode::Char('j') | KeyCode::Down => screen.select_next(),
            KeyCode::Char('k') | KeyCode::Up => screen.select_previous(),
            KeyCode::PageDown => screen.select_page_down(page_height),
            KeyCode::PageUp => screen.select_page_up(page_height),
            KeyCode::Char('g') | KeyCode::Home => screen.select_first(),
            KeyCode::Char('G') | KeyCode::End => screen.select_last(),
            KeyCode::Char('y') => self.copy_resume_command(),
            _ => {}
        }
    }

    fn close_history(&mut self) {
        self.history.screen = None;
        self.history.requested_load = None;
    }

    fn list_history_transcripts(
        &self,
        config_dir_override: Option<&Path>,
    ) -> anyhow::Result<Vec<TranscriptFile>> {
        let config_roots = discover_config_roots(self.home.as_deref(), config_dir_override)
            .context("listing Claude config directories")?;
        let live_session_ids: HashSet<String> = self
            .sessions
            .iter()
            .map(|session| session.session_id.clone())
            .collect();
        list_recent_transcripts(
            &config_roots,
            self.history.window,
            SystemTime::now(),
            &live_session_ids,
        )
    }

    fn copy_resume_command(&mut self) {
        let command = self
            .history
            .screen
            .as_ref()
            .and_then(HistoryScreen::selected_resume_command);
        let Some(command) = command else {
            let message = "couldn't copy: the session's directory is not known yet".to_owned();
            self.show_action_status(ActionStatusKind::Failed, message);
            return;
        };
        self.requested_action = Some(ActionRequest {
            task: ActionTask::Copy(command.clone()),
            success_message: format!("copied: {command}"),
        });
    }
}

fn handle_history_query_key(screen: &mut HistoryScreen, key: KeyEvent, page_height: usize) {
    match key.code {
        KeyCode::Esc => screen.clear_query(),
        KeyCode::Enter => screen.keep_filter(),
        KeyCode::Down => screen.select_next(),
        KeyCode::Up => screen.select_previous(),
        KeyCode::PageDown => screen.select_page_down(page_height),
        KeyCode::PageUp => screen.select_page_up(page_height),
        _ => screen.edit_query(key),
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::KeyModifiers;

    use super::*;
    use crate::demo;
    use crate::history::{EndedSession, RowState};
    use crate::model::Session;
    use crate::provider::FixedProvider;

    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn app_with_demo_history() -> App {
        App::new(Vec::new()).with_fixed_history(demo::history_rows())
    }

    fn app_with_home_containing(session_ids: &[&str]) -> (App, tempfile::TempDir) {
        let home = tempfile::tempdir().expect("temp home");
        let project = home.path().join(".claude/projects/-work-webapp");
        std::fs::create_dir_all(&project).expect("project dir");
        for session_id in session_ids {
            std::fs::write(project.join(format!("{session_id}.jsonl")), "{}\n")
                .expect("transcript");
        }
        let mut app = App::new(Vec::new());
        app.home = Some(home.path().to_path_buf());
        (app, home)
    }

    #[test]
    fn h_opens_the_history_screen_and_escape_closes_it() {
        let mut app = app_with_demo_history();

        press(&mut app, KeyCode::Char('H'));
        assert!(app.history().is_some());
        press(&mut app, KeyCode::Esc);

        assert!(app.history().is_none());
    }

    #[test]
    fn h_and_q_also_close_the_history_screen() {
        for closing_key in [KeyCode::Char('H'), KeyCode::Char('q')] {
            let mut app = app_with_demo_history();
            press(&mut app, KeyCode::Char('H'));

            press(&mut app, closing_key);

            assert!(app.history().is_none());
            assert!(!app.should_quit());
        }
    }

    #[test]
    fn the_selection_moves_with_j_and_k() {
        let mut app = app_with_demo_history();
        press(&mut app, KeyCode::Char('H'));

        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('k'));

        let screen = app.history().expect("history is open");
        assert_eq!(screen.selected_index(), Some(1));
    }

    fn type_text(app: &mut App, text: &str) {
        text.chars()
            .for_each(|typed| press(app, KeyCode::Char(typed)));
    }

    fn visible_session_ids(app: &App) -> Vec<String> {
        app.history()
            .expect("history is open")
            .visible_rows()
            .map(|row| row.file.session_id.clone())
            .collect()
    }

    #[test]
    fn page_keys_move_the_history_selection_by_the_visible_rows() {
        let mut app = app_with_demo_history();
        app.set_viewport(crate::app::Viewport {
            page_height: 2,
            max_scroll_offset: 0,
        });
        press(&mut app, KeyCode::Char('H'));

        press(&mut app, KeyCode::PageDown);
        press(&mut app, KeyCode::PageDown);
        assert_eq!(app.history().expect("open").selected_index(), Some(4));
        press(&mut app, KeyCode::PageUp);

        assert_eq!(app.history().expect("open").selected_index(), Some(2));
    }

    #[test]
    fn slash_filters_the_history_live_and_escape_clears_the_filter_before_leaving() {
        let (mut app, _home) = app_with_home_containing(&["alpha-1", "beta-2", "alpha-3"]);
        app.open_history_with(None);

        press(&mut app, KeyCode::Char('/'));
        type_text(&mut app, "alpha");
        let mut matches = visible_session_ids(&app);
        matches.sort();
        assert_eq!(matches, ["alpha-1", "alpha-3"]);
        press(&mut app, KeyCode::Esc);

        assert_eq!(visible_session_ids(&app).len(), 3);
        assert!(app.history().is_some());
        press(&mut app, KeyCode::Esc);
        assert!(app.history().is_none());
    }

    #[test]
    fn enter_keeps_the_filter_and_returns_to_navigating_it() {
        let (mut app, _home) = app_with_home_containing(&["alpha-1", "beta-2", "alpha-3"]);
        app.open_history_with(None);
        press(&mut app, KeyCode::Char('/'));
        type_text(&mut app, "alpha");

        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char('j'));

        let screen = app.history().expect("history is open");
        assert_eq!(screen.selected_index(), Some(1));
        assert_eq!(screen.visible_count(), 2);
    }

    #[test]
    fn keys_typed_into_the_history_query_do_not_navigate_or_close() {
        let (mut app, _home) = app_with_home_containing(&["ended-one"]);
        app.open_history_with(None);

        press(&mut app, KeyCode::Char('/'));
        type_text(&mut app, "qjy");

        assert!(app.history().is_some());
        assert_eq!(app.history().expect("open").query().text(), "qjy");
    }

    #[test]
    fn copying_acts_on_the_filtered_selection() {
        let (mut app, _home) = app_with_home_containing(&["alpha-1", "beta-2"]);
        app.open_history_with(None);
        app.apply_history_chunk(
            ["alpha-1", "beta-2"]
                .map(|session_id| ResolvedTranscript {
                    session_id: session_id.into(),
                    outcome: Ok(EndedSession {
                        directory: Some("/work/api".into()),
                        ..EndedSession::default()
                    }),
                })
                .to_vec(),
        );
        press(&mut app, KeyCode::Char('/'));
        type_text(&mut app, "beta");
        press(&mut app, KeyCode::Enter);

        press(&mut app, KeyCode::Char('y'));

        let request = app.take_action_request().expect("a copy was requested");
        assert_eq!(
            request.task,
            ActionTask::Copy("cd /work/api && claude --resume beta-2".into())
        );
    }

    #[test]
    fn opening_lists_transcripts_for_the_worker_without_reading_them() {
        let (mut app, _home) = app_with_home_containing(&["ended-one", "ended-two"]);

        app.open_history_with(None);

        let screen = app.history().expect("history is open");
        assert_eq!(screen.rows().len(), 2);
        assert!(
            screen
                .rows()
                .iter()
                .all(|row| row.state == RowState::Loading)
        );
        let load = app.take_history_load().expect("a load was requested");
        assert_eq!(load.files.len(), 2);
    }

    #[test]
    fn a_live_session_is_not_listed() {
        let (mut app, _home) = app_with_home_containing(&["live-one", "ended-one"]);
        app.providers = vec![Box::new(FixedProvider(vec![Session {
            session_id: "live-one".into(),
            ..Session::default()
        }]))];
        app.refresh();

        app.open_history_with(None);

        let screen = app.history().expect("history is open");
        let listed: Vec<&str> = screen
            .rows()
            .iter()
            .map(|row| row.file.session_id.as_str())
            .collect();
        assert_eq!(listed, ["ended-one"]);
    }

    #[test]
    fn a_resolved_chunk_fills_in_its_row() {
        let (mut app, _home) = app_with_home_containing(&["ended-one"]);
        app.open_history_with(None);

        app.apply_history_chunk(vec![ResolvedTranscript {
            session_id: "ended-one".into(),
            outcome: Ok(EndedSession::default()),
        }]);

        let screen = app.history().expect("history is open");
        assert!(matches!(screen.rows()[0].state, RowState::Loaded(_)));
    }

    #[test]
    fn closing_the_screen_cancels_the_pending_load() {
        let (mut app, _home) = app_with_home_containing(&["ended-one"]);
        app.open_history_with(None);

        press(&mut app, KeyCode::Esc);

        assert!(app.take_history_load().is_none());
    }

    #[test]
    fn copying_before_the_transcript_is_read_reports_it_could_not_copy() {
        let (mut app, _home) = app_with_home_containing(&["ended-one"]);
        app.open_history_with(None);

        press(&mut app, KeyCode::Char('y'));

        let status = app
            .action_status(std::time::Instant::now())
            .expect("status");
        assert_eq!(status.kind, ActionStatusKind::Failed);
        assert!(
            status.message.starts_with("couldn't copy"),
            "{}",
            status.message
        );
    }

    #[test]
    fn copying_a_loaded_row_requests_the_resume_command_for_the_event_loop() {
        let (mut app, _home) = app_with_home_containing(&["ended-one"]);
        app.open_history_with(None);
        app.apply_history_chunk(vec![ResolvedTranscript {
            session_id: "ended-one".into(),
            outcome: Ok(EndedSession {
                directory: Some("/work/api".into()),
                ..EndedSession::default()
            }),
        }]);

        press(&mut app, KeyCode::Char('y'));

        let request = app.take_action_request().expect("a copy was requested");
        assert_eq!(
            request.task,
            ActionTask::Copy("cd /work/api && claude --resume ended-one".into())
        );
        assert_eq!(
            request.success_message,
            "copied: cd /work/api && claude --resume ended-one"
        );
    }

    #[test]
    fn arrow_keys_move_the_history_selection() {
        let mut app = app_with_demo_history();
        press(&mut app, KeyCode::Char('H'));

        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Up);

        assert_eq!(app.history().expect("open").selected_index(), Some(1));
    }

    #[test]
    fn g_and_home_jump_to_the_first_row_and_capital_g_and_end_to_the_last() {
        let mut app = app_with_demo_history();
        press(&mut app, KeyCode::Char('H'));
        let last_index = app.history().expect("open").visible_count() - 1;

        press(&mut app, KeyCode::Char('G'));
        assert_eq!(
            app.history().expect("open").selected_index(),
            Some(last_index)
        );
        press(&mut app, KeyCode::Char('g'));
        assert_eq!(app.history().expect("open").selected_index(), Some(0));
        press(&mut app, KeyCode::End);
        assert_eq!(
            app.history().expect("open").selected_index(),
            Some(last_index)
        );
        press(&mut app, KeyCode::Home);

        assert_eq!(app.history().expect("open").selected_index(), Some(0));
    }

    #[test]
    fn question_mark_opens_help_without_leaving_the_history() {
        let mut app = app_with_demo_history();
        press(&mut app, KeyCode::Char('H'));

        press(&mut app, KeyCode::Char('?'));

        assert!(app.is_help_open());
        assert!(app.history().is_some());
    }

    #[test]
    fn arrow_and_page_keys_navigate_while_the_query_is_being_typed() {
        let mut app = app_with_demo_history();
        app.set_viewport(crate::app::Viewport {
            page_height: 2,
            max_scroll_offset: 0,
        });
        press(&mut app, KeyCode::Char('H'));
        press(&mut app, KeyCode::Char('/'));

        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Up);
        assert_eq!(app.history().expect("open").selected_index(), Some(1));
        press(&mut app, KeyCode::PageDown);
        assert_eq!(app.history().expect("open").selected_index(), Some(3));
        press(&mut app, KeyCode::PageUp);

        let screen = app.history().expect("open");
        assert_eq!(screen.selected_index(), Some(1));
        assert!(screen.is_editing_query());
    }

    #[test]
    fn escape_while_typing_the_query_clears_it_and_keeps_the_screen_open() {
        let (mut app, _home) = app_with_home_containing(&["alpha-1", "beta-2"]);
        app.open_history_with(None);
        press(&mut app, KeyCode::Char('/'));
        type_text(&mut app, "alpha");

        press(&mut app, KeyCode::Esc);

        let screen = app.history().expect("history is still open");
        assert!(!screen.is_editing_query());
        assert_eq!(screen.query().text(), "");
        assert_eq!(screen.visible_count(), 2);
    }

    #[test]
    fn opening_fails_with_a_status_when_the_home_directory_cannot_be_listed() {
        let missing_home = tempfile::tempdir()
            .expect("temp dir")
            .path()
            .join("no-such-home");
        let mut app = App::new(Vec::new());
        app.home = Some(missing_home);

        app.open_history_with(None);

        assert!(app.history().is_none());
        assert!(app.take_history_load().is_none());
        let status = app
            .action_status(std::time::Instant::now())
            .expect("status");
        assert_eq!(status.kind, ActionStatusKind::Failed);
        assert!(
            status
                .message
                .starts_with("cannot open history: listing Claude config directories"),
            "{}",
            status.message
        );
    }

    #[test]
    fn keys_do_nothing_when_the_history_is_closed() {
        let mut app = app_with_demo_history();

        app.handle_history_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));

        assert!(app.take_action_request().is_none());
        assert!(app.action_status(std::time::Instant::now()).is_none());
    }
}
