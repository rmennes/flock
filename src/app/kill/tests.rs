use std::time::Instant;

use crossterm::event::KeyCode;

use crate::app::tests::{
    app_in_view, app_with, finished_one_per_minute, in_project, press, select_label,
    selected_session_id, session, status_message, subagent,
};
use crate::app::{ActionStatusKind, App, KillRequest, ViewMode};
use crate::model::{Attention, Session};
use crate::search::QueryInput;

const START_TIME: &str = "Mon Dec  7 14:26:39 2026";

fn killable(session_id: &str, pid: u32) -> Session {
    Session {
        pid,
        process_start_time: Some(START_TIME.into()),
        ..session(session_id)
    }
}

fn kill_request(session_name: &str, pid: u32) -> KillRequest {
    KillRequest {
        session_name: session_name.into(),
        pid,
        process_start_time: START_TIME.into(),
        subagent_type: None,
    }
}

#[test]
fn x_asks_to_confirm_killing_the_selected_session() {
    let mut app = app_with(vec![killable("a", 11), killable("b", 22)]);
    app.handle_key(press(KeyCode::Char('j')));

    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.kill_confirmation(), Some(&kill_request("b", 22)));
    assert_eq!(app.take_kill_request(), None);
}

#[test]
fn y_confirms_the_kill() {
    let mut app = app_with(vec![killable("a", 11)]);
    app.handle_key(press(KeyCode::Char('x')));

    app.handle_key(press(KeyCode::Char('y')));

    assert_eq!(app.take_kill_request(), Some(kill_request("a", 11)));
    assert_eq!(app.kill_confirmation(), None);
}

#[test]
fn any_other_key_cancels_the_kill_without_acting_on_it() {
    let mut app = app_with(vec![killable("a", 11), killable("b", 22)]);
    app.handle_key(press(KeyCode::Char('x')));

    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Char('y')));

    assert_eq!(app.kill_confirmation(), None);
    assert_eq!(app.take_kill_request(), None);
    assert_eq!(selected_session_id(&app), Some("a"));
}

#[test]
fn q_while_confirming_cancels_instead_of_quitting() {
    let mut app = app_with(vec![killable("a", 11)]);
    app.handle_key(press(KeyCode::Char('x')));

    app.handle_key(press(KeyCode::Char('q')));

    assert!(!app.should_quit());
    assert_eq!(app.kill_confirmation(), None);
}

#[test]
fn x_on_a_subagent_kills_its_session() {
    let mut app = app_with(vec![Session {
        subagents: vec![subagent("live", true)],
        ..killable("busy", 33)
    }]);
    select_label(&mut app, "agent:live");

    app.handle_key(press(KeyCode::Char('x')));

    let expected = KillRequest {
        subagent_type: Some("Explore".into()),
        ..kill_request("busy", 33)
    };
    assert_eq!(app.kill_confirmation(), Some(&expected));
}

#[test]
fn x_on_a_group_of_one_kills_its_session() {
    let mut app = app_in_view(
        ViewMode::Project,
        vec![in_project("alpha", killable("a", 11))],
    );

    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.kill_confirmation(), Some(&kill_request("a", 11)));
}

#[test]
fn x_on_a_group_of_several_asks_for_a_single_session() {
    let mut app = app_in_view(
        ViewMode::Project,
        vec![
            in_project("alpha", killable("a", 11)),
            in_project("alpha", killable("b", 22)),
        ],
    );

    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.kill_confirmation(), None);
    assert_eq!(
        status_message(&app).as_deref(),
        Some("select a single session to kill")
    );
}

#[test]
fn x_on_an_ended_session_explains_there_is_nothing_to_kill() {
    let mut app = app_with(vec![Session {
        attention: Attention::Ended,
        ..killable("a", 11)
    }]);

    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.kill_confirmation(), None);
    assert_eq!(
        status_message(&app).as_deref(),
        Some("a has ended, so there is nothing to kill")
    );
}

#[test]
fn x_on_an_earlier_subagents_row_asks_for_a_single_session() {
    let mut app = app_with(vec![Session {
        subagents: finished_one_per_minute(5),
        ..killable("busy", 33)
    }]);
    app.handle_key(press(KeyCode::Char('+')));
    select_label(&mut app, "earlier:2");

    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.kill_confirmation(), None);
    assert_eq!(
        status_message(&app).as_deref(),
        Some("select a single session to kill")
    );
}

#[test]
fn a_session_without_a_known_start_time_is_not_offered_for_killing() {
    let mut app = app_with(vec![session("a")]);

    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.kill_confirmation(), None);
    assert_eq!(
        status_message(&app).as_deref(),
        Some("cannot kill a: its process start time is unknown")
    );
}

#[test]
fn x_in_the_detail_view_kills_its_session_and_keeps_the_view_open() {
    let mut app = app_with(vec![killable("a", 11), killable("b", 22)]);
    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Tab));

    app.handle_key(press(KeyCode::Char('x')));
    app.handle_key(press(KeyCode::Char('y')));

    assert_eq!(app.take_kill_request(), Some(kill_request("b", 22)));
    assert!(app.detail_view().is_some());
}

#[test]
fn x_is_typed_into_the_query_while_searching() {
    let mut app = app_with(vec![killable("a", 11)]);
    app.handle_key(press(KeyCode::Char('/')));

    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.search_query().map(QueryInput::text), Some("x"));
    assert_eq!(app.kill_confirmation(), None);
}

#[test]
fn a_finished_kill_reports_the_signal_sent() {
    let mut app = app_with(vec![killable("a", 11)]);

    app.finish_kill(&kill_request("a", 11), Ok(()));

    let status = app.action_status(Instant::now()).expect("kill status");
    assert_eq!(status.kind, ActionStatusKind::Succeeded);
    assert_eq!(status.message, "sent SIGTERM to a (pid 11)");
}

fn confirm_kill_of_selected(app: &mut App) {
    app.handle_key(press(KeyCode::Char('x')));
    app.handle_key(press(KeyCode::Char('y')));
}

#[test]
fn a_confirmed_kill_shows_a_running_status_until_it_finishes() {
    let mut app = app_with(vec![killable("a", 11)]);

    confirm_kill_of_selected(&mut app);

    let status = app.action_status(Instant::now()).expect("running status");
    assert_eq!(status.kind, ActionStatusKind::Running);
    assert_eq!(status.message, "killing a…");
}

#[test]
fn a_kill_is_not_asked_again_while_one_is_running() {
    let mut app = app_with(vec![killable("a", 11)]);
    confirm_kill_of_selected(&mut app);
    app.take_kill_request();

    app.handle_key(press(KeyCode::Char('x')));

    assert_eq!(app.kill_confirmation(), None);
    assert_eq!(app.take_kill_request(), None);
}

#[test]
fn a_kill_can_be_asked_again_once_the_previous_one_finished() {
    let mut app = app_with(vec![killable("a", 11)]);
    confirm_kill_of_selected(&mut app);
    let request = app.take_kill_request().expect("a kill is requested");
    app.finish_kill(&request, Ok(()));

    confirm_kill_of_selected(&mut app);

    assert_eq!(app.take_kill_request(), Some(kill_request("a", 11)));
}

#[test]
fn a_failed_kill_reports_why() {
    let mut app = app_with(vec![killable("a", 11)]);

    app.finish_kill(
        &kill_request("a", 11),
        Err(anyhow::anyhow!("process 11 has exited")),
    );

    let status = app.action_status(Instant::now()).expect("kill status");
    assert_eq!(status.kind, ActionStatusKind::Failed);
    assert_eq!(status.message, "kill a failed: process 11 has exited");
}
