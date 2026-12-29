use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use crossterm::event::KeyCode;

use crate::app::App;
use crate::app::scripted_provider::ScriptedProvider;
use crate::app::tests::{app_with, press, selected_session_id, session, status_message, waiting};
use crate::model::{Attention, AttentionSource, EpochMillis, Session};
use crate::seen::SeenStore;

fn finished(session_id: &str, status_time: u64) -> Session {
    Session {
        attention: Attention::Idle,
        attention_source: AttentionSource::Reported,
        status_updated_at: Some(EpochMillis(status_time)),
        model: Some("claude-sonnet-5-5".into()),
        ..session(session_id)
    }
}

fn seen_path(directory: &tempfile::TempDir) -> PathBuf {
    directory.path().join("seen.json")
}

fn tracking_app(directory: &tempfile::TempDir, batches: Vec<Vec<Session>>) -> App {
    let mut app = App::new(vec![Box::new(ScriptedProvider(batches.into()))])
        .track_unread(Some(seen_path(directory)));
    app.refresh();
    app
}

fn attention_of(app: &App, session_id: &str) -> Attention {
    app.sessions()
        .iter()
        .find(|session| session.session_id == session_id)
        .map(|session| session.attention)
        .unwrap_or_else(|| panic!("no session {session_id}"))
}

/// The file of a user who has tracked the scripted provider's sessions before.
fn seed_existing_file(directory: &tempfile::TempDir) {
    let mut store = SeenStore::load(seen_path(directory)).expect("store loads");
    let listed_before = HashSet::from(["before".to_owned()]);
    store.seed([("scripted", &listed_before)], &[]);
    store.save(&[]).expect("save succeeds");
}

#[test]
fn without_tracking_a_finished_session_stays_idle_and_no_file_is_written() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut app = app_with(vec![finished("a", 100)]);

    app.handle_key(press(KeyCode::Char('d')));

    assert_eq!(attention_of(&app, "a"), Attention::Idle);
    assert!(!seen_path(&directory).exists());
    assert!(!app.is_tracking_unread());
}

#[test]
fn the_first_run_marks_existing_idle_sessions_seen_and_writes_the_file() {
    let directory = tempfile::tempdir().expect("temp dir");

    let app = tracking_app(&directory, vec![vec![finished("old", 100)]]);

    assert_eq!(attention_of(&app, "old"), Attention::Idle);
    assert!(seen_path(&directory).exists());
    assert_eq!(app.seen_error(), None);
}

#[test]
fn a_session_finishing_after_the_first_run_is_unread() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut app = tracking_app(
        &directory,
        vec![
            vec![finished("a", 100)],
            vec![finished("a", 100), finished("b", 200)],
        ],
    );

    app.refresh();

    assert_eq!(attention_of(&app, "a"), Attention::Idle);
    assert_eq!(attention_of(&app, "b"), Attention::Unread);
}

#[test]
fn with_an_existing_file_every_unseen_finished_session_is_unread() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);

    let app = tracking_app(&directory, vec![vec![finished("a", 100)]]);

    assert_eq!(attention_of(&app, "a"), Attention::Unread);
}

#[test]
fn a_session_that_is_not_idle_is_not_unread() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let working = Session {
        attention: Attention::Working,
        ..finished("a", 100)
    };

    let app = tracking_app(&directory, vec![vec![working]]);

    assert_eq!(attention_of(&app, "a"), Attention::Working);
}

#[test]
fn dismissing_marks_the_session_seen_at_once_and_it_stays_seen_after_a_refresh() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);

    app.handle_key(press(KeyCode::Char('d')));
    assert_eq!(attention_of(&app, "a"), Attention::Idle);
    app.refresh();

    assert_eq!(attention_of(&app, "a"), Attention::Idle);
}

#[test]
fn a_dismissed_session_is_unread_again_when_it_finishes_another_turn() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(
        &directory,
        vec![vec![finished("a", 100)], vec![finished("a", 200)]],
    );
    app.handle_key(press(KeyCode::Char('d')));

    app.refresh();

    assert_eq!(attention_of(&app, "a"), Attention::Unread);
}

#[test]
fn dismissing_survives_a_restart() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);
    app.handle_key(press(KeyCode::Char('d')));

    let restarted = tracking_app(&directory, vec![vec![finished("a", 100)]]);

    assert_eq!(attention_of(&restarted, "a"), Attention::Idle);
}

#[test]
fn dismissing_selects_the_next_row_instead_of_following_the_dismissed_session() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(
        &directory,
        vec![vec![
            finished("a", 300),
            finished("b", 200),
            finished("c", 100),
        ]],
    );
    let dismissed = selected_session_id(&app).map(str::to_owned);
    app.handle_key(press(KeyCode::Char('j')));
    let next = selected_session_id(&app).map(str::to_owned);
    app.handle_key(press(KeyCode::Char('k')));

    app.handle_key(press(KeyCode::Char('d')));

    assert_ne!(selected_session_id(&app).map(str::to_owned), dismissed);
    assert_eq!(selected_session_id(&app).map(str::to_owned), next);
}

