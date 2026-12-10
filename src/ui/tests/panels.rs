use crossterm::event::KeyCode;
use ratatui::style::Modifier;

use super::super::*;

use super::support::*;

#[test]
fn every_toggleable_panel_title_leads_with_its_number() {
    let mut app = app_with(demo_sessions_without_requests());

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["╭ ¹usage ", "╭ ²context ", "╭ ³"]);
}

#[test]
fn panel_number_is_highlighted_apart_from_the_title() {
    let mut app = app_with(demo_sessions_without_requests());

    let terminal = render_to_terminal(&mut app, LARGE);

    let screen = screen_text(&terminal);
    let usage_digit = position_in_row(&screen, "usage", "¹usage");
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(usage_digit.x, usage_digit.y)].fg, Color::Yellow);
    assert_ne!(buffer[(usage_digit.x + 1, usage_digit.y)].fg, Color::Yellow);
    let digit_cell = &buffer[(usage_digit.x, usage_digit.y)];
    let name_cell = &buffer[(usage_digit.x + 1, usage_digit.y)];
    assert!(!digit_cell.modifier.contains(Modifier::BOLD));
    assert!(name_cell.modifier.contains(Modifier::BOLD));
}

#[test]
fn the_session_table_title_has_no_number() {
    let mut app = app_with(vec![named("one")]);

    let screen = render_to_text(&mut app, LARGE);

    let table_title = row_containing(&screen, " sessions ").expect("table title");
    assert!(!table_title.contains(char::is_numeric), "{table_title}");
}

#[test]
fn pressing_a_number_hides_and_shows_its_panel() {
    let mut app = app_with(demo_sessions_without_requests());

    press(&mut app, KeyCode::Char('1'));
    let without_usage = render_to_text(&mut app, LARGE);
    press(&mut app, KeyCode::Char('1'));
    let with_usage = render_to_text(&mut app, LARGE);

    assert!(!without_usage.contains("╭ ¹usage"), "{without_usage}");
    assert!(with_usage.contains("╭ ¹usage"), "{with_usage}");
}

#[test]
fn hiding_the_usage_panel_gives_the_context_panel_the_full_width() {
    let mut app = app_with(demo_sessions_without_requests());
    let both = render_to_text(&mut app, LARGE);
    press(&mut app, KeyCode::Char('1'));

    let context_only = render_to_text(&mut app, LARGE);

    let title_column = |screen: &str| {
        row_containing(screen, "context ·")
            .and_then(|line| line.find("context ·"))
            .expect("context title")
    };
    assert!(
        title_column(&context_only) < title_column(&both),
        "{context_only}"
    );
    assert!(!context_only.contains("╭ ¹usage"), "{context_only}");
}

#[test]
fn hiding_the_detail_panel_leaves_the_table_the_freed_rows() {
    let mut app = app_with(demo_sessions_without_requests());
    let table_rows = |screen: &str| screen.lines().filter(|line| line.contains('│')).count();
    let before = table_rows(&render_to_text(&mut app, MEDIUM));

    press(&mut app, KeyCode::Char('3'));
    let after = render_to_text(&mut app, MEDIUM);

    assert!(!after.contains("╭ ³"), "{after}");
    assert!(table_rows(&after) >= before, "{after}");
}

#[test]
fn hiding_every_panel_leaves_only_the_session_table() {
    let mut app = app_with(demo_sessions_without_requests());
    for digit in ['1', '2', '3'] {
        press(&mut app, KeyCode::Char(digit));
    }

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(&screen, &[" sessions "]);
    for hidden in ["╭ ¹usage", "╭ ²context", "╭ ³", "tok/min"] {
        assert!(!screen.contains(hidden), "{hidden:?} in\n{screen}");
    }
}
