use crossterm::event::KeyCode;
use ratatui::layout::Size;
use ratatui::style::Modifier;

use super::super::*;
use super::support::*;
use crate::app::{App, Column, EnabledColumns};
use crate::model::Session;
use crate::provider::FixedProvider;

#[test]
fn session_without_usage_renders_placeholders() {
    let mut app = app_with(vec![named("scratch")]);

    let screen = render_to_text(&mut app, MEDIUM);

    let row = line_containing(&screen, "working?");
    assert!(row.matches(" - ").count() >= 3, "{row}");
    assert_shows(&screen, &["context -", "tokens  -", "cost    ≈$-"]);
}

#[test]
fn sorting_by_cost_marks_the_column_and_the_header() {
    let mut app = app_with(demo_sessions_without_requests());
    for _ in 0..6 {
        press(&mut app, KeyCode::Char('s'));
    }

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["≈$▼", "sort: cost ▼"]);
    assert!(!screen.contains("STATE▲"), "{screen}");
}

#[test]
fn search_replaces_the_sort_hint_with_relevance() {
    let mut app = app_with(demo_sessions_without_requests());
    search_for(&mut app, "login");

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["sort: relevance"]);
    assert!(!screen.contains("STATE▲"), "{screen}");
}

#[test]
fn rendering_never_panics_on_tiny_or_narrow_terminals() {
    for (width, height) in [(1, 1), (10, 5), (20, 8), (40, 12), (60, 16), (79, 23)] {
        let mut app = app_with(demo_sessions_without_requests());
        render_to_text(&mut app, Size::new(width, height));
        search_for(&mut app, "a");
        render_to_text(&mut app, Size::new(width, height));
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Tab);
        render_to_text(&mut app, Size::new(width, height));
        press(&mut app, KeyCode::Char('G'));
        render_to_text(&mut app, Size::new(width, height));
    }
}

#[test]
fn narrow_terminal_keeps_the_state_and_name_visible() {
    let mut app = app_with(demo_sessions_without_requests());

    let screen = render_to_text(&mut app, Size::new(40, 24));

    assert_shows(&screen, &["permission", "Fix login"]);
}

#[test]
fn the_mark_glyphs_are_one_column_each() {
    use unicode_width::UnicodeWidthStr;

    assert_eq!(header::MARK.width(), 3);
    assert_eq!("ᵛ".width(), 1);
}

#[test]
fn empty_dashboard_centres_the_v_formation_over_its_text() {
    let mut app = App::new(Vec::new());
    app.refresh();

    let terminal = render_to_terminal(&mut app, SMALL);
    let screen = screen_text(&terminal);

    let apex = position_in_row(&screen, "│", "ᵛ");
    let wings = lines_containing(&screen, "ᵛ       ᵛ");
    assert_eq!(wings.len(), 1, "{screen}");
    let wing_line = wings[0];
    let left_wing = wing_line[..wing_line.find('ᵛ').expect("left wing")]
        .chars()
        .count();
    let right_wing = left_wing + 8;
    assert_eq!(
        usize::from(apex.x),
        (left_wing + right_wing) / 2,
        "{screen}"
    );
    let text = position_in_row(&screen, "air", "no agents in the air");
    assert_eq!(text.y, apex.y + 4);
    let buffer = terminal.backend().buffer();
    assert!(buffer[(text.x, text.y)].modifier.contains(Modifier::DIM));
    assert_eq!(buffer[(apex.x, apex.y)].fg, Color::Cyan);
}

#[test]
fn the_nickname_input_replaces_the_search_bar_with_its_own_hints() {
    let mut app = app_with(vec![named("flock")]);
    press(&mut app, KeyCode::Char('r'));

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["nickname: ", "enter save"]);
}

#[test]
fn the_panel_title_counts_columns_dropped_for_width() {
    let mut app = app_with(demo_sessions_without_requests());

    let small = render_to_text(&mut app, SMALL);
    let medium = render_to_text(&mut app, MEDIUM);

    assert_shows(&small, &["╭ sessions · +5 cols hidden ─"]);
    assert_shows(&medium, &["╭ sessions ─"]);
    assert!(!medium.contains("hidden"), "{medium}");
}

#[test]
fn columns_hidden_by_config_are_not_counted_as_dropped() {
    let mut app = App::new(vec![Box::new(FixedProvider(
        demo_sessions_without_requests(),
    ))])
    .with_enabled_columns(EnabledColumns::with_changes(&[], &[Column::Host]));
    app.refresh();

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["╭ sessions · +4 cols hidden ─"]);
}

#[test]
fn the_dashboard_pages_by_the_table_rows_visible_after_a_draw() {
    let sessions = (1..=30).map(|pid| Session {
        pid,
        ..named(&format!("s{pid}"))
    });
    let mut app = app_with(sessions.collect());
    render_to_text(&mut app, Size::new(80, 14));

    press(&mut app, KeyCode::PageDown);

    assert!(app.selected_index().is_some_and(|index| index > 1));
}

#[test]
fn history_shows_the_match_count_and_the_query_bar_while_filtering() {
    let mut app = App::new(Vec::new()).with_fixed_history(crate::demo::history_rows());
    press(&mut app, KeyCode::Char('H'));
    search_for(&mut app, "5e1f0a62");

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &["1/5 ended sessions", "/5e1f0a62", "enter keep filter"],
    );
}

#[test]
fn history_without_matches_says_so() {
    let mut app = App::new(Vec::new()).with_fixed_history(crate::demo::history_rows());
    press(&mut app, KeyCode::Char('H'));
    search_for(&mut app, "no-such-session");

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(&screen, &["No ended sessions match the search"]);
}
