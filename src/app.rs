use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::jump::JumpOutcome;
use crate::model::{Location, Session};
use crate::provider::{self, Provider};
use crate::search::{QueryInput, Searcher, SessionMatch};

const JUMP_STATUS_LIFETIME: Duration = Duration::from_secs(5);

pub struct App {
    providers: Vec<Box<dyn Provider>>,
    sessions: Vec<Session>,
    home: Option<PathBuf>,
    searcher: Searcher,
    /// `Some` while the search bar is open.
    search_query: Option<QueryInput>,
    /// The sessions on screen, in display order; without a query, every session.
    visible_rows: Vec<SessionMatch>,
    selected_row: usize,
    refresh_error: Option<String>,
    watch_error: Option<String>,
    requested_jump: Option<JumpRequest>,
    running_jump_target: Option<String>,
    jump_status: Option<JumpStatus>,
    should_exit_on_jump: bool,
    should_quit: bool,
}

/// A jump the event loop should run off the UI thread, then report with
/// [`App::finish_jump`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpRequest {
    pub location: Location,
    pub cwd: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpStatus {
    pub kind: JumpStatusKind,
    pub message: String,
    shown_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpStatusKind {
    Running,
    Succeeded,
    /// The jump worked, but not completely; the message says what the user can change.
    SucceededWithHint,
    Failed,
}

impl App {
    pub fn new(providers: Vec<Box<dyn Provider>>) -> Self {
        let home = dirs::home_dir();
        Self {
            providers,
            sessions: Vec::new(),
            searcher: Searcher::new(home.clone()),
            home,
            search_query: None,
            visible_rows: Vec::new(),
            selected_row: 0,
            refresh_error: None,
            watch_error: None,
            requested_jump: None,
            running_jump_target: None,
            jump_status: None,
            should_exit_on_jump: false,
            should_quit: false,
        }
    }

    /// Quits once a jump succeeds, for running flock as a popup.
    pub fn exit_on_jump(mut self) -> Self {
        self.should_exit_on_jump = true;
        self
    }

    /// Re-collects sessions from every provider. On failure the previous sessions stay on
    /// screen and the error is kept for the footer. The selection follows the selected
    /// session to its new position; if it ended, the row at the same position is selected.
    pub fn refresh(&mut self) {
        let selected_session_id = self.selected_session_id();
        match provider::collect_all(&mut self.providers) {
            Ok(sessions) => {
                self.sessions = sessions;
                self.refresh_error = None;
            }
            Err(error) => self.refresh_error = Some(format!("{error:#}")),
        }
        self.rerun_search();
        self.reselect(selected_session_id);
    }

    /// Paths whose changes mean the sessions should be refreshed right away.
    pub fn watch_paths(&self) -> anyhow::Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        for provider in &self.providers {
            paths.extend(provider.watch_paths()?);
        }
        Ok(paths)
    }

    /// Records that live updates may be missed; the dashboard still refreshes every tick.
    pub fn report_watch_error(&mut self, error: &anyhow::Error) {
        self.watch_error = Some(format!("file watcher: {error:#}"));
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if is_ctrl(key, 'c') {
            self.should_quit = true;
            return;
        }
        if self.search_query.is_some() {
            self.handle_search_key(key);
        } else {
            self.handle_browse_key(key);
        }
    }

    /// Hands the event loop the jump the user asked for, if any.
    pub fn take_jump_request(&mut self) -> Option<JumpRequest> {
        self.requested_jump.take()
    }

    pub fn finish_jump(&mut self, result: anyhow::Result<JumpOutcome>) {
        let target = self.running_jump_target.take().unwrap_or_default();
        let (kind, message) = match result {
            Ok(JumpOutcome::Focused) => (JumpStatusKind::Succeeded, format!("jumped to {target}")),
            Ok(JumpOutcome::AppActivated) => (
                JumpStatusKind::Succeeded,
                format!("jumped to {target}'s app; its window was not selected"),
            ),
            Ok(JumpOutcome::FocusedWithHint(hint)) => (
                JumpStatusKind::SucceededWithHint,
                format!("jumped to {target}; {hint}"),
            ),
            Err(error) => (
                JumpStatusKind::Failed,
                format!("jump to {target} failed: {error:#}"),
            ),
        };
        if kind != JumpStatusKind::Failed && self.should_exit_on_jump {
            self.should_quit = true;
        }
        self.show_jump_status(kind, message);
    }

    /// The outcome of the latest jump, until it is a few seconds old. A running jump
    /// stays until it finishes.
    pub fn jump_status(&self, now: Instant) -> Option<&JumpStatus> {
        self.jump_status.as_ref().filter(|status| {
            status.kind == JumpStatusKind::Running
                || now.saturating_duration_since(status.shown_at) < JUMP_STATUS_LIFETIME
        })
    }

    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    /// The sessions on screen, in display order, with what the search matched in each.
    pub fn visible_sessions(&self) -> impl Iterator<Item = (&Session, &SessionMatch)> {
        self.visible_rows
            .iter()
            .map(|row| (&self.sessions[row.session_index], row))
    }

    pub fn selected_index(&self) -> Option<usize> {
        if self.visible_rows.is_empty() {
            return None;
        }
        Some(self.selected_row)
    }

    pub fn selected_session(&self) -> Option<&Session> {
        self.selected_index()
            .map(|index| &self.sessions[self.visible_rows[index].session_index])
    }

    /// The search bar's text, or `None` when the bar is closed.
    pub fn search_query(&self) -> Option<&QueryInput> {
        self.search_query.as_ref()
    }

    pub fn is_filtering(&self) -> bool {
        self.search_query
            .as_ref()
            .is_some_and(|query| !query.is_empty())
    }

    pub fn home(&self) -> Option<&Path> {
        self.home.as_deref()
    }

    pub fn inbox_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|session| session.attention.is_inbox())
            .count()
    }

    pub fn refresh_error(&self) -> Option<&str> {
        self.refresh_error.as_deref()
    }

    pub fn watch_error(&self) -> Option<&str> {
        self.watch_error.as_deref()
    }

    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    fn handle_browse_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('j') | KeyCode::Down => self.select_next(),
            KeyCode::Char('k') | KeyCode::Up => self.select_previous(),
            KeyCode::Char('n') => self.select_next_inbox(),
            KeyCode::Char('N') => self.select_previous_inbox(),
            KeyCode::Char('/') => self.search_query = Some(QueryInput::default()),
            KeyCode::Enter => self.request_jump_to_selected(),
            _ => {}
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.close_search(),
            KeyCode::Enter => {
                if self.selected_session().is_some() {
                    self.request_jump_to_selected();
                    self.close_search();
                }
            }
            KeyCode::Down => self.select_next(),
            KeyCode::Up => self.select_previous(),
            _ if is_ctrl(key, 'n') => self.select_next(),
            _ if is_ctrl(key, 'p') => self.select_previous(),
            _ => self.edit_query(key),
        }
    }

    fn edit_query(&mut self, key: KeyEvent) {
        let Some(query) = self.search_query.as_mut() else {
            return;
        };
        let previous_text = query.text().to_owned();
        query.handle_key(key);
        if query.text() != previous_text {
            self.rerun_search();
            self.selected_row = 0;
        }
    }

    fn close_search(&mut self) {
        let selected_session_id = self.selected_session_id();
        self.search_query = None;
        self.rerun_search();
        self.reselect(selected_session_id);
    }

    fn rerun_search(&mut self) {
        let query = self.search_query.as_ref().map_or("", QueryInput::text);
        self.visible_rows = self.searcher.search(&self.sessions, query);
    }

    fn reselect(&mut self, session_id: Option<String>) {
        let new_position = session_id.and_then(|session_id| {
            self.visible_sessions()
                .position(|(session, _)| session.session_id == session_id)
        });
        self.selected_row = new_position
            .unwrap_or(self.selected_row)
            .min(self.visible_rows.len().saturating_sub(1));
    }

    fn selected_session_id(&self) -> Option<String> {
        self.selected_session()
            .map(|session| session.session_id.clone())
    }

    fn request_jump_to_selected(&mut self) {
        if self.running_jump_target.is_some() {
            return;
        }
        let Some(session) = self.selected_session() else {
            return;
        };
        let target = session.name.clone();
        self.requested_jump = Some(JumpRequest {
            location: session.location.clone(),
            cwd: session.cwd.clone(),
        });
        self.show_jump_status(JumpStatusKind::Running, format!("jumping to {target}…"));
        self.running_jump_target = Some(target);
    }

    fn show_jump_status(&mut self, kind: JumpStatusKind, message: String) {
        self.jump_status = Some(JumpStatus {
            kind,
            message,
            shown_at: Instant::now(),
        });
    }

    fn select_next(&mut self) {
        if self.selected_row + 1 < self.visible_rows.len() {
            self.selected_row += 1;
        }
    }

    fn select_previous(&mut self) {
        self.selected_row = self.selected_row.saturating_sub(1);
    }

    fn select_next_inbox(&mut self) {
        let row_count = self.visible_rows.len();
        let selected = self.selected_row;
        let next_inbox = (1..=row_count)
            .map(|step| (selected + step) % row_count)
            .find(|&position| self.is_inbox_row(position));
        self.selected_row = next_inbox.unwrap_or(selected);
    }

    fn select_previous_inbox(&mut self) {
        let row_count = self.visible_rows.len();
        let selected = self.selected_row;
        let previous_inbox = (1..=row_count)
            .map(|step| (selected + row_count - step) % row_count)
            .find(|&position| self.is_inbox_row(position));
        self.selected_row = previous_inbox.unwrap_or(selected);
    }

    fn is_inbox_row(&self, position: usize) -> bool {
        self.sessions[self.visible_rows[position].session_index]
            .attention
            .is_inbox()
    }
}

