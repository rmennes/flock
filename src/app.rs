use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::model::Session;
use crate::provider::{self, Provider};

pub struct App {
    providers: Vec<Box<dyn Provider>>,
    sessions: Vec<Session>,
    selected: usize,
    refresh_error: Option<String>,
    watch_error: Option<String>,
    should_quit: bool,
}

impl App {
    pub fn new(providers: Vec<Box<dyn Provider>>) -> Self {
        Self {
            providers,
            sessions: Vec::new(),
            selected: 0,
            refresh_error: None,
            watch_error: None,
            should_quit: false,
        }
    }

    /// Re-collects sessions from every provider. On failure the previous sessions stay on
    /// screen and the error is kept for the footer. The selection follows the selected
    /// session to its new position; if it ended, the row at the same position is selected.
    pub fn refresh(&mut self) {
        let selected_session_id = self
            .selected_session()
            .map(|session| session.session_id.clone());
        match provider::collect_all(&mut self.providers) {
            Ok(sessions) => {
                self.sessions = sessions;
                self.refresh_error = None;
            }
            Err(error) => self.refresh_error = Some(format!("{error:#}")),
        }
        let new_position = selected_session_id.and_then(|session_id| {
            self.sessions
                .iter()
                .position(|session| session.session_id == session_id)
        });
        self.selected = new_position
            .unwrap_or(self.selected)
            .min(self.sessions.len().saturating_sub(1));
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
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.should_quit = true
            }
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('j') | KeyCode::Down => self.select_next(),
            KeyCode::Char('k') | KeyCode::Up => self.select_previous(),
            _ => {}
        }
    }

    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    pub fn selected_index(&self) -> Option<usize> {
        if self.sessions.is_empty() {
            return None;
        }
        Some(self.selected)
    }

    pub fn selected_session(&self) -> Option<&Session> {
        self.selected_index().map(|index| &self.sessions[index])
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

    fn select_next(&mut self) {
        if self.selected + 1 < self.sessions.len() {
            self.selected += 1;
        }
    }

    fn select_previous(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::provider::FixedProvider;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn session(session_id: &str) -> Session {
        Session {
            session_id: session_id.into(),
            ..Session::default()
        }
    }

    fn app_with_sessions(count: u32) -> App {
        let sessions = (1..=count)
            .map(|pid| Session {
                pid,
                ..session(&format!("s{pid}"))
            })
            .collect();
        let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
        app.refresh();
        app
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

        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));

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
}
