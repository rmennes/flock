use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::App;
use crate::config::Config;
use crate::model::{Attention, EpochMillis, Session};
use crate::provider::FixedProvider;

const LONG_AGO: Option<EpochMillis> = Some(EpochMillis(1_000));

fn session(name: &str, attention: Attention, status_updated_at: Option<EpochMillis>) -> Session {
    Session {
        session_id: name.into(),
        name: name.into(),
        attention,
        status_updated_at,
        ..Session::default()
    }
}

fn app_showing(sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
    app.refresh();
    app
}

fn hiding_after_thirty_minutes(sessions: Vec<Session>) -> App {
    let mut app = app_showing(sessions);
    app.change_idle_hiding(30);
    app
}

fn shown_names(app: &App) -> Vec<&str> {
    let mut names: Vec<&str> = app
        .visible_sessions()
        .map(|(session, _)| session.name.as_str())
        .collect();
    names.sort_unstable();
    names
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

#[test]
fn long_idle_sessions_stay_listed_until_hiding_is_turned_on() {
    let app = app_showing(vec![session("stale", Attention::Idle, LONG_AGO)]);

    assert_eq!(shown_names(&app), ["stale"]);
    assert_eq!(app.hidden_idle_count(), 0);
}

#[test]
fn only_sessions_idle_longer_than_the_limit_are_hidden() {
    let app = hiding_after_thirty_minutes(vec![
        session("stale", Attention::Idle, LONG_AGO),
        session("recent", Attention::Idle, Some(EpochMillis::now())),
        session("waiting", Attention::NeedsAnswer, LONG_AGO),
        session("working", Attention::Working, LONG_AGO),
        session("unknown", Attention::Idle, None),
    ]);

    assert_eq!(
        shown_names(&app),
        ["recent", "unknown", "waiting", "working"]
    );
    assert_eq!(app.rows().len(), 4);
    assert_eq!(app.hidden_idle_count(), 1);
}

#[test]
fn a_search_finds_hidden_sessions() {
    let mut app = hiding_after_thirty_minutes(vec![session("stale", Attention::Idle, LONG_AGO)]);

    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Char('s'));

    assert_eq!(shown_names(&app), ["stale"]);
    assert_eq!(app.hidden_idle_count(), 0);
}

#[test]
fn a_pinned_session_is_never_hidden() {
    let mut app = app_showing(vec![session("stale", Attention::Idle, LONG_AGO)]);
    app.handle_pin_key();

    app.change_idle_hiding(30);

    assert_eq!(shown_names(&app), ["stale"]);
}

#[test]
fn turning_hiding_off_brings_the_sessions_back() {
    let mut app = hiding_after_thirty_minutes(vec![session("stale", Attention::Idle, LONG_AGO)]);

    app.apply_config(&Config::default());

    assert_eq!(shown_names(&app), ["stale"]);
    assert_eq!(app.hidden_idle_count(), 0);
}