fn is_ctrl(key: KeyEvent, letter: char) -> bool {
    key.code == KeyCode::Char(letter) && key.modifiers.contains(KeyModifiers::CONTROL)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::model::Attention;
    use crate::provider::FixedProvider;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(letter: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL)
    }

    fn type_text(app: &mut App, text: &str) {
        text.chars()
            .for_each(|typed| app.handle_key(press(KeyCode::Char(typed))));
    }

    fn session(session_id: &str) -> Session {
        Session {
            session_id: session_id.into(),
            name: session_id.into(),
            ..Session::default()
        }
    }

    fn waiting(session_id: &str) -> Session {
        Session {
            attention: Attention::NeedsAnswer,
            ..session(session_id)
        }
    }

    fn app_with(sessions: Vec<Session>) -> App {
        let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
        app.refresh();
        app
    }

    fn app_with_sessions(count: u32) -> App {
        app_with(
            (1..=count)
                .map(|pid| Session {
                    pid,
                    ..session(&format!("s{pid}"))
                })
                .collect(),
        )
    }

    /// Returns the next scripted batch on every collect, repeating the last one.
    struct ScriptedProvider(VecDeque<Vec<Session>>);

    impl Provider for ScriptedProvider {
        fn name(&self) -> &'static str {
            "scripted"
        }

        fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
            if self.0.len() > 1 {
                return Ok(self.0.pop_front().unwrap_or_default());
            }
            Ok(self.0.front().cloned().unwrap_or_default())
        }
    }

    fn app_with_refreshes(batches: Vec<Vec<Session>>) -> App {
        let mut app = App::new(vec![Box::new(ScriptedProvider(batches.into()))]);
        app.refresh();
        app
    }

    fn selected_session_id(app: &App) -> Option<&str> {
        app.selected_session()
            .map(|session| session.session_id.as_str())
    }

    fn visible_session_ids(app: &App) -> Vec<&str> {
        app.visible_sessions()
            .map(|(session, _)| session.session_id.as_str())
            .collect()
    }

    #[test]
    fn selection_follows_the_session_when_it_moves() {
        let mut app = app_with_refreshes(vec![
            vec![session("a"), session("b"), session("c")],
            vec![session("c"), session("a"), session("b")],
        ]);
        app.handle_key(press(KeyCode::Char('j')));

        app.refresh();

        assert_eq!(selected_session_id(&app), Some("b"));
        assert_eq!(app.selected_index(), Some(2));
    }

    #[test]
    fn selection_keeps_its_position_when_the_session_ends() {
        let mut app = app_with_refreshes(vec![
            vec![session("a"), session("b"), session("c")],
            vec![session("a"), session("c")],
        ]);
        app.handle_key(press(KeyCode::Char('j')));

        app.refresh();

        assert_eq!(selected_session_id(&app), Some("c"));
    }

    #[test]
    fn selection_clamps_when_the_last_session_ends() {
        let mut app =
            app_with_refreshes(vec![vec![session("a"), session("b")], vec![session("a")]]);
        app.handle_key(press(KeyCode::Char('j')));

        app.refresh();

        assert_eq!(selected_session_id(&app), Some("a"));
    }

    #[test]
    fn q_quits() {
        let mut app = app_with_sessions(0);

        app.handle_key(press(KeyCode::Char('q')));

        assert!(app.should_quit());
    }

    #[test]
    fn ctrl_c_quits() {
        let mut app = app_with_sessions(0);

        app.handle_key(ctrl('c'));

        assert!(app.should_quit());
    }

    #[test]
    fn plain_c_does_not_quit() {
        let mut app = app_with_sessions(0);

        app.handle_key(press(KeyCode::Char('c')));

        assert!(!app.should_quit());
    }

    #[test]
    fn selection_is_empty_without_sessions() {
        let mut app = app_with_sessions(0);

        app.handle_key(press(KeyCode::Char('j')));

        assert_eq!(app.selected_index(), None);
    }

    #[test]
    fn j_and_down_move_selection_forward() {
        let mut app = app_with_sessions(3);

        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Down));

        assert_eq!(app.selected_index(), Some(2));
    }

    #[test]
    fn selection_stops_at_last_session() {
        let mut app = app_with_sessions(2);

        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Char('j')));

        assert_eq!(app.selected_session().map(|session| session.pid), Some(2));
    }

    #[test]
    fn k_and_up_move_selection_back_and_stop_at_first() {
        let mut app = app_with_sessions(3);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('k')));
        app.handle_key(press(KeyCode::Up));

        assert_eq!(app.selected_index(), Some(0));
    }

    #[test]
    fn key_release_is_ignored() {
        let mut app = app_with_sessions(0);
        let mut release = press(KeyCode::Char('q'));
        release.kind = KeyEventKind::Release;

        app.handle_key(release);

        assert!(!app.should_quit());
    }

    #[test]
    fn slash_opens_an_empty_search_bar() {
        let mut app = app_with_sessions(2);

        app.handle_key(press(KeyCode::Char('/')));

        assert_eq!(app.search_query().map(QueryInput::text), Some(""));
        assert_eq!(visible_session_ids(&app), ["s1", "s2"]);
    }

    #[test]
    fn typing_in_search_filters_live_and_selects_the_best_match() {
        let mut app = app_with(vec![session("abtop"), session("flock"), session("folk")]);
        app.handle_key(press(KeyCode::Char('/')));

        type_text(&mut app, "flo");

        assert_eq!(visible_session_ids(&app), ["flock"]);
        assert_eq!(selected_session_id(&app), Some("flock"));
    }

    #[test]
    fn q_j_and_k_are_typed_into_the_query_while_searching() {
        let mut app = app_with_sessions(2);
        app.handle_key(press(KeyCode::Char('/')));

        type_text(&mut app, "qjk");

        assert!(!app.should_quit());
        assert_eq!(app.search_query().map(QueryInput::text), Some("qjk"));
    }

    #[test]
    fn ctrl_c_quits_while_searching() {
        let mut app = app_with_sessions(1);
        app.handle_key(press(KeyCode::Char('/')));

        app.handle_key(ctrl('c'));

        assert!(app.should_quit());
    }

    #[test]
    fn arrows_and_ctrl_n_p_move_within_the_results() {
        let mut app = app_with(vec![
            session("flock-a"),
            session("abtop"),
            session("flock-b"),
        ]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");

        app.handle_key(press(KeyCode::Down));
        let after_down = selected_session_id(&app).map(str::to_owned);
        app.handle_key(ctrl('p'));
        let after_ctrl_p = selected_session_id(&app).map(str::to_owned);
        app.handle_key(ctrl('n'));

        assert_eq!(after_down.as_deref(), Some("flock-b"));
        assert_eq!(after_ctrl_p.as_deref(), Some("flock-a"));
        assert_eq!(selected_session_id(&app), Some("flock-b"));
    }

    #[test]
    fn esc_clears_the_search_and_keeps_the_selected_session() {
        let mut app = app_with(vec![session("abtop"), session("flock")]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");

        app.handle_key(press(KeyCode::Esc));

        assert!(app.search_query().is_none());
        assert_eq!(visible_session_ids(&app), ["abtop", "flock"]);
        assert_eq!(selected_session_id(&app), Some("flock"));
    }

    #[test]
    fn refresh_reruns_the_search_and_keeps_the_selection_by_session() {
        let mut app = app_with_refreshes(vec![
            vec![session("flock-a"), session("flock-b")],
            vec![session("flock-new"), session("flock-b"), session("flock-a")],
        ]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");
        app.handle_key(press(KeyCode::Down));

        app.refresh();

        assert_eq!(visible_session_ids(&app).len(), 3);
        assert_eq!(selected_session_id(&app), Some("flock-b"));
    }

    #[test]
    fn enter_in_search_requests_a_jump_and_closes_the_bar() {
        let mut app = app_with(vec![
            session("abtop"),
            Session {
                location: Location::Tmux { pane: "%4".into() },
                cwd: "/work/flock".into(),
                ..session("flock")
            },
        ]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");

        app.handle_key(press(KeyCode::Enter));

        assert!(app.search_query().is_none());
        assert_eq!(
            app.take_jump_request(),
            Some(JumpRequest {
                location: Location::Tmux { pane: "%4".into() },
                cwd: "/work/flock".into(),
            })
        );
        assert_eq!(selected_session_id(&app), Some("flock"));
    }

    #[test]
    fn enter_with_no_match_keeps_searching() {
        let mut app = app_with(vec![session("abtop")]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "zzz");

        app.handle_key(press(KeyCode::Enter));

        assert!(app.search_query().is_some());
        assert_eq!(app.take_jump_request(), None);
    }

    #[test]
    fn enter_outside_search_requests_a_jump_to_the_selected_session() {
        let mut app = app_with_sessions(2);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Enter));

        assert!(app.take_jump_request().is_some());
        let status = app.jump_status(Instant::now()).expect("running status");
        assert_eq!(status.kind, JumpStatusKind::Running);
        assert_eq!(status.message, "jumping to s2…");
    }

    #[test]
    fn a_second_enter_while_a_jump_runs_is_ignored() {
        let mut app = app_with_sessions(1);
        app.handle_key(press(KeyCode::Enter));
        app.take_jump_request();

        app.handle_key(press(KeyCode::Enter));

        assert_eq!(app.take_jump_request(), None);
    }

    #[test]
    fn n_and_shift_n_cycle_through_inbox_sessions_and_wrap() {
        let mut app = app_with(vec![
            waiting("w1"),
            waiting("w2"),
            session("busy1"),
            session("busy2"),
        ]);
        let mut visited = Vec::new();

        for key in ['n', 'n', 'N', 'N'] {
            app.handle_key(press(KeyCode::Char(key)));
            visited.push(selected_session_id(&app).unwrap_or_default().to_owned());
        }

        assert_eq!(visited, ["w2", "w1", "w2", "w1"]);
    }

    #[test]
    fn n_jumps_from_a_working_session_to_the_next_inbox_session() {
        let mut app = app_with(vec![waiting("w1"), session("busy1"), session("busy2")]);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('n')));

        assert_eq!(selected_session_id(&app), Some("w1"));
    }

    #[test]
    fn n_without_inbox_sessions_keeps_the_selection() {
        let mut app = app_with(vec![session("busy1"), session("busy2")]);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('n')));

        assert_eq!(selected_session_id(&app), Some("busy2"));
    }

    fn finished_jump_status(app: &mut App, result: anyhow::Result<JumpOutcome>) -> JumpStatus {
        app.handle_key(press(KeyCode::Enter));
        app.take_jump_request();
        app.finish_jump(result);
        app.jump_status(Instant::now())
            .cloned()
            .expect("jump status is shown")
    }

    #[test]
    fn a_focused_jump_reports_success() {
        let mut app = app_with_sessions(1);

        let status = finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

        assert_eq!(status.kind, JumpStatusKind::Succeeded);
        assert_eq!(status.message, "jumped to s1");
    }

    #[test]
    fn an_app_only_jump_says_the_window_was_not_selected() {
        let mut app = app_with_sessions(1);

        let status = finished_jump_status(&mut app, Ok(JumpOutcome::AppActivated));

        assert_eq!(status.kind, JumpStatusKind::Succeeded);
        assert_eq!(
            status.message,
            "jumped to s1's app; its window was not selected"
        );
    }

    #[test]
    fn a_jump_with_a_hint_shows_the_hint() {
        let mut app = app_with_sessions(1);

        let status = finished_jump_status(
            &mut app,
            Ok(JumpOutcome::FocusedWithHint("enable remote control")),
        );

        assert_eq!(status.kind, JumpStatusKind::SucceededWithHint);
        assert_eq!(status.message, "jumped to s1; enable remote control");
    }

    #[test]
    fn a_failed_jump_reports_the_error_without_touching_refresh_errors() {
        let mut app = app_with_sessions(1);

        let status = finished_jump_status(&mut app, Err(anyhow::anyhow!("no such pane")));

        assert_eq!(status.kind, JumpStatusKind::Failed);
        assert_eq!(status.message, "jump to s1 failed: no such pane");
        assert_eq!(app.refresh_error(), None);
    }

    #[test]
    fn the_jump_status_expires() {
        let mut app = app_with_sessions(1);
        finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

        let later = Instant::now() + JUMP_STATUS_LIFETIME;

        assert_eq!(app.jump_status(later), None);
    }

    #[test]
    fn exit_on_jump_quits_after_a_successful_jump() {
        let mut app = app_with_sessions(1).exit_on_jump();

        finished_jump_status(&mut app, Ok(JumpOutcome::AppActivated));

        assert!(app.should_quit());
    }

    #[test]
    fn exit_on_jump_stays_open_after_a_failed_jump() {
        let mut app = app_with_sessions(1).exit_on_jump();

        finished_jump_status(&mut app, Err(anyhow::anyhow!("no window")));

        assert!(!app.should_quit());
    }
}