#[test]
fn dismissing_the_last_row_selects_the_one_before_it() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(
        &directory,
        vec![vec![finished("a", 300), finished("b", 200)]],
    );
    let first = selected_session_id(&app).map(str::to_owned);
    app.handle_key(press(KeyCode::Char('j')));

    app.handle_key(press(KeyCode::Char('d')));

    assert_eq!(selected_session_id(&app).map(str::to_owned), first);
}

#[test]
fn dismissing_a_session_that_is_not_unread_changes_nothing() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let working = Session {
        attention: Attention::Working,
        ..finished("a", 100)
    };
    let mut app = tracking_app(&directory, vec![vec![working], vec![finished("a", 100)]]);

    app.handle_key(press(KeyCode::Char('d')));
    app.refresh();

    assert_eq!(attention_of(&app, "a"), Attention::Unread);
}

#[test]
fn jumping_to_an_unread_session_marks_it_seen() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);

    app.handle_key(press(KeyCode::Enter));

    assert!(app.take_jump_request().is_some());
    assert_eq!(attention_of(&app, "a"), Attention::Idle);
}

#[test]
fn jumping_to_a_working_session_makes_its_next_finish_unread() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let working = Session {
        attention: Attention::Working,
        ..finished("a", 100)
    };
    let mut app = tracking_app(
        &directory,
        vec![
            vec![working],
            vec![finished("a", 100)],
            vec![finished("a", 200)],
        ],
    );
    app.handle_key(press(KeyCode::Enter));

    app.refresh();
    assert_eq!(attention_of(&app, "a"), Attention::Idle);
    app.refresh();

    assert_eq!(attention_of(&app, "a"), Attention::Unread);
}

#[test]
fn marking_seen_prunes_sessions_that_are_gone() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(
        &directory,
        vec![
            vec![finished("gone", 100), finished("a", 100)],
            vec![finished("a", 100)],
        ],
    );
    app.handle_key(press(KeyCode::Char('d')));
    app.refresh();
    app.handle_key(press(KeyCode::Char('d')));

    let text = fs::read_to_string(seen_path(&directory)).expect("file exists");

    assert!(!text.contains("gone"), "{text}");
}

#[test]
fn a_corrupt_file_turns_tracking_off_and_is_reported_and_kept() {
    let directory = tempfile::tempdir().expect("temp dir");
    fs::write(seen_path(&directory), "{not json").expect("write file");

    let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);
    app.handle_key(press(KeyCode::Char('d')));

    assert_eq!(attention_of(&app, "a"), Attention::Idle);
    assert!(
        app.seen_error()
            .is_some_and(|error| error.contains("seen.json"))
    );
    assert_eq!(
        fs::read_to_string(seen_path(&directory)).expect("file kept"),
        "{not json"
    );
}

#[test]
fn a_failed_write_is_reported_and_the_mark_still_applies() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);
    fs::remove_file(seen_path(&directory)).expect("remove file");
    fs::create_dir(seen_path(&directory)).expect("block the file path");

    app.handle_key(press(KeyCode::Char('d')));

    assert_eq!(attention_of(&app, "a"), Attention::Idle);
    assert!(
        app.seen_error()
            .is_some_and(|error| error.contains("not saved"))
    );
}

#[test]
fn tracking_without_a_state_directory_is_reported() {
    let app = App::new(Vec::new()).track_unread(None);

    assert!(app.seen_error().is_some());
    assert!(!app.is_tracking_unread());
}

#[test]
fn n_visits_unread_sessions_along_with_inbox_sessions() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let mut app = tracking_app(
        &directory,
        vec![vec![waiting("w"), finished("u", 100), session("busy")]],
    );
    let mut visited = Vec::new();

    for _ in 0..3 {
        app.handle_key(press(KeyCode::Char('n')));
        visited.push(selected_session_id(&app).unwrap_or_default().to_owned());
    }

    assert_eq!(visited, ["u", "w", "u"]);
}

#[test]
fn dismissing_a_session_that_is_not_unread_says_so() {
    let directory = tempfile::tempdir().expect("temp dir");
    seed_existing_file(&directory);
    let working = Session {
        attention: Attention::Working,
        ..finished("a", 100)
    };
    let mut app = tracking_app(&directory, vec![vec![working]]);

    app.handle_key(press(KeyCode::Char('d')));

    assert_eq!(status_message(&app).as_deref(), Some("a is not unread"));
}

#[test]
fn dismissing_without_unread_tracking_names_the_option() {
    let mut app = app_with(vec![finished("a", 100)]);

    app.handle_key(press(KeyCode::Char('d')));

    assert_eq!(
        status_message(&app).as_deref(),
        Some("unread tracking is off (track_unread)")
    );
}
