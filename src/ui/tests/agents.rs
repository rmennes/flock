use crossterm::event::KeyCode;
use ratatui::layout::Size;

use super::support::*;
use crate::model::{Agent, Attention, AttentionSource, Location, Session, TokenUsage};

const WIDE: Size = Size::new(200, 40);

fn opencode(name: &str) -> Session {
    Session {
        agent: Agent::OpenCode,
        attention: Attention::Idle,
        attention_source: AttentionSource::Reported,
        location: Location::Tmux { pane: "%2".into() },
        ..named(name)
    }
}

fn claude(name: &str) -> Session {
    Session {
        tokens: TokenUsage {
            output: 1_000,
            ..TokenUsage::default()
        },
        estimated_cost_usd: Some(1.5),
        ..named(name)
    }
}

#[test]
fn rows_are_marked_with_their_agent_once_two_agents_are_listed() {
    let mut app = app_with(vec![claude("webapp"), opencode("parser")]);

    let screen = render_to_text(&mut app, SMALL);

    assert!(line_containing(&screen, "STATE").contains("AG"), "{screen}");
    assert!(
        line_containing(&screen, "parser").contains(" oc "),
        "{screen}"
    );
    assert!(
        line_containing(&screen, "webapp").contains(" cc "),
        "{screen}"
    );
}

#[test]
fn a_single_agent_needs_no_marker_and_hides_no_column() {
    let mut app = app_with(vec![opencode("parser")]);

    let screen = render_to_text(&mut app, WIDE);

    assert!(
        !line_containing(&screen, "STATE").contains("AG "),
        "{screen}"
    );
    assert!(!screen.contains("hidden"), "{screen}");
}

#[test]
fn the_detail_panel_names_the_agent() {
    let mut app = app_with(vec![opencode("parser")]);

    let screen = render_to_text(&mut app, WIDE);

    assert!(
        line_containing(&screen, "model   ").contains("OpenCode"),
        "{screen}"
    );
}

#[test]
fn a_session_without_a_transcript_says_what_is_not_available_instead_of_zero() {
    let mut app = app_with(vec![opencode("parser")]);

    let screen = render_to_text(&mut app, WIDE);

    assert_shows(
        &screen,
        &[
            "no tokens, cost or context from OpenCode",
            "chat is not available for OpenCode",
            "not available for OpenCode",
        ],
    );
    assert!(!screen.contains("compact -"), "{screen}");
    assert!(!screen.contains("chat (0)"), "{screen}");
    assert!(!screen.contains("total 0"), "{screen}");
}

#[test]
fn the_full_view_says_what_is_not_available() {
    let mut app = app_with(vec![opencode("parser")]);
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, WIDE);

    assert_shows(
        &screen,
        &[
            "no tokens, cost or context from OpenCode",
            "chat is not available for OpenCode",
        ],
    );
}

#[test]
fn a_total_that_leaves_out_an_agent_without_cost_is_a_lower_bound() {
    let mut app = app_with(vec![claude("webapp"), opencode("parser")]);

    let screen = render_to_text(&mut app, WIDE);

    assert!(
        screen
            .lines()
            .next()
            .is_some_and(|header| header.contains("≈$1.50+")),
        "{screen}"
    );
}

#[test]
fn a_permission_prompt_without_request_detail_shows_its_reason() {
    let session = Session {
        attention: Attention::NeedsPermission,
        waiting_reason: Some("permission: shell".into()),
        ..opencode("parser")
    };
    let mut app = app_with(vec![session]);

    let screen = render_to_text(&mut app, WIDE);

    assert_shows(
        &screen,
        &["permission: shell · request detail is not available"],
    );
    assert!(!screen.contains("can't read request"), "{screen}");
}

#[test]
fn kill_is_not_offered_for_an_opencode_session_and_the_key_says_why() {
    let mut app = app_with(vec![opencode("parser")]);
    let hints = key_hints(&mut app, WIDE);

    press(&mut app, KeyCode::Char('x'));

    assert!(!hints.iter().any(|hint| hint.contains("kill")), "{hints:?}");
    assert_eq!(app.kill_confirmation(), None);
    let screen = render_to_text(&mut app, WIDE);
    assert_eq!(
        footer_line(&screen),
        "stopping an OpenCode session is not supported yet"
    );
}

#[test]
fn help_leaves_out_kill_and_prompt_answers_for_an_opencode_session() {
    let mut app = app_with(vec![opencode("parser")]).allow_answering_prompts();
    press(&mut app, KeyCode::Char('?'));

    let screen = render_to_text(&mut app, Size::new(120, 60));

    assert!(!screen.contains("kill the session"), "{screen}");
    assert!(!screen.contains("allow a permission prompt"), "{screen}");
}

#[test]
fn an_idle_opencode_session_has_no_prompt_answer_footer_text() {
    let mut app = app_with(vec![opencode("parser")]).allow_answering_prompts();

    let screen = render_to_text(&mut app, WIDE);

    assert!(!footer_line(&screen).contains("answer"), "{screen}");
}

#[test]
fn an_ambiguous_location_reads_clearly_in_table_detail_and_on_enter() {
    let location = Location::Ambiguous { window_count: 3 };
    let session = Session {
        location: location.clone(),
        ..opencode("parser")
    };
    let mut app = app_with(vec![session]);

    press(&mut app, KeyCode::Enter);
    let result = crate::jump::jump(&location, std::path::Path::new("/work"));
    app.take_jump_request();
    app.finish_jump(result);
    let screen = render_to_text(&mut app, SMALL);
    let wide = render_to_text(&mut app, WIDE);

    assert!(line_containing(&wide, "STATE").contains("HOST"), "{wide}");
    assert_shows(
        &wide,
        &["unclear", "can't tell which of 3 windows, cannot jump"],
    );
    assert_eq!(
        footer_line(&screen),
        "jump to parser failed: can't tell which of 3 windows here is this session"
    );
}

#[test]
fn a_single_window_that_may_not_run_the_session_is_not_counted_among_several() {
    let location = Location::Ambiguous { window_count: 1 };
    let session = Session {
        location: location.clone(),
        ..opencode("parser")
    };
    let mut app = app_with(vec![session]);

    let wide = render_to_text(&mut app, WIDE);
    let refusal = crate::jump::jump(&location, std::path::Path::new("/work"));

    assert_shows(
        &wide,
        &["can't tell whether the window here runs this session, cannot jump"],
    );
    assert_eq!(
        refusal.expect_err("cannot jump").to_string(),
        "can't tell whether the window here runs this session"
    );
}
