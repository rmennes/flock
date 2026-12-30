use crossterm::event::KeyCode;
use ratatui::layout::Size;

use super::support::*;
use crate::app::ViewMode;
use crate::demo::{chat, realistic_sessions as demo_sessions};
use crate::model::{ChatRole, Session};

#[test]
fn session_with_problems_is_marked_and_explained() {
    let mut app = app_with(vec![Session {
        problems: vec!["reading transcript: permission denied".into()],
        ..named("one")
    }]);

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &["! one", "error   reading transcript: permission denied"],
    );
}

#[test]
fn detail_view_shows_the_whole_chat_tail_wrapped_and_labelled() {
    let mut app = app_with(demo_sessions_without_requests());
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, Size::new(140, 44));

    assert_shows(
        &screen,
        &[
            "Fix login form validation · webapp-d0",
            "chat (9)",
            "U The login form accepts empty passwords",
            "⚙ Read src/components/LoginForm.tsx",
            "A I added an email validator next to the password check.",
            "  The error now renders under the field instead of in a toast.",
            "⚙ Bash npm test",
            "state   permission",
            "started 1h ago",
            "session 0c1d-webapp",
        ],
    );
    assert!(!screen.contains("╭ sessions "), "{screen}");
}

#[test]
fn detail_view_scrolls_to_the_end_of_a_long_answer() {
    let long_answer = (1..=60)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut app = app_with(vec![Session {
        recent_chat: chat(&[(ChatRole::Assistant, &long_answer)]),
        ..named("long")
    }]);
    press(&mut app, KeyCode::Char('i'));
    let top = render_to_text(&mut app, SMALL);

    press(&mut app, KeyCode::Char('G'));
    let bottom = render_to_text(&mut app, SMALL);

    assert!(!top.contains("line 60"), "{top}");
    assert_shows(&bottom, &["  line 60", "55-74/74"]);
    assert!(!bottom.contains("chat (1)"), "{bottom}");
}

#[test]
fn chat_log_sits_beside_the_stats_on_a_wide_terminal() {
    let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, CAPTURE);

    let first_detail_line = line_containing(&screen, "Waiting for approval");
    assert!(first_detail_line.contains("chat (9)"), "{screen}");
    let newest = line_containing(&screen, "⚙ Bash npm test");
    assert!(newest.contains("│"), "{newest}");
    assert_shows(
        &screen,
        &[
            "U The login form accepts empty passwords",
            "A The password check only runs on blur, so submitting skips it.",
        ],
    );
}

#[test]
fn chat_log_is_stacked_below_the_stats_on_a_narrow_terminal() {
    let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, SMALL);

    let lines: Vec<&str> = screen.lines().collect();
    let last_stat_row = lines
        .iter()
        .position(|line| line.contains("context ■"))
        .expect("context line");
    assert!(lines[last_stat_row + 1].contains("chat (9)"), "{screen}");
    assert!(
        lines[lines.len() - 3].contains("⚙ Bash npm test"),
        "{screen}"
    );
}

#[test]
fn chat_lines_are_cut_with_an_ellipsis_never_wrapped() {
    let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, CAPTURE);

    let row = line_containing(&screen, "A The password check only runs");
    assert!(row.contains('…'), "{row}");
    assert!(
        line_after(&screen, "A The password check").contains("⚙ Edit"),
        "{screen}"
    );
}

#[test]
fn a_selected_subagent_fills_the_detail_pane() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_containing(&mut app, CAPTURE, "test-runner");

    let screen = render_to_text(&mut app, CAPTURE);

    assert_shows(
        &screen,
        &[
            "test-runner · Fix login form validation",
            "type    test-runner",
            "task    Run the auth test suite and report failures",
            "model   claude-sonnet-4-5",
            "state   running",
            "tokens  8.0k",
            "cost    ≈$0.02",
            "started 2m ago  last active 1m ago",
        ],
    );
}

#[test]
fn a_selected_subagent_shows_its_chat_in_the_detail_panel() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_containing(&mut app, CAPTURE, "Find every form that posts");

    let screen = render_to_text(&mut app, CAPTURE);

    assert_shows(
        &screen,
        &[
            "chat (6)",
            "U Find every form that posts credentials.",
            "⚙ Read src/components/LoginForm.tsx",
            "A Two forms post credentials so far",
        ],
    );
}

#[test]
fn a_subagent_without_chat_shows_a_placeholder_in_the_detail_panel() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_containing(&mut app, CAPTURE, "test-runner");

    let screen = render_to_text(&mut app, CAPTURE);

    assert_shows(&screen, &["chat (0)"]);
}

