use ratatui::layout::Size;
use ratatui::style::{Modifier, Style};

use super::support::*;
use crate::app::{TableRow, ViewMode};

const HEIGHT: u16 = 45;

fn table_row_at(view: ViewMode, width: u16, marker: &str) -> String {
    let mut app = app_in_view(view, demo_sessions_without_requests());
    let screen = render_to_text(&mut app, Size::new(width, HEIGHT));
    line_containing(&screen, marker).to_owned()
}

#[test]
fn group_row_text_is_cut_at_the_table_edge_when_no_other_column_fits() {
    assert_eq!(
        table_row_at(ViewMode::Host, 45, "▾ com.jetbrains"),
        "│▾ com.jetbrains.goland  1                  │"
    );
}

#[test]
fn group_row_text_is_cut_before_the_tokens_column_and_shows_group_totals() {
    assert_eq!(
        table_row_at(ViewMode::Host, 100, "▾ com.jetbrains"),
        "│▾ com.jetbrains.goland  1 session · ≈$3.                        340k  3.10                        │"
    );
}

#[test]
fn group_row_text_runs_to_the_tokens_column_on_a_wide_table() {
    assert_eq!(
        table_row_at(ViewMode::Host, 144, "▾ Rex"),
        "│▾ Rex  1 session · ≈$12.34 · 1 need you                                                                1.2M  12.3                             │"
    );
}

#[test]
fn group_row_cost_cell_is_hidden_with_its_column_at_narrow_widths() {
    assert_eq!(
        table_row_at(ViewMode::Host, 45, "▾ Rex"),
        "│▾ Rex  1 session · ≈$12.34                 │"
    );
}

#[test]
fn subagent_row_text_is_cut_before_the_model_column() {
    assert_eq!(
        table_row_at(ViewMode::Tree, 100, "● Explore Find"),
        "│            ├─ ● Explore Find every form haiku 4.5               42k  0.04   1m                   │"
    );
}

#[test]
fn subagent_row_text_is_cut_before_the_cost_column_when_the_model_is_hidden() {
    assert_eq!(
        table_row_at(ViewMode::Tree, 80, "● Explore Find"),
        "│            ├─ ● Explore Find every form         0.04   1m                    │"
    );
}

#[test]
fn subagent_row_text_is_cut_at_the_table_edge_when_only_state_and_name_fit() {
    assert_eq!(
        table_row_at(ViewMode::Tree, 30, "● Explore Fin"),
        "│            ├─ ● Explore Fin│"
    );
}

#[test]
fn subagent_row_shows_the_description_the_model_and_its_numbers_on_a_wide_table() {
    assert_eq!(
        table_row_at(ViewMode::Tree, 144, "● Explore Find"),
        "│            ├─ ● Explore Find every form that posts credentials           haiku 4.5                     42k  0.04   1m                        │"
    );
}

#[test]
fn earlier_subagents_row_spans_from_the_name_column() {
    assert_eq!(
        table_row_at(ViewMode::Tree, 80, "+22 earlier"),
        "│            └─ +22 earlier                                                    │"
    );
    assert_eq!(
        table_row_at(ViewMode::Tree, 30, "+22 earlier"),
        "│            └─ +22 earlier  │"
    );
}

#[test]
fn subagent_row_clips_to_the_name_column_when_the_task_column_is_hidden() {
    assert_eq!(
        table_row_at(ViewMode::Tree, 45, "● Explore F"),
        "│            ├─ ● Explore F                 │"
    );
}

#[test]
fn matched_characters_of_a_subagent_name_are_highlighted_over_the_table() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    search_for(&mut app, "toasts");
    let terminal = render_to_terminal(&mut app, Size::new(144, HEIGHT));
    let screen = screen_text(&terminal);
    let position = position_in_row(&screen, "✓ Explore List", "toasts");

    let cell = &terminal.backend().buffer()[position];

    assert_eq!(cell.symbol(), "t");
    assert_ne!(cell.style(), Style::new());
}

#[test]
fn the_selected_subagent_row_is_reversed_across_its_spanning_text() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(&mut app, |row| matches!(row, TableRow::Subagent(_)));
    let terminal = render_to_terminal(&mut app, Size::new(144, HEIGHT));
    let screen = screen_text(&terminal);
    let position = position_in_row(&screen, "test-runner", "test-runner");

    let cell = &terminal.backend().buffer()[position];

    assert!(cell.modifier.contains(Modifier::REVERSED), "{cell:?}");
}
