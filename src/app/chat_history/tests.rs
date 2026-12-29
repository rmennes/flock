use std::path::PathBuf;

use crossterm::event::KeyCode;

use crate::app::tests::{
    app_with, app_with_refreshes, press, select_label, session, subagent, with_subagents,
};
use crate::app::{App, ChatHistory, ChatHistoryRequest};
use crate::model::{Agent, ChatEntry, ChatLog, ChatRole, Session};

const TRANSCRIPT: &str = "/transcripts/busy.jsonl";

fn chat_of(entry_count: usize) -> ChatLog {
    ChatLog {
        entries: (0..entry_count)
            .map(|index| ChatEntry {
                role: ChatRole::User,
                text: format!("message {index}"),
            })
            .collect(),
        omitted: 0,
    }
}

fn session_with_chat(entry_count: usize) -> Session {
    Session {
        transcript_path: Some(PathBuf::from(TRANSCRIPT)),
        recent_chat: chat_of(entry_count),
        ..session("busy")
    }
}

fn open_detail_view(app: &mut App) {
    app.handle_key(press(KeyCode::Tab));
}

fn history(app: &App) -> ChatHistory {
    app.detail_view()
        .expect("detail view is open")
        .chat_history()
        .clone()
}

fn request_for_busy() -> ChatHistoryRequest {
    ChatHistoryRequest {
        agent: Agent::Claude,
        session_id: "busy".into(),
        transcript_path: PathBuf::from(TRANSCRIPT),
    }
}

fn app_with_loaded_history(entry_count: usize) -> App {
    let mut app = app_with(vec![session_with_chat(entry_count)]);
    open_detail_view(&mut app);
    app.take_chat_history_request();
    app.finish_chat_history(&request_for_busy(), Ok(chat_of(entry_count)));
    app
}

#[test]
fn opening_the_detail_view_requests_the_transcript_and_shows_loading() {
    let mut app = app_with(vec![session_with_chat(3)]);

    open_detail_view(&mut app);

    assert_eq!(app.take_chat_history_request(), Some(request_for_busy()));
    assert_eq!(history(&app), ChatHistory::Loading);
}

#[test]
fn a_session_without_a_known_transcript_keeps_showing_the_tail_only() {
    let mut app = app_with(vec![session("busy")]);

    open_detail_view(&mut app);

    assert_eq!(app.take_chat_history_request(), None);
    assert_eq!(history(&app), ChatHistory::TailOnly);
}

#[test]
fn a_subagents_detail_view_never_requests_the_session_transcript() {
    let mut busy = with_subagents("busy", vec![subagent("live", true)]);
    busy.transcript_path = Some(PathBuf::from(TRANSCRIPT));
    let mut app = app_with(vec![busy]);
    select_label(&mut app, "agent:live");

    open_detail_view(&mut app);

    assert_eq!(app.take_chat_history_request(), None);
}

#[test]
fn the_finished_read_replaces_the_loading_state_with_the_history() {
    let mut app = app_with(vec![session_with_chat(3)]);
    open_detail_view(&mut app);
    app.take_chat_history_request();

    app.finish_chat_history(&request_for_busy(), Ok(chat_of(3)));

    assert_eq!(history(&app), ChatHistory::Loaded(chat_of(3)));
}

#[test]
fn a_failed_read_is_shown_and_not_retried() {
    let mut app = app_with(vec![session_with_chat(3)]);
    open_detail_view(&mut app);
    app.take_chat_history_request();

    app.finish_chat_history(
        &request_for_busy(),
        Err(anyhow::anyhow!("permission denied")),
    );
    app.refresh();

    assert_eq!(
        history(&app),
        ChatHistory::Failed("permission denied".into())
    );
    assert_eq!(app.take_chat_history_request(), None);
}

#[test]
fn closing_the_view_drops_the_history_and_reopening_loads_it_again() {
    let mut app = app_with_loaded_history(3);

    app.handle_key(press(KeyCode::Esc));
    open_detail_view(&mut app);

    assert_eq!(history(&app), ChatHistory::Loading);
    assert_eq!(app.take_chat_history_request(), Some(request_for_busy()));
}

#[test]
fn a_read_that_finishes_after_the_view_closed_is_dropped() {
    let mut app = app_with(vec![session_with_chat(3)]);
    open_detail_view(&mut app);
    app.take_chat_history_request();
    app.handle_key(press(KeyCode::Esc));

    app.finish_chat_history(&request_for_busy(), Ok(chat_of(3)));

    assert_eq!(app.detail_view(), None);
}

#[test]
fn only_one_read_runs_at_a_time() {
    let mut app = app_with(vec![session_with_chat(3)]);
    open_detail_view(&mut app);
    app.take_chat_history_request();

    app.refresh();

    assert_eq!(app.take_chat_history_request(), None);
}

#[test]
fn a_transcript_that_grew_since_the_load_is_read_again() {
    let mut app = app_with_refreshes(vec![
        vec![session_with_chat(3)],
        vec![session_with_chat(3)],
        vec![session_with_chat(4)],
    ]);
    open_detail_view(&mut app);
    app.take_chat_history_request();
    app.finish_chat_history(&request_for_busy(), Ok(chat_of(3)));

    app.refresh();
    assert_eq!(app.take_chat_history_request(), None);
    app.refresh();

    assert_eq!(app.take_chat_history_request(), Some(request_for_busy()));
    assert_eq!(history(&app), ChatHistory::Loaded(chat_of(3)));
}

#[test]
fn e_expands_and_collapses_a_history_longer_than_the_collapsed_view() {
    let mut app = app_with_loaded_history(30);

    app.handle_key(press(KeyCode::Char('e')));
    let is_expanded = app.is_chat_history_expanded();
    app.handle_key(press(KeyCode::Char('e')));

    assert!(is_expanded);
    assert!(!app.is_chat_history_expanded());
}

#[test]
fn e_does_nothing_while_the_history_is_loading() {
    let mut app = app_with(vec![session_with_chat(30)]);
    open_detail_view(&mut app);

    app.handle_key(press(KeyCode::Char('e')));

    assert!(!app.is_chat_history_expanded());
}

#[test]
fn e_does_nothing_when_every_message_is_already_shown() {
    let mut app = app_with_loaded_history(5);

    app.handle_key(press(KeyCode::Char('e')));

    assert!(!app.is_chat_history_expanded());
}
