use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::tests::{
    app_with, app_with_sessions, finished_jump_status, press, session, status_message,
};
use crate::app::{ActionStatusKind, App, ErrorSeverity, FooterMessage};
use crate::jump::JumpOutcome;
use crate::model::{Session, SessionProcess};

#[test]
fn a_key_press_clears_a_succeeded_status() {
    let mut app = app_with_sessions(1);
    finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

    app.handle_key(press(KeyCode::Char('j')));

    assert_eq!(app.action_status(Instant::now()), None);
}

#[test]
fn a_key_press_clears_a_failed_status() {
    let mut app = app_with_sessions(1);
    finished_jump_status(&mut app, Err(anyhow::anyhow!("no such pane")));

    app.handle_key(press(KeyCode::Char('j')));

    assert_eq!(app.action_status(Instant::now()), None);
}

#[test]
fn a_running_status_survives_a_key_press() {
    let mut app = app_with_sessions(2);
    app.handle_key(press(KeyCode::Enter));

    app.handle_key(press(KeyCode::Char('j')));

    let status = app.action_status(Instant::now()).expect("running status");
    assert_eq!(status.kind, ActionStatusKind::Running);
}

#[test]
fn the_key_that_produces_a_status_keeps_it() {
    let mut app = app_with_sessions(1);
    finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

    app.handle_key(press(KeyCode::Char('o')));

    let message = status_message(&app).expect("a refusal");
    assert!(message.contains("open_command"), "{message}");
}

#[test]
fn a_key_release_leaves_the_status_alone() {
    let mut app = app_with_sessions(1);
    finished_jump_status(&mut app, Ok(JumpOutcome::Focused));
    let release = KeyEvent::new_with_kind(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
        KeyEventKind::Release,
    );

    app.handle_key(release);

    assert!(app.action_status(Instant::now()).is_some());
}

fn app_showing_every_footer_message() -> App {
    let mut app = app_with(vec![Session {
        process: Some(SessionProcess {
            pid: 4242,
            start_time: "Mon Dec  7 14:26:39 2026".into(),
        }),
        ..session("a")
    }]);
    app.report_watch_error(&anyhow::anyhow!("watch broke"));
    app.diagnostics.refresh_error = Some("refresh broke".into());
    app.handle_key(press(KeyCode::Char('x')));
    app.show_action_status(ActionStatusKind::Failed, "jump broke".into());
    app
}

#[test]
fn a_kill_confirmation_beats_every_other_footer_message() {
    let app = app_showing_every_footer_message();

    assert!(matches!(
        app.footer_message(Instant::now()),
        Some(FooterMessage::KillConfirmation(_))
    ));
}

#[test]
fn an_action_status_beats_a_refresh_error() {
    let mut app = app_showing_every_footer_message();
    app.overlay = None;

    assert!(matches!(
        app.footer_message(Instant::now()),
        Some(FooterMessage::ActionStatus(_))
    ));
}

#[test]
fn a_refresh_error_beats_the_watch_warning_and_is_an_error() {
    let mut app = app_showing_every_footer_message();
    app.overlay = None;
    app.action_status = None;

    assert!(matches!(
        app.footer_message(Instant::now()),
        Some(FooterMessage::Error {
            text: "refresh broke",
            severity: ErrorSeverity::Error,
        })
    ));
}

#[test]
fn the_watch_warning_shows_alone_with_warning_severity() {
    let mut app = app_showing_every_footer_message();
    app.overlay = None;
    app.action_status = None;
    app.diagnostics.refresh_error = None;

    assert!(matches!(
        app.footer_message(Instant::now()),
        Some(FooterMessage::Error {
            text: "file watcher: watch broke",
            severity: ErrorSeverity::Warning,
        })
    ));
}
