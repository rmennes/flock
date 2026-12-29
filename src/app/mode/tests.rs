use crossterm::event::KeyCode;

use super::{Mode, Overlay};
use crate::app::tests::{app_with, press, session, type_text};
use crate::app::{App, KillRequest};
use crate::demo;
use crate::model::{Agent, Session, SessionProcess};
use crate::search::QueryInput;

fn killable_session() -> Session {
    Session {
        process: Some(SessionProcess {
            pid: 11,
            start_time: "Mon Dec  7 14:26:39 2026".into(),
        }),
        ..session("a")
    }
}

fn app_with_a_killable_session() -> App {
    app_with(vec![killable_session()])
}

fn kill_request() -> KillRequest {
    KillRequest {
        session_name: "a".into(),
        agent: Agent::Claude,
        process: SessionProcess {
            pid: 11,
            start_time: "t".into(),
        },
        subagent_type: None,
    }
}

fn open_detail(app: &mut App) {
    app.handle_key(press(KeyCode::Tab));
    assert!(app.detail_view().is_some());
}

fn open_history() -> App {
    let mut app = App::new(Vec::new()).with_fixed_history(demo::history_rows());
    app.handle_key(press(KeyCode::Char('H')));
    assert!(app.history().is_some());
    app
}

fn is_browsing(app: &App) -> bool {
    matches!(app.mode, Mode::Browse)
}

#[test]
fn the_help_popup_opens_over_browse_and_closing_it_returns_to_browse() {
    let mut app = app_with_a_killable_session();

    app.handle_key(press(KeyCode::Char('?')));
    assert!(app.is_help_open());
    app.handle_key(press(KeyCode::Esc));

    assert!(!app.is_help_open());
    assert!(is_browsing(&app));
}

#[test]
fn the_help_popup_opens_over_the_detail_view_and_closing_it_returns_to_the_view() {
    let mut app = app_with_a_killable_session();
    open_detail(&mut app);

    app.handle_key(press(KeyCode::Char('?')));
    assert!(app.is_help_open());
    app.handle_key(press(KeyCode::Char('?')));

    assert!(!app.is_help_open());
    assert!(app.detail_view().is_some());
}

#[test]
fn the_help_popup_opens_over_the_history_screen_and_closing_it_returns_to_the_screen() {
    let mut app = open_history();

    app.handle_key(press(KeyCode::Char('?')));
    assert!(app.is_help_open());
    app.handle_key(press(KeyCode::Char('q')));

    assert!(!app.is_help_open());
    assert!(app.history().is_some());
}

#[test]
fn the_copy_menu_opens_over_browse_and_the_detail_view_and_returns_to_them() {
    let mut app = app_with_a_killable_session();
    app.handle_key(press(KeyCode::Char('y')));
    assert!(app.is_copy_menu_open());
    app.handle_key(press(KeyCode::Esc));
    assert!(is_browsing(&app));
    assert!(!app.is_copy_menu_open());

    open_detail(&mut app);
    app.handle_key(press(KeyCode::Char('y')));
    assert!(app.is_copy_menu_open());
    app.handle_key(press(KeyCode::Esc));

    assert!(!app.is_copy_menu_open());
    assert!(app.detail_view().is_some());
}

#[test]
fn a_kill_confirmation_opens_over_the_detail_view_and_cancelling_returns_to_it() {
    let mut app = app_with_a_killable_session();
    open_detail(&mut app);

    app.handle_key(press(KeyCode::Char('x')));
    assert!(app.kill_confirmation().is_some());
    app.handle_key(press(KeyCode::Esc));

    assert_eq!(app.kill_confirmation(), None);
    assert!(app.detail_view().is_some());
}

#[test]
fn the_history_screen_opens_no_copy_menu_or_kill_confirmation() {
    let mut app = open_history();

    app.open_overlay(Overlay::CopyMenu);
    app.open_overlay(Overlay::KillConfirmation(kill_request()));

    assert_eq!(app.overlay, None);
}

