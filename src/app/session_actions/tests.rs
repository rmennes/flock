use crossterm::event::KeyCode;

use crate::actions::{ActionTask, CopyTarget};
use crate::app::tests::{app_with, live_at, press, session, status_message, with_open_command};
use crate::command_line::CommandLine;
use crate::model::{Attention, Session};

#[test]
fn o_requests_launching_the_open_command_on_the_selected_directory() {
    let mut app = with_open_command(app_with(vec![live_at("a", "/work/a")]), "goland {dir}");

    app.handle_key(press(KeyCode::Char('o')));

    let request = app.take_action_request().expect("an action is requested");
    assert_eq!(
        request.task,
        ActionTask::Launch(CommandLine::new("goland", ["/work/a"]))
    );
}

#[test]
fn o_without_an_open_command_points_at_the_config_key() {
    let mut app = app_with(vec![live_at("a", "/work/a")]);

    app.handle_key(press(KeyCode::Char('o')));

    assert_eq!(app.take_action_request(), None);
    let message = status_message(&app).expect("a message is shown");
    assert!(message.contains("[actions] open_command"), "{message}");
}

#[test]
fn o_on_an_ended_session_does_nothing_but_say_so() {
    let ended = Session {
        attention: Attention::Ended,
        ..live_at("a", "/work/a")
    };
    let mut app = with_open_command(app_with(vec![ended]), "goland {dir}");

    app.handle_key(press(KeyCode::Char('o')));

    assert_eq!(app.take_action_request(), None);
    assert_eq!(
        status_message(&app).as_deref(),
        Some("select a live session first")
    );
}

#[test]
fn capital_o_requests_opening_the_pull_request_in_the_browser() {
    let mut app = app_with(vec![Session {
        pr_url: Some("https://github.com/acme/app/pull/7".into()),
        ..session("a")
    }]);

    app.handle_key(press(KeyCode::Char('O')));

    let request = app.take_action_request().expect("an action is requested");
    let ActionTask::Launch(command) = request.task else {
        panic!("expected a launch");
    };
    assert_eq!(command.args, ["https://github.com/acme/app/pull/7"]);
}

#[test]
fn capital_o_without_a_pull_request_says_so() {
    let mut app = app_with(vec![session("a")]);

    app.handle_key(press(KeyCode::Char('O')));

    assert_eq!(app.take_action_request(), None);
    assert_eq!(
        status_message(&app).as_deref(),
        Some("a has no pull request")
    );
}

#[test]
fn y_opens_the_copy_menu_and_a_target_key_requests_the_copy() {
    let mut app = app_with(vec![live_at("a", "/work/a")]);

    app.handle_key(press(KeyCode::Char('y')));
    assert!(app.is_copy_menu_open());
    app.handle_key(press(KeyCode::Char('c')));

    assert!(!app.is_copy_menu_open());
    let request = app.take_action_request().expect("an action is requested");
    assert_eq!(request.task, ActionTask::Copy("cd /work/a".into()));
}

#[test]
fn a_copy_target_without_data_keeps_the_menu_open_and_requests_nothing() {
    let mut app = app_with(vec![session("a")]);
    app.handle_key(press(KeyCode::Char('y')));

    app.handle_key(press(KeyCode::Char('b')));

    assert!(app.is_copy_menu_open());
    assert_eq!(app.take_action_request(), None);
    assert!(!app.can_copy(CopyTarget::Branch));
}

#[test]
fn esc_closes_the_copy_menu_without_quitting() {
    let mut app = app_with(vec![session("a")]);
    app.handle_key(press(KeyCode::Char('y')));

    app.handle_key(press(KeyCode::Esc));
    app.handle_key(press(KeyCode::Char('q')));

    assert!(!app.is_copy_menu_open());
    assert!(app.should_quit());
}

#[test]
fn the_detail_view_opens_and_copies_too() {
    let mut app = app_with(vec![live_at("a", "/work/a")]);
    app.handle_key(press(KeyCode::Tab));

    app.handle_key(press(KeyCode::Char('y')));
    app.handle_key(press(KeyCode::Char('p')));

    let request = app.take_action_request().expect("an action is requested");
    assert_eq!(request.task, ActionTask::Copy("/work/a".into()));
}

#[test]
fn each_copy_target_names_what_was_copied() {
    let mut app = app_with(vec![Session {
        git_branch: Some("main".into()),
        pr_url: Some("https://github.com/acme/app/pull/1".into()),
        ..session("a")
    }]);
    let mut messages = Vec::new();

    for target in CopyTarget::ALL {
        app.handle_key(press(KeyCode::Char('y')));
        app.handle_key(press(KeyCode::Char(target.key())));
        let request = app.take_action_request().expect("a copy is requested");
        app.finish_action(&request, Ok(()));
        messages.push(request.success_message);
    }

    assert_eq!(
        messages,
        [
            "copied path",
            "copied branch",
            "copied PR URL",
            "copied cd command"
        ]
    );
}
