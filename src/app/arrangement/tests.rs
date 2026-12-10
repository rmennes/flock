use crossterm::event::KeyCode;

use crate::app::tests::{
    app_in_view, app_with, app_with_refreshes, app_with_sessions, in_project, press, row_labels,
    selected_label, selected_session_id, session, subagent, type_text, visible_session_ids,
    waiting, with_subagents,
};
use crate::app::{App, SortColumn, SortDirection, SortOrder, ViewMode};
use crate::model::{Attention, Session};
use crate::search::QueryInput;

fn costing(session_id: &str, cost: Option<f64>) -> Session {
    Session {
        estimated_cost_usd: cost,
        ..session(session_id)
    }
}

fn sort_by_cost(app: &mut App) {
    while app.sort_order().column != SortColumn::Cost {
        app.handle_key(press(KeyCode::Char('s')));
    }
    assert_eq!(app.sort_order().column, SortColumn::Cost);
}

#[test]
fn s_cycles_the_sort_column_and_shift_s_reverses_it() {
    let mut app = app_with_sessions(1);
    let mut visited = Vec::new();

    for _ in 0..7 {
        app.handle_key(press(KeyCode::Char('s')));
        visited.push(app.sort_order().column);
    }
    app.handle_key(press(KeyCode::Char('S')));

    assert_eq!(
        visited,
        [
            SortColumn::Name,
            SortColumn::Age,
            SortColumn::Compaction,
            SortColumn::Context,
            SortColumn::Tokens,
            SortColumn::Cost,
            SortColumn::Attention,
        ]
    );
    assert_eq!(app.sort_order().direction, SortDirection::Descending);
}

#[test]
fn sorting_by_cost_puts_sessions_without_a_cost_last_in_both_directions() {
    let mut app = app_with(vec![
        costing("unknown", None),
        costing("cheap", Some(0.5)),
        costing("pricey", Some(8.0)),
    ]);
    sort_by_cost(&mut app);
    let descending = visible_session_ids(&app)
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();

    app.handle_key(press(KeyCode::Char('S')));

    assert_eq!(descending, ["pricey", "cheap", "unknown"]);
    assert_eq!(visible_session_ids(&app), ["cheap", "pricey", "unknown"]);
}

#[test]
fn selection_stays_on_the_session_across_sort_changes() {
    let mut app = app_with(vec![
        costing("pricey", Some(8.0)),
        costing("cheap", Some(0.5)),
        costing("mid", Some(2.0)),
    ]);
    app.handle_key(press(KeyCode::Char('j')));

    sort_by_cost(&mut app);
    let selected_after_sort = selected_session_id(&app).map(str::to_owned);
    app.handle_key(press(KeyCode::Char('S')));

    assert_eq!(selected_after_sort.as_deref(), Some("cheap"));
    assert_eq!(selected_session_id(&app), Some("cheap"));
    assert_eq!(app.selected_index(), Some(0));
}

#[test]
fn sort_order_survives_refreshes_and_keeps_the_selection() {
    let mut app = app_with_refreshes(vec![
        vec![costing("a", Some(1.0)), costing("b", Some(2.0))],
        vec![
            costing("a", Some(5.0)),
            costing("b", Some(2.0)),
            costing("c", Some(3.0)),
        ],
    ]);
    sort_by_cost(&mut app);
    app.handle_key(press(KeyCode::Char('j')));

    app.refresh();

    assert_eq!(visible_session_ids(&app), ["a", "c", "b"]);
    assert_eq!(selected_session_id(&app), Some("a"));
}

#[test]
fn a_search_query_ranks_by_relevance_and_the_sort_returns_when_it_is_cleared() {
    let mut app = app_with(vec![
        Session {
            last_prompt: Some("port flock".into()),
            ..costing("pricey", Some(9.0))
        },
        costing("flock", Some(1.0)),
    ]);
    sort_by_cost(&mut app);
    app.handle_key(press(KeyCode::Char('/')));
    type_text(&mut app, "flock");
    let while_searching = visible_session_ids(&app)
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();

    app.handle_key(press(KeyCode::Esc));

    assert_eq!(while_searching, ["flock", "pricey"]);
    assert_eq!(visible_session_ids(&app), ["pricey", "flock"]);
}

#[test]
fn s_is_typed_into_the_query_while_searching() {
    let mut app = app_with_sessions(2);
    app.handle_key(press(KeyCode::Char('/')));

    type_text(&mut app, "sS");

    assert_eq!(app.search_query().map(QueryInput::text), Some("sS"));
    assert_eq!(app.sort_order(), SortOrder::default());
}

#[test]
fn v_cycles_through_the_four_views_starting_from_tree() {
    let mut app = app_with_sessions(1);
    let mut visited = vec![app.view()];

    for _ in 0..4 {
        app.handle_key(press(KeyCode::Char('v')));
        visited.push(app.view());
    }

    assert_eq!(
        visited,
        [
            ViewMode::Tree,
            ViewMode::Project,
            ViewMode::Host,
            ViewMode::Flat,
            ViewMode::Tree,
        ]
    );
}

#[test]
fn switching_views_keeps_the_selected_session() {
    let mut app = app_with(vec![
        in_project("alpha", session("a")),
        in_project("beta", session("b")),
    ]);
    app.handle_key(press(KeyCode::Char('j')));

    app.handle_key(press(KeyCode::Char('v')));

    assert_eq!(app.view(), ViewMode::Project);
    assert_eq!(selected_label(&app), "session:b");
}

#[test]
fn flat_view_never_shows_subagents() {
    let app = app_in_view(
        ViewMode::Flat,
        vec![with_subagents("busy", vec![subagent("live", true)])],
    );

    assert_eq!(row_labels(&app), ["session:busy"]);
}

#[test]
fn groups_are_ordered_by_their_most_urgent_member() {
    let app = app_in_view(
        ViewMode::Project,
        vec![
            in_project("alpha", session("alpha-busy")),
            in_project("beta", waiting("beta-waiting")),
            in_project(
                "alpha",
                Session {
                    attention: Attention::Idle,
                    ..session("alpha-idle")
                },
            ),
        ],
    );

    assert_eq!(
        row_labels(&app),
        [
            "group:beta",
            "session:beta-waiting",
            "group:alpha",
            "session:alpha-busy",
            "session:alpha-idle",
        ]
    );
}

#[test]
fn equally_urgent_groups_follow_the_active_sort() {
    let mut app = app_in_view(
        ViewMode::Project,
        vec![
            in_project("cheap", costing("cheap-session", Some(0.5))),
            in_project("pricey", costing("pricey-session", Some(8.0))),
        ],
    );

    sort_by_cost(&mut app);

    assert_eq!(
        row_labels(&app),
        [
            "group:pricey",
            "session:pricey-session",
            "group:cheap",
            "session:cheap-session",
        ]
    );
}
