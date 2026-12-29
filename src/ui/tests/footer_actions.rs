use crossterm::event::KeyCode;
use ratatui::layout::Size;

use super::support::*;
use crate::actions::OpenCommandTemplate;
use crate::app::{TableRow, ViewMode};
use crate::demo::realistic_sessions as demo_sessions;
use crate::model::{Session, SessionProcess, Subagent};

#[test]
fn footer_summarises_the_request_when_the_detail_panel_is_hidden() {
    let mut app = app_with(demo_sessions());
    press(&mut app, KeyCode::Char('3'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &["waiting: Bash npm test -- --coverage src/components/LoginForm"],
    );
    assert!(!screen.contains("Waiting for approval"), "{screen}");
}

#[test]
fn footer_offers_open_and_copy_for_a_live_session() {
    let mut app = app_with(vec![named("one")]).with_open_command(Some(
        OpenCommandTemplate::parse("goland {dir}").expect("valid template"),
    ));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["o open", "y copy"]);
    assert!(!screen.contains("O PR"), "{screen}");
}

fn session_with_everything() -> Session {
    Session {
        pr_url: Some("https://github.com/acme/app/pull/1".into()),
        ..named("one")
    }
}

#[test]
fn footer_lists_the_selected_session_keys_before_the_global_ones() {
    let mut app = app_with(vec![session_with_everything()]).with_open_command(Some(
        OpenCommandTemplate::parse("goland {dir}").expect("valid template"),
    ));

    let screen = render_to_text(&mut app, Size::new(120, 40));

    assert!(
        footer_line(&screen).starts_with(
            "enter jump  tab detail  p pin  r rename  o open  y copy  O PR  x kill  ? help  / search"
        ),
        "{screen}"
    );
}

#[test]
fn footer_offers_fold_on_a_session_only_when_it_has_subagents() {
    let mut with_subagents = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(
        &mut with_subagents,
        |row| matches!(row, TableRow::Session(session_row) if session_row.fold != crate::app::Fold::Leaf),
    );
    let mut without = app_with(vec![named("one")]);

    assert!(
        footer_line(&render_to_text(&mut with_subagents, LARGE)).contains("enter jump  space fold")
    );
    assert!(!footer_line(&render_to_text(&mut without, LARGE)).contains("space fold"));
}

#[test]
fn footer_says_x_kills_the_whole_session_on_a_subagent_row() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(&mut app, |row| matches!(row, TableRow::Subagent(_)));
    let mut session_app = app_with(vec![named("one")]);

    assert!(footer_line(&render_to_text(&mut app, LARGE)).contains("x kill session"));
    assert!(!footer_line(&render_to_text(&mut session_app, LARGE)).contains("x kill session"));
}

#[test]
fn kill_prompt_on_a_subagent_row_names_the_subagent() {
    let mut app = app_in_view(
        ViewMode::Tree,
        vec![Session {
            process: Some(SessionProcess {
                pid: 4242,
                start_time: "Mon Dec  7 14:26:39 2026".into(),
            }),
            subagents: vec![Subagent {
                agent_id: "a1".into(),
                agent_type: "Explore".into(),
                is_running: true,
                ..Subagent::default()
            }],
            ..named("one")
        }],
    );
    select_row_matching(&mut app, |row| matches!(row, TableRow::Subagent(_)));
    press(&mut app, KeyCode::Char('x'));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        &screen,
        &["kill one (pid 4242), which runs subagent Explore? y/n"],
    );
}

#[test]
fn o_without_an_open_command_explains_how_to_set_it_up_on_one_line() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('o'));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        footer_line(&screen),
        &["o needs [actions] open_command in config.toml, e.g. open_command = \"goland {dir}\""],
    );
}

#[test]
fn footer_clips_at_the_end_on_a_narrow_terminal() {
    let mut app = app_with(vec![session_with_everything()]).with_open_command(Some(
        OpenCommandTemplate::parse("goland {dir}").expect("valid template"),
    ));

    let screen = render_to_text(&mut app, SMALL);

    let footer = footer_line(&screen);
    assert!(
        footer.starts_with("enter jump  tab detail  p pin  r rename  o open"),
        "{footer}"
    );
    assert!(footer.chars().count() <= 80, "{footer}");
    assert!(footer.contains("? help"), "{footer}");
    assert!(!footer.contains("/ search"), "{footer}");
}

