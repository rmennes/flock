use std::path::PathBuf;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::actions::OpenCommandTemplate;
use crate::app::scripted_provider::ScriptedProvider;
use crate::app::{ActionStatus, App, KillRequest, Panel, PanelVisibility, TableRow, ViewMode};
use crate::jump::JumpOutcome;
use crate::model::{Attention, EpochMillis, Session, Subagent};
use crate::provider::FixedProvider;
use crate::search::QueryInput;

pub(super) fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub(super) fn ctrl(letter: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL)
}

pub(super) fn type_text(app: &mut App, text: &str) {
    text.chars()
        .for_each(|typed| app.handle_key(press(KeyCode::Char(typed))));
}

pub(super) fn session(session_id: &str) -> Session {
    Session {
        session_id: session_id.into(),
        name: session_id.into(),
        ..Session::default()
    }
}

pub(super) fn waiting(session_id: &str) -> Session {
    Session {
        attention: Attention::NeedsAnswer,
        ..session(session_id)
    }
}

pub(super) fn app_with(sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
    app.refresh();
    app
}

pub(super) fn app_with_sessions(count: u32) -> App {
    app_with(
        (1..=count)
            .map(|pid| Session {
                pid,
                ..session(&format!("s{pid}"))
            })
            .collect(),
    )
}

pub(super) fn app_with_refreshes(batches: Vec<Vec<Session>>) -> App {
    let mut app = App::new(vec![Box::new(ScriptedProvider(batches.into()))]);
    app.refresh();
    app
}

pub(super) fn selected_session_id(app: &App) -> Option<&str> {
    app.selected_session()
        .map(|session| session.session_id.as_str())
}

pub(super) fn visible_session_ids(app: &App) -> Vec<&str> {
    app.visible_sessions()
        .map(|(session, _)| session.session_id.as_str())
        .collect()
}

pub(super) fn finished_jump_status(
    app: &mut App,
    result: anyhow::Result<JumpOutcome>,
) -> ActionStatus {
    app.handle_key(press(KeyCode::Enter));
    app.take_jump_request();
    app.finish_jump(result);
    app.action_status(Instant::now())
        .cloned()
        .expect("jump status is shown")
}

pub(super) fn subagent(agent_id: &str, is_running: bool) -> Subagent {
    Subagent {
        agent_id: agent_id.into(),
        agent_type: "Explore".into(),
        description: Some(format!("task of {agent_id}")),
        is_running,
        ..Subagent::default()
    }
}

pub(super) fn spawned_by(parent: &str, child: Subagent) -> Subagent {
    Subagent {
        parent_agent_id: Some(parent.into()),
        ..child
    }
}

pub(super) fn with_subagents(session_id: &str, subagents: Vec<Subagent>) -> Session {
    Session {
        subagents,
        ..session(session_id)
    }
}

pub(super) fn in_project(directory: &str, base: Session) -> Session {
    Session {
        cwd: format!("/nonexistent/{directory}").into(),
        ..base
    }
}

pub(super) fn app_in_view(view: ViewMode, sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]).with_view(view);
    app.refresh();
    app
}

/// `group:label`, `session:id`, `agent:id` or `earlier:N`, one per row.
pub(super) fn row_labels(app: &App) -> Vec<String> {
    app.rows()
        .iter()
        .map(|row| match row {
            TableRow::Group(group_row) => format!("group:{}", group_row.group.label),
            TableRow::Session(session_row) => {
                format!(
                    "session:{}",
                    app.sessions()[session_row.session_index].session_id
                )
            }
            TableRow::Subagent(subagent_row) => format!(
                "agent:{}",
                app.sessions()[subagent_row.session_index].subagents[subagent_row.subagent_index]
                    .agent_id
            ),
            TableRow::EarlierSubagents(earlier_row) => {
                format!("earlier:{}", earlier_row.hidden_count)
            }
        })
        .collect()
}

pub(super) fn selected_label(app: &App) -> String {
    row_labels(app)[app.selected_index().expect("a selected row")].clone()
}

pub(super) fn select_label(app: &mut App, label: &str) {
    let position = row_labels(app)
        .iter()
        .position(|row_label| row_label == label)
        .unwrap_or_else(|| panic!("no row {label} in {:?}", row_labels(app)));
    app.selected_position = position;
}

pub(super) fn finished_one_per_minute(count: u64) -> Vec<Subagent> {
    (0..count)
        .map(|index| Subagent {
            last_activity_at: Some(EpochMillis(index * 60_000)),
            ..subagent(&format!("done{index}"), false)
        })
        .collect()
}

