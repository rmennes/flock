use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::app::{ActionStatusKind, ViewMode};
use crate::marks::session_key;
use crate::model::{Attention, Location, Session, Subagent};
use crate::provider::FixedProvider;

fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn type_text(app: &mut App, text: &str) {
    text.chars()
        .for_each(|typed| press(app, KeyCode::Char(typed)));
}

fn session(session_id: &str) -> Session {
    Session {
        session_id: session_id.into(),
        name: session_id.into(),
        ..Session::default()
    }
}

fn waiting(session_id: &str) -> Session {
    Session {
        attention: Attention::NeedsAnswer,
        ..session(session_id)
    }
}

fn session_in_workspace(session_id: &str, workspace_id: &str) -> Session {
    Session {
        location: Location::Cmux {
            workspace_id: workspace_id.into(),
        },
        ..session(session_id)
    }
}

fn app_with(sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
    app.refresh();
    app
}

fn app_with_view(view: ViewMode, sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]).with_view(view);
    app.refresh();
    app
}

fn app_storing_marks_at(path: PathBuf, sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]).track_marks(Some(path));
    app.refresh();
    app
}

fn visible_ids(app: &App) -> Vec<&str> {
    app.rows()
        .iter()
        .filter_map(|row| match row {
            TableRow::Session(row) => Some(app.sessions()[row.session_index].session_id.as_str()),
            _ => None,
        })
        .collect()
}

fn selected_id(app: &App) -> Option<&str> {
    app.selected_session()
        .map(|session| session.session_id.as_str())
}

fn group_labels(app: &App) -> Vec<&str> {
    app.rows()
        .iter()
        .filter_map(|row| match row {
            TableRow::Group(group_row) => Some(group_row.group.label.as_str()),
            _ => None,
        })
        .collect()
}

fn marks_path(directory: &tempfile::TempDir) -> PathBuf {
    directory.path().join("flock").join("marks.json")
}

fn rename_selected(app: &mut App, nickname: &str) {
    press(app, KeyCode::Char('r'));
    type_text(app, nickname);
    press(app, KeyCode::Enter);
}

#[test]
fn p_pins_the_selected_session_above_the_rest() {
    let mut app = app_with(vec![session("a"), session("b"), session("c")]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));

    press(&mut app, KeyCode::Char('p'));

    assert_eq!(visible_ids(&app), ["c", "a", "b"]);
    assert_eq!(selected_id(&app), Some("c"));
}

#[test]
fn a_pinned_session_sits_above_sessions_that_need_you() {
    let mut app = app_with(vec![waiting("waiting"), session("quiet")]);
    press(&mut app, KeyCode::Char('j'));

    press(&mut app, KeyCode::Char('p'));

    assert_eq!(visible_ids(&app), ["quiet", "waiting"]);
}

#[test]
fn pinned_sessions_keep_the_normal_order_among_themselves() {
    let mut app = app_with(vec![session("quiet"), waiting("waiting"), session("other")]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('p'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('p'));

    assert_eq!(visible_ids(&app), ["waiting", "quiet", "other"]);
}

#[test]
fn p_on_a_pinned_session_unpins_it() {
    let mut app = app_with(vec![session("a"), session("b")]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('p'));

    press(&mut app, KeyCode::Char('p'));

    assert_eq!(visible_ids(&app), ["a", "b"]);
}

#[test]
fn p_pins_a_group_above_the_others() {
    let mut app = app_with_view(
        ViewMode::Host,
        vec![
            session_in_workspace("a", "one"),
            session_in_workspace("b", "two"),
        ],
    );
    assert_eq!(group_labels(&app), ["cmux one", "cmux two"]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));

    press(&mut app, KeyCode::Char('p'));

    assert_eq!(group_labels(&app), ["cmux two", "cmux one"]);
}

#[test]
fn p_on_a_session_inside_a_group_does_nothing_and_says_why() {
    let mut app = app_with_view(ViewMode::Host, vec![session_in_workspace("a", "one")]);
    press(&mut app, KeyCode::Char('j'));

    press(&mut app, KeyCode::Char('p'));

    let status = app.action_status(Instant::now()).expect("a status");
    assert_eq!(status.kind, ActionStatusKind::Failed);
    assert!(status.message.contains("top-level"), "{}", status.message);
    assert!(!app.is_pinned(&session_key("a")));
}

#[test]
fn p_on_a_subagent_does_nothing() {
    let with_subagent = Session {
        subagents: vec![Subagent {
            is_running: true,
            ..Subagent::default()
        }],
        ..session("a")
    };
    let mut app = app_with_view(ViewMode::Tree, vec![with_subagent]);
    press(&mut app, KeyCode::Char('j'));
    assert!(matches!(app.selected_row(), Some(TableRow::Subagent(_))));

    press(&mut app, KeyCode::Char('p'));

    assert!(!app.is_pinned(&session_key("a")));
}

#[test]
fn a_pinned_session_does_not_pin_anything_in_the_host_view() {
    let mut app = app_with_view(
        ViewMode::Host,
        vec![
            session_in_workspace("a", "one"),
            session_in_workspace("b", "two"),
        ],
    );
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('p'));
    assert_eq!(visible_ids(&app), ["b", "a"]);

    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Char('v'));

    assert_eq!(app.view(), ViewMode::Host);
    assert_eq!(group_labels(&app), ["cmux one", "cmux two"]);
}