#[test]
fn searching_and_renaming_open_no_popup_over_their_input() {
    let mut app = app_with_a_killable_session();
    app.handle_key(press(KeyCode::Char('/')));
    app.open_overlay(Overlay::Help);
    assert_eq!(app.overlay, None);

    app.handle_key(press(KeyCode::Esc));
    app.handle_key(press(KeyCode::Char('r')));
    assert!(app.rename_input().is_some());
    app.open_overlay(Overlay::Help);

    assert_eq!(app.overlay, None);
}

#[test]
fn a_question_mark_typed_into_a_search_or_rename_input_is_text() {
    let mut app = app_with_a_killable_session();
    app.handle_key(press(KeyCode::Char('/')));
    app.handle_key(press(KeyCode::Char('?')));
    assert_eq!(app.search_query().map(QueryInput::text), Some("?"));

    app.handle_key(press(KeyCode::Esc));
    app.handle_key(press(KeyCode::Char('r')));
    app.handle_key(press(KeyCode::Char('?')));

    assert_eq!(app.rename_input().map(QueryInput::text), Some("?"));
    assert_eq!(app.overlay, None);
}

#[test]
fn a_popup_that_is_open_opens_no_second_popup() {
    let mut app = app_with_a_killable_session();
    app.handle_key(press(KeyCode::Char('?')));
    for key in ['x', 'y'] {
        app.handle_key(press(KeyCode::Char(key)));
    }
    assert_eq!(app.overlay, Some(Overlay::Help));
    app.handle_key(press(KeyCode::Esc));

    app.handle_key(press(KeyCode::Char('y')));
    app.handle_key(press(KeyCode::Char('?')));
    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.overlay, Some(Overlay::CopyMenu));
}

#[test]
fn entering_a_mode_closes_a_popup_that_cannot_stand_over_it() {
    let mut app = app_with_a_killable_session();
    app.open_overlay(Overlay::CopyMenu);

    app.enter_mode(Mode::Search(QueryInput::default()));

    assert_eq!(app.overlay, None);
}

#[test]
fn entering_a_mode_keeps_a_popup_that_can_stand_over_it() {
    let mut app = app_with_a_killable_session();
    open_detail(&mut app);
    app.open_overlay(Overlay::Help);

    app.enter_mode(Mode::Browse);

    assert!(app.is_help_open());
}

#[test]
fn keys_that_open_a_mode_are_text_while_searching() {
    let mut app = app_with_a_killable_session();
    app.handle_key(press(KeyCode::Char('/')));

    type_text(&mut app, "Hri");

    assert_eq!(app.search_query().map(QueryInput::text), Some("Hri"));
    assert!(app.rename_input().is_none());
    assert!(app.history().is_none());
    assert!(app.detail_view().is_none());
}

#[test]
fn keys_that_open_a_mode_are_text_while_renaming() {
    let mut app = app_with_a_killable_session();
    app.handle_key(press(KeyCode::Char('r')));

    type_text(&mut app, "H/i");

    assert_eq!(app.rename_input().map(QueryInput::text), Some("H/i"));
    assert!(app.search_query().is_none());
    assert!(app.history().is_none());
    assert!(app.detail_view().is_none());
}

#[test]
fn the_detail_view_opens_no_other_mode() {
    let mut app = app_with_a_killable_session();
    open_detail(&mut app);

    type_text(&mut app, "/rH");

    assert!(app.detail_view().is_some());
    assert!(app.search_query().is_none());
    assert!(app.rename_input().is_none());
    assert!(app.history().is_none());
}

#[test]
fn only_a_non_empty_search_query_counts_as_filtering() {
    let mut app = app_with_a_killable_session();
    assert!(!app.is_filtering());

    app.handle_key(press(KeyCode::Char('/')));
    assert!(!app.is_filtering());
    app.handle_key(press(KeyCode::Char('a')));

    assert!(app.is_filtering());
}