#[test]
fn footer_leads_with_allow_and_deny_for_a_waiting_session() {
    let session = demo_location_in_tmux(permission_session());
    let mut app = app_with(vec![session]).allow_answering_prompts();

    let screen = render_to_text(&mut app, LARGE);

    assert!(
        footer_line(&screen).starts_with("a allow  D deny  enter jump"),
        "{screen}"
    );
}

#[test]
fn footer_offers_pin_only_for_a_top_level_row() {
    let mut flat = app_in_view(ViewMode::Flat, vec![named("one")]);
    let mut grouped = app_in_view(ViewMode::Project, vec![named("one")]);
    select_row_matching(&mut grouped, |row| matches!(row, TableRow::Session(_)));

    assert!(footer_line(&render_to_text(&mut flat, LARGE)).contains("p pin"));
    assert!(!footer_line(&render_to_text(&mut grouped, LARGE)).contains("p pin"));
}

#[test]
fn footer_for_a_group_row_offers_fold_and_pin_but_not_rename() {
    let mut app = app_in_view(ViewMode::Project, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, LARGE);

    let footer = footer_line(&screen);
    assert_shows(footer, &["space fold", "p pin"]);
    assert!(!footer.contains("r rename"), "{footer}");
}

#[test]
fn footer_for_a_subagent_row_offers_the_session_keys_but_not_pin_or_rename() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(&mut app, |row| matches!(row, TableRow::Subagent(_)));

    let screen = render_to_text(&mut app, LARGE);

    let footer = footer_line(&screen);
    assert_shows(
        footer,
        &["enter jump", "space fold", "tab detail", "y copy"],
    );
    assert!(!footer.contains("p pin"), "{footer}");
    assert!(!footer.contains("r rename"), "{footer}");
}

#[test]
fn footer_for_the_earlier_subagents_row_offers_to_show_all() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(&mut app, |row| matches!(row, TableRow::EarlierSubagents(_)));

    let screen = render_to_text(&mut app, LARGE);

    let footer = footer_line(&screen);
    assert!(footer.starts_with("enter show all"), "{footer}");
    assert!(!footer.contains("enter jump"), "{footer}");
    assert!(!footer.contains("x kill"), "{footer}");
}

#[test]
fn footer_for_the_detail_view_lists_the_session_actions() {
    let mut app = app_with(vec![session_with_everything()]);
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        footer_line(&screen),
        &[
            "enter jump",
            "esc back",
            "j/k scroll",
            "y copy",
            "O PR",
            "x kill",
            "? help",
        ],
    );
}

#[test]
fn footer_offers_the_pull_request_only_when_the_session_has_one() {
    let mut app = app_with(vec![Session {
        pr_url: Some("https://github.com/acme/app/pull/1".into()),
        ..named("one")
    }]);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["O PR"]);
}

#[test]
fn allow_on_a_plan_shows_the_approval_choices_and_the_way_out() {
    let mut app = app_with(vec![demo_location_in_tmux(plan_session())]).allow_answering_prompts();
    press(&mut app, KeyCode::Char('a'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &[
            "Approve plan",
            "1  approve, manually approve edits",
            "2  approve, use auto mode",
            "3  decline, keep planning",
            "esc closes, nothing is sent",
        ],
    );
    assert!(!screen.contains("bypass"), "{screen}");
}

#[test]
fn the_highlight_marks_and_reverses_the_selected_choice() {
    let mut app = app_with(vec![demo_location_in_tmux(plan_session())]).allow_answering_prompts();
    press(&mut app, KeyCode::Char('a'));
    press(&mut app, KeyCode::Char('j'));

    let terminal = render_to_terminal(&mut app, MEDIUM);
    let screen = screen_text(&terminal);

    assert_shows(&screen, &["› 2  approve, use auto mode"]);
    assert!(!screen.contains("› 1"), "{screen}");
    let selected = position_in_row(&screen, "approve, use auto mode", "approve, use auto mode");
    let unselected = position_in_row(&screen, "manually approve edits", "manually approve edits");
    let buffer = terminal.backend().buffer();
    assert!(
        buffer[(selected.x, selected.y)]
            .modifier
            .contains(ratatui::style::Modifier::REVERSED)
    );
    assert!(
        !buffer[(unselected.x, unselected.y)]
            .modifier
            .contains(ratatui::style::Modifier::REVERSED)
    );
}

#[test]
fn the_footer_names_the_plan_answers() {
    let mut app = app_with(vec![demo_location_in_tmux(plan_session())]).allow_answering_prompts();

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(&screen, &["a approve plan", "D cancel plan"]);
}