#[test]
fn n_reaches_a_waiting_session_below_the_pinned_block() {
    let mut app = app_with(vec![session("quiet"), waiting("waiting")]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('p'));
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(selected_id(&app), Some("quiet"));

    press(&mut app, KeyCode::Char('n'));

    assert_eq!(selected_id(&app), Some("waiting"));
}

#[test]
fn pins_do_not_reorder_sessions_ranked_by_a_query() {
    let mut app = app_with(vec![session("alpha"), session("alps")]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('p'));

    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "alpha");

    assert_eq!(visible_ids(&app).first(), Some(&"alpha"));
}

#[test]
fn a_pin_survives_a_restart() {
    let directory = tempfile::tempdir().expect("temp dir");
    let sessions = vec![session("a"), session("b")];
    let mut app = app_storing_marks_at(marks_path(&directory), sessions.clone());
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('p'));

    let restarted = app_storing_marks_at(marks_path(&directory), sessions);

    assert_eq!(visible_ids(&restarted), ["b", "a"]);
}

#[test]
fn r_sets_a_nickname_that_replaces_the_displayed_name() {
    let mut app = app_with(vec![session("a")]);

    rename_selected(&mut app, "login fix");

    let selected = app.selected_session().expect("a session");
    assert_eq!(selected.display_name(), "login fix");
    assert_eq!(selected.name, "a");
}

#[test]
fn a_nickname_beats_the_title() {
    let titled = Session {
        title: Some("Generated title".into()),
        ..session("a")
    };
    let mut app = app_with(vec![titled]);

    rename_selected(&mut app, "mine");

    let selected = app.selected_session().expect("a session");
    assert_eq!(selected.display_name(), "mine");
    assert_eq!(selected.title.as_deref(), Some("Generated title"));
}

#[test]
fn searching_finds_a_session_by_its_nickname() {
    let mut app = app_with(vec![session("a"), session("b")]);
    rename_selected(&mut app, "payments");

    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "payments");

    assert_eq!(visible_ids(&app), ["a"]);
}

#[test]
fn renaming_starts_from_the_current_nickname() {
    let mut app = app_with(vec![session("a")]);
    rename_selected(&mut app, "login");

    press(&mut app, KeyCode::Char('r'));

    assert_eq!(app.rename_input().map(QueryInput::text), Some("login"));
}

#[test]
fn an_empty_nickname_clears_it() {
    let mut app = app_with(vec![session("a")]);
    rename_selected(&mut app, "login");

    press(&mut app, KeyCode::Char('r'));
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    press(&mut app, KeyCode::Enter);

    assert_eq!(app.selected_session().expect("a session").nickname, None);
}

#[test]
fn clearing_a_nickname_says_it_was_cleared() {
    let mut app = app_with(vec![session("a")]);
    rename_selected(&mut app, "login");

    press(&mut app, KeyCode::Char('r'));
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    press(&mut app, KeyCode::Enter);

    let status = app.action_status(Instant::now()).expect("a status");
    assert_eq!(status.message, "nickname cleared");
}

#[test]
fn escape_cancels_a_rename() {
    let mut app = app_with(vec![session("a")]);

    press(&mut app, KeyCode::Char('r'));
    type_text(&mut app, "login");
    press(&mut app, KeyCode::Esc);

    assert!(app.rename_input().is_none());
    assert_eq!(app.selected_session().expect("a session").nickname, None);
}

#[test]
fn typing_a_nickname_does_not_trigger_other_keys() {
    let mut app = app_with(vec![session("a")]);

    press(&mut app, KeyCode::Char('r'));
    type_text(&mut app, "qpx/");

    assert!(!app.should_quit());
    assert_eq!(app.rename_input().map(QueryInput::text), Some("qpx/"));
}

#[test]
fn r_on_a_group_does_nothing_and_says_why() {
    let mut app = app_with_view(ViewMode::Host, vec![session_in_workspace("a", "one")]);

    press(&mut app, KeyCode::Char('r'));

    assert!(app.rename_input().is_none());
    let status = app.action_status(Instant::now()).expect("a status");
    assert_eq!(status.kind, ActionStatusKind::Failed);
}

#[test]
fn a_nickname_survives_a_restart() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut app = app_storing_marks_at(marks_path(&directory), vec![session("a")]);
    rename_selected(&mut app, "login fix");

    let restarted = app_storing_marks_at(marks_path(&directory), vec![session("a")]);

    let selected = restarted.selected_session().expect("a session");
    assert_eq!(selected.display_name(), "login fix");
}

#[test]
fn a_damaged_marks_file_turns_pins_off_and_stays_untouched() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = marks_path(&directory);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
    std::fs::write(&path, "{not json").expect("write file");
    let mut app = app_storing_marks_at(path.clone(), vec![session("a")]);

    press(&mut app, KeyCode::Char('p'));
    press(&mut app, KeyCode::Char('r'));

    let error = app.marks_error().expect("the file error is kept");
    assert!(error.contains("invalid marks file"), "{error}");
    assert!(app.rename_input().is_none());
    assert_eq!(
        std::fs::read_to_string(&path).expect("file kept"),
        "{not json"
    );
}

#[test]
fn without_a_state_directory_pins_are_off_with_a_reason() {
    let mut app = app_with(vec![session("a")]).track_marks(None);

    press(&mut app, KeyCode::Char('p'));

    let error = app.marks_error().expect("a reason");
    assert!(error.contains("XDG_STATE_HOME"), "{error}");
    assert!(!app.is_pinned(&session_key("a")));
}
