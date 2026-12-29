use crossterm::event::KeyCode;

use super::support::*;
use crate::app::{App, Panel, PanelVisibility, TableRow, ViewMode};
use crate::jump::JumpOutcome;
use crate::model::{Attention, Location, Session, SessionProcess};
use crate::provider::{FixedProvider, Provider};

#[test]
fn footer_hints_follow_the_mode() {
    let mut app = app_with(vec![named("one")]);
    let browsing = render_to_text(&mut app, SMALL);
    search_for(&mut app, "o");
    let searching = render_to_text(&mut app, SMALL);
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Tab);

    let detail = render_to_text(&mut app, SMALL);

    assert_shows(&browsing, &["enter jump", "? help"]);
    assert_shows(&searching, &["esc cancel", "ranked by relevance"]);
    assert!(!searching.contains("? help"), "{searching}");
    assert_shows(&detail, &["? help", "esc back", "j/k scroll", "enter jump"]);
}

#[test]
fn jump_outcome_replaces_the_key_hints() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Enter);
    app.take_jump_request();
    app.finish_jump(Ok(JumpOutcome::FocusedWithHint("enable remote control")));

    let screen = render_to_text(&mut app, SMALL);

    assert!(
        screen.contains("jumped to one; enable remote control"),
        "{screen}"
    );
}

#[test]
fn footer_shows_dismiss_only_for_an_unread_selected_session() {
    let (mut tracking, _directory) = unread_tracking_app(vec![finished_turn("one")]);
    let mut idle_tracking = App::new(Vec::new());
    let mut idle = app_with(vec![named("one")]);

    assert!(render_to_text(&mut tracking, LARGE).contains("d dismiss"));
    assert!(!render_to_text(&mut idle_tracking, LARGE).contains("d dismiss"));
    assert!(!render_to_text(&mut idle, LARGE).contains("d dismiss"));
}

#[test]
fn footer_hides_dismiss_when_the_selected_session_is_not_unread() {
    let (mut app, _directory) = unread_tracking_app(vec![
        finished_turn("unread"),
        Session {
            attention: Attention::Working,
            ..named("working")
        },
    ]);
    press(&mut app, KeyCode::Char('j'));

    let screen = render_to_text(&mut app, LARGE);

    assert!(!screen.contains("d dismiss"), "{screen}");
}

#[test]
fn a_seen_file_problem_replaces_the_key_hints() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("seen.json");
    std::fs::write(&path, "{not json").expect("write file");
    let mut app = App::new(Vec::new()).track_unread(Some(path));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["unread tracking is off", "invalid seen file"]);
    assert!(!screen.contains("j/k move"), "{screen}");
}

#[test]
fn kill_confirmation_replaces_the_key_hints() {
    let mut app = app_with(vec![Session {
        process: Some(SessionProcess {
            pid: 4242,
            start_time: "Mon Dec  7 14:26:39 2026".into(),
        }),
        ..named("one")
    }]);
    press(&mut app, KeyCode::Char('x'));

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["kill one (pid 4242)? y/n"]);
    assert!(!screen.contains("j/k move"), "{screen}");
}

#[test]
fn a_watch_warning_replaces_the_key_hints() {
    let mut app = app_with(vec![named("one")]);
    app.report_watch_error(&anyhow::anyhow!("too many open files"));

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["file watcher: too many open files"]);
    assert!(!screen.contains("j/k move"), "{screen}");
}

#[test]
fn a_kill_confirmation_hides_a_watch_warning() {
    let mut app = app_with(vec![Session {
        process: Some(SessionProcess {
            pid: 4242,
            start_time: "Mon Dec  7 14:26:39 2026".into(),
        }),
        ..named("one")
    }]);
    app.report_watch_error(&anyhow::anyhow!("too many open files"));
    press(&mut app, KeyCode::Char('x'));

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["kill one (pid 4242)? y/n"]);
    assert!(!screen.contains("file watcher"), "{screen}");
}

#[test]
fn footer_shows_kill_for_a_live_session_in_browse_and_detail_view() {
    let mut app = app_with(vec![named("one")]);
    let browsing = key_hints(&mut app, MEDIUM);
    press(&mut app, KeyCode::Tab);

    let detail = key_hints(&mut app, SMALL);

    assert!(browsing.contains(&"x kill".to_owned()), "{browsing:?}");
    assert!(detail.contains(&"x kill".to_owned()), "{detail:?}");
}