pub(super) fn status_message(app: &App) -> Option<String> {
    app.action_status(Instant::now())
        .map(|status| status.message.clone())
}

pub(super) fn with_open_command(app: App, template: &str) -> App {
    app.with_open_command(Some(OpenCommandTemplate::parse(template).expect("valid")))
}

pub(super) fn live_at(session_id: &str, cwd: &str) -> Session {
    Session {
        cwd: PathBuf::from(cwd),
        ..session(session_id)
    }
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

    app.handle_key(ctrl('c'));

    assert!(app.should_quit());
}

#[test]
fn plain_c_does_not_quit() {
    let mut app = app_with_sessions(0);

    app.handle_key(press(KeyCode::Char('c')));

    assert!(!app.should_quit());
}

#[test]
fn key_release_is_ignored() {
    let mut app = app_with_sessions(0);
    let mut release = press(KeyCode::Char('q'));
    release.kind = KeyEventKind::Release;

    app.handle_key(release);

    assert!(!app.should_quit());
}

#[test]
fn help_popup_swallows_keys_but_closes_on_q_and_still_quits_on_ctrl_c() {
    let mut app = app_with_sessions(2);
    app.handle_key(press(KeyCode::Char('?')));

    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Char('q')));

    assert_eq!(selected_session_id(&app), Some("s1"));
    assert!(!app.is_help_open());
    assert!(!app.should_quit());

    app.handle_key(press(KeyCode::Char('?')));
    app.handle_key(ctrl('c'));

    assert!(app.should_quit());
}

#[test]
fn kill_confirmation_takes_precedence_over_the_help_popup() {
    let mut app = app_with(vec![Session {
        process_start_time: Some("Mon Dec  7 14:26:39 2026".into()),
        ..session("a")
    }]);
    app.handle_key(press(KeyCode::Char('x')));
    app.handle_key(press(KeyCode::Char('?')));

    assert!(!app.is_help_open());
    assert_eq!(app.kill_confirmation(), None);
}

#[test]
fn number_keys_toggle_their_panel() {
    let mut app = app_with_sessions(1);

    for (digit, panel) in [
        ('1', Panel::Usage),
        ('2', Panel::Context),
        ('3', Panel::Detail),
    ] {
        app.handle_key(press(KeyCode::Char(digit)));
        assert!(!app.panel_visibility().is_visible(panel));

        app.handle_key(press(KeyCode::Char(digit)));
        assert!(app.panel_visibility().is_visible(panel));
    }
}

#[test]
fn unbound_digits_leave_the_panels_alone() {
    let mut app = app_with_sessions(1);

    app.handle_key(press(KeyCode::Char('4')));
    app.handle_key(press(KeyCode::Char('0')));

    assert_eq!(app.panel_visibility(), PanelVisibility::default());
}

#[test]
fn digits_typed_into_a_search_are_text_not_panel_toggles() {
    let mut app = app_with_sessions(1);

    app.handle_key(press(KeyCode::Char('/')));
    type_text(&mut app, "123");

    assert_eq!(app.search_query().map(QueryInput::text), Some("123"));
    assert_eq!(app.panel_visibility(), PanelVisibility::default());
}

#[test]
fn digits_do_nothing_in_the_full_detail_view_or_the_help_popup() {
    let mut app = app_with_sessions(1);
    app.handle_key(press(KeyCode::Tab));
    app.handle_key(press(KeyCode::Char('1')));
    app.handle_key(press(KeyCode::Char('?')));
    app.handle_key(press(KeyCode::Char('2')));

    assert_eq!(app.panel_visibility(), PanelVisibility::default());
}

#[test]
fn digits_do_nothing_while_a_kill_awaits_confirmation() {
    let mut app = app_with_sessions(1);
    app.kill_confirmation = Some(KillRequest {
        session_name: "s1".into(),
        pid: 1,
        process_start_time: "t".into(),
        subagent_type: None,
    });

    app.handle_key(press(KeyCode::Char('3')));

    assert_eq!(app.panel_visibility(), PanelVisibility::default());
}

#[test]
fn panels_start_hidden_as_configured() {
    let app =
        app_with_sessions(1).with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Usage]));

    assert!(!app.panel_visibility().is_visible(Panel::Usage));
    assert!(app.panel_visibility().is_visible(Panel::Detail));
}
