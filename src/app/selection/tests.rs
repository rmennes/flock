use crossterm::event::KeyCode;

use crate::app::tests::{
    app_in_view, app_with, app_with_refreshes, app_with_sessions, in_project, press, select_label,
    selected_label, selected_session_id, session, subagent, waiting, with_subagents,
};
use crate::app::{App, ViewMode, Viewport};

#[test]
fn selection_follows_the_session_when_it_moves() {
    let mut app = app_with_refreshes(vec![
        vec![session("a"), session("b"), session("c")],
        vec![session("c"), session("a"), session("b")],
    ]);
    app.handle_key(press(KeyCode::Char('j')));

    app.refresh();

    assert_eq!(selected_session_id(&app), Some("b"));
    assert_eq!(app.selected_index(), Some(2));
}

#[test]
fn selection_keeps_its_position_when_the_session_ends() {
    let mut app = app_with_refreshes(vec![
        vec![session("a"), session("b"), session("c")],
        vec![session("a"), session("c")],
    ]);
    app.handle_key(press(KeyCode::Char('j')));

    app.refresh();

    assert_eq!(selected_session_id(&app), Some("c"));
}

#[test]
fn selection_clamps_when_the_last_session_ends() {
    let mut app = app_with_refreshes(vec![vec![session("a"), session("b")], vec![session("a")]]);
    app.handle_key(press(KeyCode::Char('j')));

    app.refresh();

    assert_eq!(selected_session_id(&app), Some("a"));
}

#[test]
fn selection_is_empty_without_sessions() {
    let mut app = app_with_sessions(0);

    app.handle_key(press(KeyCode::Char('j')));

    assert_eq!(app.selected_index(), None);
}

#[test]
fn j_and_down_move_selection_forward() {
    let mut app = app_with_sessions(3);

    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Down));

    assert_eq!(app.selected_index(), Some(2));
}

#[test]
fn selection_stops_at_last_session() {
    let mut app = app_with_sessions(2);

    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Char('j')));

    assert_eq!(app.selected_session().map(|session| session.pid), Some(2));
}

#[test]
fn k_and_up_move_selection_back_and_stop_at_first() {
    let mut app = app_with_sessions(3);
    app.handle_key(press(KeyCode::Char('j')));

    app.handle_key(press(KeyCode::Char('k')));
    app.handle_key(press(KeyCode::Up));

    assert_eq!(app.selected_index(), Some(0));
}

#[test]
fn n_and_shift_n_cycle_through_inbox_sessions_and_wrap() {
    let mut app = app_with(vec![
        waiting("w1"),
        waiting("w2"),
        session("busy1"),
        session("busy2"),
    ]);
    let mut visited = Vec::new();

    for key in ['n', 'n', 'N', 'N'] {
        app.handle_key(press(KeyCode::Char(key)));
        visited.push(selected_session_id(&app).unwrap_or_default().to_owned());
    }

    assert_eq!(visited, ["w2", "w1", "w2", "w1"]);
}

#[test]
fn n_jumps_from_a_working_session_to_the_next_inbox_session() {
    let mut app = app_with(vec![waiting("w1"), session("busy1"), session("busy2")]);
    app.handle_key(press(KeyCode::Char('j')));

    app.handle_key(press(KeyCode::Char('n')));

    assert_eq!(selected_session_id(&app), Some("w1"));
}

#[test]
fn n_without_inbox_sessions_keeps_the_selection() {
    let mut app = app_with(vec![session("busy1"), session("busy2")]);
    app.handle_key(press(KeyCode::Char('j')));

    app.handle_key(press(KeyCode::Char('n')));

    assert_eq!(selected_session_id(&app), Some("busy2"));
}

fn with_page_height(mut app: App, page_height: u16) -> App {
    app.set_viewport(Viewport {
        page_height,
        max_scroll_offset: 0,
    });
    app
}

#[test]
fn page_down_and_page_up_move_the_selection_by_the_visible_rows() {
    let mut app = with_page_height(app_with_sessions(10), 4);

    app.handle_key(press(KeyCode::PageDown));
    assert_eq!(app.selected_index(), Some(4));
    app.handle_key(press(KeyCode::PageUp));

    assert_eq!(app.selected_index(), Some(0));
}

#[test]
fn paging_stops_at_both_ends_of_the_table() {
    let mut app = with_page_height(app_with_sessions(5), 4);

    app.handle_key(press(KeyCode::PageDown));
    app.handle_key(press(KeyCode::PageDown));
    assert_eq!(app.selected_index(), Some(4));
    app.handle_key(press(KeyCode::PageUp));
    app.handle_key(press(KeyCode::PageUp));

    assert_eq!(app.selected_index(), Some(0));
}

#[test]
fn paging_moves_one_row_before_the_table_has_been_drawn() {
    let mut app = app_with_sessions(3);

    app.handle_key(press(KeyCode::PageDown));

    assert_eq!(app.selected_index(), Some(1));
}

#[test]
fn page_down_moves_among_the_matches_while_searching() {
    let mut app = with_page_height(app_with_sessions(10), 3);
    app.handle_key(press(KeyCode::Char('/')));
    app.handle_key(press(KeyCode::Char('s')));

    app.handle_key(press(KeyCode::PageDown));

    assert_eq!(app.selected_index(), Some(3));
}

#[test]
fn a_selected_subagent_is_exposed_for_the_detail_pane() {
    let mut app = app_with(vec![with_subagents("busy", vec![subagent("live", true)])]);
    select_label(&mut app, "agent:live");

    assert_eq!(
        app.selected_subagent()
            .map(|selected| selected.agent_id.as_str()),
        Some("live")
    );
    assert_eq!(selected_session_id(&app), Some("busy"));
}

#[test]
fn n_lands_on_a_folded_group_hiding_a_waiting_session() {
    let mut app = app_in_view(
        ViewMode::Project,
        vec![
            in_project("alpha", session("busy")),
            in_project("beta", waiting("w")),
        ],
    );
    app.handle_key(press(KeyCode::Char('-')));
    app.handle_key(press(KeyCode::Char('j')));

    app.handle_key(press(KeyCode::Char('n')));

    assert_eq!(selected_label(&app), "group:beta");
}
