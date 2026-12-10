use crossterm::event::KeyCode;
use ratatui::layout::Size;

use super::super::*;
use super::support::*;
use crate::cost_ledger::{CostLedger, Day};
use crate::model::{Attention, Session};
use crate::provider::FixedProvider;

#[test]
fn header_counts_sessions_waiting_for_the_user() {
    let mut app = app_with(vec![
        Session {
            attention: Attention::NeedsPermission,
            ..named("fix-login")
        },
        named("refactor"),
    ]);

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["2 sessions · 1 need you", "fix-login"]);
}

#[test]
fn header_starts_with_the_mark_in_the_accent_colour() {
    let mut app = app_with(vec![named("one")]);

    let terminal = render_to_terminal(&mut app, SMALL);
    let screen = screen_text(&terminal);

    assert!(screen.starts_with("ᵛᵥᵛ flock · 1 session"), "{screen}");
    let flock = position_in_row(&screen, "ᵛᵥᵛ", "flock");
    assert_eq!(flock.x, 4, "each bird is one column wide");
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(0, 0)].fg, Color::Cyan);
    assert_eq!(buffer[(2, 0)].fg, Color::Cyan);
}

#[test]
fn header_names_the_current_view_and_v_cycles_it() {
    let mut app = app_with(vec![named("one")]);
    let mut headers = Vec::new();

    for _ in 0..4 {
        let screen = render_to_text(&mut app, SMALL);
        headers.push(screen.lines().next().unwrap_or_default().to_owned());
        press(&mut app, KeyCode::Char('v'));
    }

    for (header, view) in headers.iter().zip(["tree", "project", "host", "flat"]) {
        assert!(header.contains(&format!("view: {view}")), "{header}");
    }
}

fn header_line(app: &mut App, size: Size) -> String {
    let screen = render_to_text(app, size);
    screen
        .lines()
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_owned()
}

fn app_with_observed_cost(tracking_started_days_ago: i64, cost_usd: f64, size: Size) -> String {
    let today = Day::today();
    let ledger = CostLedger::in_memory(
        today.days_before(tracking_started_days_ago),
        &[(today, cost_usd)],
    );
    let mut app = App::new(Vec::new()).with_cost_ledger(ledger);
    header_line(&mut app, size)
}

#[test]
fn header_shows_the_observed_cost_and_start_at_the_right_edge() {
    let header = app_with_observed_cost(3, 12.5, LARGE);

    let expected_start = Day::today().days_before(3).short_label();
    assert!(
        header.ends_with(&format!("30d ≈$12.50 · since {expected_start}")),
        "{header}"
    );
    assert_eq!(header.chars().count(), usize::from(LARGE.width));
}

#[test]
fn header_omits_since_once_tracking_is_older_than_the_window() {
    let header = app_with_observed_cost(30, 12.5, LARGE);

    assert!(header.ends_with("30d ≈$12.50"), "{header}");
}

#[test]
fn header_drops_the_observed_cost_when_it_does_not_fit() {
    let header = app_with_observed_cost(3, 12.5, Size::new(50, 10));

    assert!(!header.contains("30d"), "{header}");
    assert!(header.contains("flock"), "{header}");
}

#[test]
fn header_hides_the_observed_cost_when_cost_tracking_is_off() {
    let mut app = App::new(Vec::new());

    assert!(!header_line(&mut app, LARGE).contains("30d"));
}

#[test]
fn a_session_cost_increase_is_recorded_and_survives_a_restart() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("observed_cost.json");
    let session_at = |cost_usd| Session {
        estimated_cost_usd: Some(cost_usd),
        ..named("a")
    };
    let mut first_run = App::new(vec![Box::new(FixedProvider(vec![session_at(1.0)]))])
        .track_cost(Some(path.clone()));
    first_run.refresh();
    let mut restarted =
        App::new(vec![Box::new(FixedProvider(vec![session_at(1.75)]))]).track_cost(Some(path));
    restarted.refresh();

    let header = header_line(&mut restarted, LARGE);

    assert!(header.contains("30d ≈$0.75"), "{header}");
}

#[test]
fn a_corrupt_cost_file_is_reported_in_the_footer_and_turns_the_figure_off() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("observed_cost.json");
    std::fs::write(&path, "{not json").expect("write file");
    let mut app = App::new(Vec::new()).track_cost(Some(path));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        &screen,
        &["observed cost is off", "invalid observed cost file"],
    );
    assert!(!screen.contains("30d"), "{screen}");
}

#[cfg(unix)]
#[test]
fn a_cost_file_that_cannot_be_written_is_reported_in_the_footer() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().expect("temp dir");
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o555))
        .expect("set mode");
    let session = Session {
        estimated_cost_usd: Some(1.0),
        ..named("a")
    };
    let mut app = App::new(vec![Box::new(FixedProvider(vec![session]))])
        .track_cost(Some(directory.path().join("observed_cost.json")));

    app.refresh();
    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["observed cost not saved"]);
}