#[test]
fn detail_view_of_a_subagent_shows_its_whole_chat_and_not_the_session_chat() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_containing(&mut app, CAPTURE, "Find every form that posts");
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, Size::new(140, 44));

    assert_shows(
        &screen,
        &[
            "Explore · Fix login form validation",
            "type    Explore",
            "chat (6)",
            "U Find every form that posts credentials. List the file, the endpoint it posts to and whether it validates the password client-side.",
            "⚙ Grep resetPassword",
        ],
    );
    assert!(!screen.contains("The login form accepts empty"), "{screen}");
}

#[test]
fn detail_panel_leads_with_the_request_a_session_waits_on() {
    let mut app = app_with(demo_sessions());

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &[
            "Waiting for approval · 2m",
            "Bash · main thread",
            "npm test -- --coverage src/components/LoginForm",
        ],
    );
}

#[test]
fn detail_panel_shows_the_first_lines_of_a_plan_ready_for_review() {
    let mut app = app_with(vec![plan_session()]);

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &[
            "╭ Plan · ready for review · 1m",
            "│ Add rate limiting to the public API",
            "│ Context",
            "tab opens the whole plan",
        ],
    );
    assert!(!screen.contains("Risks"), "{screen}");
}

#[test]
fn detail_view_shows_the_whole_plan() {
    let mut app = app_with(vec![plan_session()]);
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, Size::new(140, 60));

    assert_shows(
        &screen,
        &[
            "╭ Plan · ready for review · 1m",
            "- Add a token-bucket limiter keyed by API key",
            "Verification",
            "Risks",
            "Rollout starts in log-only mode",
            "╰──",
            "state   plan",
        ],
    );
    assert!(!screen.contains("tab opens the whole plan"), "{screen}");
    let block_end = line_containing(&screen, "╰──");
    let divider = line_after(&screen, line_after(&screen, block_end));
    assert!(
        divider.contains("───") && !divider.contains('╰'),
        "{screen}"
    );
}

#[test]
fn detail_view_scrolls_down_to_the_rest_of_a_long_plan() {
    let mut app = app_with(vec![plan_session()]);
    press(&mut app, KeyCode::Tab);
    let top = render_to_text(&mut app, SMALL);

    for _ in 0..15 {
        press(&mut app, KeyCode::Char('j'));
    }
    let scrolled = render_to_text(&mut app, SMALL);

    assert!(!top.contains("Risks"), "{top}");
    assert!(scrolled.contains("Risks"), "{scrolled}");
}

#[test]
fn footer_summarises_a_plan_while_the_detail_panel_is_hidden() {
    let mut app = app_with(vec![plan_session()]);
    press(&mut app, KeyCode::Char('3'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(&screen, &["plan: Add rate limiting to the public API"]);
}

#[test]
fn copy_menu_lists_every_target_and_dims_the_ones_without_data() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('y'));

    let terminal = render_to_terminal(&mut app, MEDIUM);
    let screen = screen_text(&terminal);

    assert_shows(
        &screen,
        &[
            "p  copy path",
            "b  copy branch",
            "u  copy PR URL",
            "c  copy cd command",
        ],
    );
    let branch_position = position_in_row(&screen, "copy branch", "copy branch");
    let cell = &terminal.backend().buffer()[(branch_position.x, branch_position.y)];
    assert!(cell.modifier.contains(ratatui::style::Modifier::DIM));
}

fn long_answer_session(line_count: usize) -> Session {
    let long_answer = (1..=line_count)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    Session {
        recent_chat: chat(&[(ChatRole::Assistant, &long_answer)]),
        ..named("long")
    }
}

#[test]
fn a_following_detail_view_says_so_beside_the_line_counter() {
    let mut app = app_with(vec![long_answer_session(60)]);
    press(&mut app, KeyCode::Tab);
    let before = render_to_text(&mut app, SMALL);
    assert!(before.contains("f follow"), "{before}");
    assert!(!before.contains("following"), "{before}");

    press(&mut app, KeyCode::Char('f'));
    let screen = render_to_text(&mut app, SMALL);

    assert_shows(
        &screen,
        &["  line 60", "following  55-74/74", "f stop following"],
    );
}

#[test]
fn a_following_view_of_content_that_fits_still_says_so() {
    let mut app = app_with(vec![named("short")]);
    press(&mut app, KeyCode::Tab);
    render_to_text(&mut app, LARGE);

    press(&mut app, KeyCode::Char('f'));

    assert_shows(&render_to_text(&mut app, LARGE), &[" following "]);
}

#[test]
fn following_below_a_plan_summarises_it_in_the_footer_with_the_answers() {
    let mut app = app_with(vec![demo_location_in_tmux(plan_session())]).allow_answering_prompts();
    press(&mut app, KeyCode::Tab);
    let at_top = render_to_text(&mut app, SMALL);
    assert!(!footer_line(&at_top).contains("plan: "), "{at_top}");

    press(&mut app, KeyCode::Char('f'));
    let screen = render_to_text(&mut app, SMALL);

    assert!(
        footer_line(&screen).starts_with("a approve plan  D cancel plan  plan: "),
        "{screen}"
    );
}
