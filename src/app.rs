use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::model::Session;
use crate::provider::{self, Provider};

pub struct App {
    providers: Vec<Box<dyn Provider>>,
    sessions: Vec<Session>,
    selected: usize,
    refresh_error: Option<String>,
    should_quit: bool,
}

impl App {
    pub fn new(providers: Vec<Box<dyn Provider>>) -> Self {
        Self {
            providers,
            sessions: Vec::new(),
            selected: 0,
            refresh_error: None,
            should_quit: false,
        }
    }

    /// Re-collects sessions from every provider. On failure the previous sessions stay on
    /// screen and the error is kept for the footer.
    pub fn refresh(&mut self) {
        match provider::collect_all(&mut self.providers) {
            Ok(sessions) => {
                self.sessions = sessions;
                self.refresh_error = None;
            }
            Err(error) => self.refresh_error = Some(format!("{error:#}")),
        }
        self.selected = self.selected.min(self.sessions.len().saturating_sub(1));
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
    use super::*;
    use crate::provider::FixedProvider;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn app_with_sessions(count: u32) -> App {
        let sessions = (1..=count)
            .map(|pid| Session {
                pid,
                ..Session::default()
            })
            .collect();
        let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
        app.refresh();
        app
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
