use std::time::Instant;

use crossterm::event::KeyCode;

use crate::actions::{ActionRequest, ActionTask};
use crate::app::action_status::ACTION_STATUS_LIFETIME;
use crate::app::tests::{
    app_in_view, app_with, app_with_sessions, finished_jump_status, in_project, live_at, press,
    row_labels, select_label, session, status_message, subagent, with_open_command, with_subagents,
};
use crate::app::{ActionStatusKind, JumpRequest, ViewMode};
use crate::jump::JumpOutcome;
use crate::model::{Location, Session};

#[test]
fn enter_outside_search_requests_a_jump_to_the_selected_session() {
    let mut app = app_with_sessions(2);
    app.handle_key(press(KeyCode::Char('j')));

    app.handle_key(press(KeyCode::Enter));

    assert!(app.take_jump_request().is_some());
    let status = app.action_status(Instant::now()).expect("running status");
    assert_eq!(status.kind, ActionStatusKind::Running);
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
fn a_focused_jump_reports_success() {
    let mut app = app_with_sessions(1);

    let status = finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

    assert_eq!(status.kind, ActionStatusKind::Succeeded);
    assert_eq!(status.message, "jumped to s1");
}

#[test]
fn an_app_only_jump_says_the_window_was_not_selected() {
    let mut app = app_with_sessions(1);

    let status = finished_jump_status(&mut app, Ok(JumpOutcome::AppActivated));

    assert_eq!(status.kind, ActionStatusKind::Succeeded);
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

    assert_eq!(status.kind, ActionStatusKind::SucceededWithHint);
    assert_eq!(status.message, "jumped to s1; enable remote control");
}

#[test]
fn an_app_only_jump_with_a_reason_shows_the_reason() {
    let mut app = app_with_sessions(1);

    let status = finished_jump_status(
        &mut app,
        Ok(JumpOutcome::AppActivatedBecause("scripting is off".into())),
    );

    assert_eq!(status.kind, ActionStatusKind::SucceededWithHint);
    assert_eq!(status.message, "jumped to s1's app only: scripting is off");
}

#[test]
fn a_failed_jump_reports_the_error_without_touching_refresh_errors() {
    let mut app = app_with_sessions(1);

    let status = finished_jump_status(&mut app, Err(anyhow::anyhow!("no such pane")));

    assert_eq!(status.kind, ActionStatusKind::Failed);
    assert_eq!(status.message, "jump to s1 failed: no such pane");
    assert_eq!(app.refresh_error(), None);
}

#[test]
fn the_jump_status_expires() {
    let mut app = app_with_sessions(1);
    finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

    let later = Instant::now() + ACTION_STATUS_LIFETIME;

    assert_eq!(app.action_status(later), None);
}

#[test]
fn exit_on_jump_quits_after_a_successful_jump() {
    let mut app = app_with_sessions(1).exit_on_jump();

    finished_jump_status(&mut app, Ok(JumpOutcome::AppActivated));

    assert!(app.should_quit());
}

#[test]
fn exit_on_jump_stays_open_so_the_reason_can_be_read() {
    let mut app = app_with_sessions(1).exit_on_jump();

    finished_jump_status(
        &mut app,
        Ok(JumpOutcome::AppActivatedBecause("scripting is off".into())),
    );

    assert!(!app.should_quit());
}

#[test]
fn exit_on_jump_stays_open_after_a_failed_jump() {
    let mut app = app_with_sessions(1).exit_on_jump();

    finished_jump_status(&mut app, Err(anyhow::anyhow!("no window")));

    assert!(!app.should_quit());
}

#[test]
fn enter_on_a_subagent_jumps_to_its_session() {
    let mut app = app_with(vec![Session {
        location: Location::Tmux { pane: "%7".into() },
        cwd: "/work/busy".into(),
        ..with_subagents("busy", vec![subagent("live", true)])
    }]);
    select_label(&mut app, "agent:live");

    app.handle_key(press(KeyCode::Enter));

    assert_eq!(
        app.take_jump_request(),
        Some(JumpRequest {
            location: Location::Tmux { pane: "%7".into() },
            cwd: "/work/busy".into(),
        })
    );
}

#[test]
fn enter_on_a_group_of_one_jumps_to_its_session() {
    let mut app = app_in_view(ViewMode::Project, vec![in_project("alpha", session("a"))]);

    app.handle_key(press(KeyCode::Enter));

    assert!(app.take_jump_request().is_some());
}

#[test]
fn enter_on_a_group_of_several_folds_it_instead_of_jumping() {
    let mut app = app_in_view(
        ViewMode::Project,
        vec![
            in_project("alpha", session("a")),
            in_project("alpha", session("b")),
        ],
    );

    app.handle_key(press(KeyCode::Enter));

    assert_eq!(app.take_jump_request(), None);
    assert_eq!(row_labels(&app), ["group:alpha"]);
}

#[test]
fn a_requested_action_shows_a_running_status_until_it_finishes() {
    let mut app = with_open_command(app_with(vec![live_at("a", "/work/a")]), "goland {dir}");

    app.handle_key(press(KeyCode::Char('o')));

    let status = app.action_status(Instant::now()).expect("running status");
    assert_eq!(status.kind, ActionStatusKind::Running);
    assert_eq!(status.message, "opening…");
}

#[test]
fn an_action_is_not_requested_again_while_one_is_running() {
    let mut app = with_open_command(app_with(vec![live_at("a", "/work/a")]), "goland {dir}");
    app.handle_key(press(KeyCode::Char('o')));
    app.take_action_request();

    app.handle_key(press(KeyCode::Char('o')));

    assert_eq!(app.take_action_request(), None);
}

#[test]
fn an_action_can_be_requested_again_once_the_previous_one_finished() {
    let mut app = with_open_command(app_with(vec![live_at("a", "/work/a")]), "goland {dir}");
    app.handle_key(press(KeyCode::Char('o')));
    let request = app.take_action_request().expect("an action is requested");
    app.finish_action(&request, Ok(()));

    app.handle_key(press(KeyCode::Char('o')));

    assert!(app.take_action_request().is_some());
}

#[test]
fn finishing_a_copy_shows_the_success_message() {
    let mut app = app_with(vec![session("a")]);
    let request = ActionRequest {
        task: ActionTask::Copy("text".into()),
        success_message: "copied".into(),
    };

    app.finish_action(&request, Ok(()));

    assert_eq!(status_message(&app).as_deref(), Some("copied"));
}

#[test]
fn a_failed_copy_is_reported_with_its_reason() {
    let mut app = app_with(vec![session("a")]);
    let request = ActionRequest {
        task: ActionTask::Copy("text".into()),
        success_message: "copied".into(),
    };

    app.finish_action(&request, Err(anyhow::anyhow!("no clipboard tool found")));

    assert_eq!(
        status_message(&app).as_deref(),
        Some("couldn't copy: no clipboard tool found")
    );
}