#[test]
fn footer_hides_kill_for_the_earlier_subagents_row() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    let mut hints_per_row = Vec::new();
    for _ in 0..app.rows().len() {
        if matches!(app.selected_row(), Some(TableRow::EarlierSubagents(_))) {
            hints_per_row.push(key_hints(&mut app, LARGE));
        }
        press(&mut app, KeyCode::Char('j'));
    }

    assert!(!hints_per_row.is_empty());
    for hints in hints_per_row {
        assert!(!hints.contains(&"x kill".to_owned()), "{hints:?}");
    }
}

#[test]
fn footer_shows_next_waiting_only_when_a_session_needs_you() {
    let mut quiet = app_with(vec![named("one")]);
    let mut waiting = app_with(vec![Session {
        attention: Attention::NeedsAnswer,
        ..named("one")
    }]);

    assert!(!key_hints(&mut quiet, LARGE).contains(&"n/N waiting".to_owned()));
    assert!(key_hints(&mut waiting, LARGE).contains(&"n/N waiting".to_owned()));
}

#[test]
fn footer_offers_allow_and_deny_only_when_prompt_answers_are_on() {
    let session = demo_location_in_tmux(permission_session());
    let mut enabled = app_with(vec![session.clone()]).allow_answering_prompts();
    let mut disabled = app_with(vec![session]);

    assert!(render_to_text(&mut enabled, LARGE).contains("a allow  D deny"));
    assert!(!render_to_text(&mut disabled, LARGE).contains("a allow"));
}

#[test]
fn footer_keeps_the_answer_hints_beside_the_request_summary_when_the_panel_is_hidden() {
    let session = demo_location_in_tmux(permission_session());
    let mut app = app_with(vec![session])
        .allow_answering_prompts()
        .with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Detail]));

    let screen = render_to_text(&mut app, LARGE);

    assert!(screen.contains("a allow  D deny  waiting:"), "{screen}");
}

#[test]
fn footer_explains_an_unsupported_terminal_instead_of_offering_the_keys() {
    let session = Session {
        location: Location::ITerm {
            tty: "/dev/ttys001".into(),
        },
        ..permission_session()
    };
    let mut app = app_with(vec![session]).allow_answering_prompts();

    let screen = render_to_text(&mut app, LARGE);

    assert!(
        screen.contains("can't answer prompts in this terminal"),
        "{screen}"
    );
    assert!(!screen.contains("a allow"));
}

#[test]
fn footer_omits_keys_that_only_live_in_the_help_popup() {
    let mut app = app_with(vec![named("one")]);

    let screen = render_to_text(&mut app, LARGE);

    for hint in ["v view", "s/S sort", "j/k move", "q quit"] {
        assert!(!screen.contains(hint), "{hint:?} in\n{screen}");
    }
}

#[test]
fn footer_does_not_list_the_panel_number_keys() {
    let mut app = app_with(vec![named("one")]);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["enter jump", "? help"]);
    assert!(!screen.contains("3 detail"), "{screen}");
}

struct UnreachableProvider;

impl Provider for UnreachableProvider {
    fn name(&self) -> &'static str {
        "unreachable"
    }

    fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
        anyhow::bail!("server unreachable")
    }
}

fn app_with_an_unreachable_provider_and_a_hidden_detail_panel(session: Session) -> App {
    let mut app = App::new(vec![
        Box::new(UnreachableProvider),
        Box::new(FixedProvider(vec![session])),
    ])
    .with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Detail]));
    app.refresh();
    app
}

#[test]
fn another_providers_failure_leaves_the_footer_to_the_hidden_panels_request() {
    let mut app = app_with_an_unreachable_provider_and_a_hidden_detail_panel(permission_session());

    let screen = render_to_text(&mut app, LARGE);

    assert!(footer_line(&screen).contains("waiting:"), "{screen}");
}

#[test]
fn a_provider_failure_shows_in_the_footer_when_no_request_needs_the_line() {
    let mut app = app_with_an_unreachable_provider_and_a_hidden_detail_panel(named("one"));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        &screen,
        &["collecting unreachable sessions: server unreachable"],
    );
}
