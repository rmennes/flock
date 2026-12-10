use crossterm::event::KeyCode;

use crate::app::tests::{
    app_in_view, app_with, app_with_refreshes, app_with_sessions, ctrl, in_project, press,
    row_labels, selected_label, selected_session_id, session, subagent, type_text,
    visible_session_ids, with_subagents,
};
use crate::app::{JumpRequest, ViewMode};
use crate::model::{Location, Session, Subagent};
use crate::search::QueryInput;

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
fn search_keeps_the_group_header_and_selects_the_matching_session() {
    let mut app = app_in_view(
        ViewMode::Project,
        vec![
            in_project("alpha", session("abtop")),
            in_project("beta", session("flock")),
        ],
    );
    app.handle_key(press(KeyCode::Char('-')));
    app.handle_key(press(KeyCode::Char('/')));

    type_text(&mut app, "flock");

    assert_eq!(row_labels(&app), ["group:beta", "session:flock"]);
    assert_eq!(selected_label(&app), "session:flock");
}

#[test]
fn search_matches_subagents_on_type_and_description() {
    let mut app = app_with(vec![
        with_subagents(
            "busy",
            vec![
                subagent("reader", false),
                Subagent {
                    agent_type: "code-reviewer".into(),
                    ..subagent("reviewer", false)
                },
            ],
        ),
        session("other"),
    ]);
    app.handle_key(press(KeyCode::Char('/')));

    type_text(&mut app, "reviewer");

    assert_eq!(row_labels(&app), ["session:busy", "agent:reviewer"]);
}
