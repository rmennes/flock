use std::path::PathBuf;

use crossterm::event::KeyCode;
use ratatui::layout::Size;

use super::support::*;
use crate::app::{App, ChatHistoryRequest};
use crate::model::{ChatEntry, ChatLog, ChatRole, Session};

const WIDE: Size = Size::new(100, 80);

fn history_of(entry_count: usize, omitted: usize) -> ChatLog {
    ChatLog {
        entries: (0..entry_count)
            .map(|index| ChatEntry {
                role: ChatRole::User,
                text: format!("message {index}"),
            })
            .collect(),
        omitted,
    }
}

fn app_reading_history() -> App {
    let tail = history_of(3, 0);
    let mut app = app_with(vec![Session {
        transcript_path: Some(PathBuf::from("/transcripts/long.jsonl")),
        recent_chat: tail,
        ..named("long")
    }]);
    press(&mut app, KeyCode::Tab);
    app
}

fn finish_reading(app: &mut App, result: anyhow::Result<ChatLog>) {
    let request: ChatHistoryRequest = app
        .take_chat_history_request()
        .expect("the view asked for the history");
    app.finish_chat_history(&request, result);
}

#[test]
fn the_tail_layout_shows_a_loading_hint_until_the_history_arrives() {
    let mut app = app_reading_history();

    let screen = render_to_text(&mut app, WIDE);

    assert_shows(&screen, &["chat (3)", "loading the full history…"]);
}

#[test]
fn the_loaded_history_shows_the_prompt_the_omitted_count_and_the_last_ten() {
    let mut app = app_reading_history();
    finish_reading(&mut app, Ok(history_of(30, 0)));

    let screen = render_to_text(&mut app, WIDE);

    assert_shows(
        &screen,
        &[
            "chat (30)",
            "message 0",
            "+19 messages",
            "message 20",
            "message 29",
        ],
    );
    assert!(!screen.contains("message 19"), "{screen}");
    assert!(!screen.contains("loading"), "{screen}");
}

#[test]
fn expanding_shows_every_loaded_message_and_collapsing_hides_them_again() {
    let mut app = app_reading_history();
    finish_reading(&mut app, Ok(history_of(30, 0)));

    press(&mut app, KeyCode::Char('e'));
    let expanded = render_to_text(&mut app, WIDE);
    press(&mut app, KeyCode::Char('e'));
    let collapsed = render_to_text(&mut app, WIDE);

    assert_shows(
        &expanded,
        &["message 1", "message 19", "e hide older messages"],
    );
    assert!(!expanded.contains("+19 messages"), "{expanded}");
    assert!(!collapsed.contains("message 19"), "{collapsed}");
    assert_shows(&collapsed, &["+19 messages", "e show all messages"]);
}

#[test]
fn a_history_cut_at_the_ceiling_marks_the_older_messages_not_shown() {
    let mut app = app_reading_history();
    finish_reading(&mut app, Ok(history_of(30, 7)));

    press(&mut app, KeyCode::Char('e'));
    let screen = render_to_text(&mut app, WIDE);

    assert_shows(&screen, &["chat (37)", "7 older messages not shown"]);
}

#[test]
fn a_transcript_that_cannot_be_read_shows_the_error_with_the_tail() {
    let mut app = app_reading_history();
    finish_reading(&mut app, Err(anyhow::anyhow!("permission denied")));

    let screen = render_to_text(&mut app, WIDE);

    assert_shows(
        &screen,
        &[
            "chat (3)",
            "could not load the full history: permission denied",
            "message 0",
        ],
    );
}
