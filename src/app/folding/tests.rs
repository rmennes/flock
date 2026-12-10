use crossterm::event::KeyCode;

use crate::app::scripted_provider::ScriptedProvider;
use crate::app::tests::{
    app_in_view, app_with, app_with_refreshes, finished_one_per_minute, in_project, press,
    row_labels, select_label, selected_label, session, spawned_by, subagent, with_subagents,
};
use crate::app::{App, ViewMode};

#[test]
fn a_session_with_a_running_subagent_starts_unfolded_and_others_folded() {
    let app = app_with(vec![
        with_subagents("busy", vec![subagent("live", true)]),
        with_subagents("done", vec![subagent("old", false)]),
    ]);

    assert_eq!(
        row_labels(&app),
        ["session:busy", "agent:live", "session:done"]
    );
}

#[test]
fn space_folds_and_unfolds_the_selected_session() {
    let mut app = app_with(vec![with_subagents("busy", vec![subagent("live", true)])]);

    app.handle_key(press(KeyCode::Char(' ')));
    let folded = row_labels(&app);
    app.handle_key(press(KeyCode::Char(' ')));

    assert_eq!(folded, ["session:busy"]);
    assert_eq!(row_labels(&app), ["session:busy", "agent:live"]);
}

#[test]
fn right_and_l_unfold_while_left_and_h_fold() {
    let mut app = app_with(vec![with_subagents("done", vec![subagent("old", false)])]);
    let mut row_counts = Vec::new();

    for code in [
        KeyCode::Right,
        KeyCode::Left,
        KeyCode::Char('l'),
        KeyCode::Char('h'),
    ] {
        app.handle_key(press(code));
        row_counts.push(app.rows().len());
    }

    assert_eq!(row_counts, [2, 1, 2, 1]);
}

#[test]
fn minus_folds_every_session_and_plus_unfolds_them_all() {
    let mut app = app_with(vec![
        with_subagents("a", vec![subagent("a-live", true)]),
        with_subagents("b", vec![subagent("b-old", false)]),
    ]);

    app.handle_key(press(KeyCode::Char('-')));
    let folded = row_labels(&app);
    app.handle_key(press(KeyCode::Char('+')));

    assert_eq!(folded, ["session:a", "session:b"]);
    assert_eq!(
        row_labels(&app),
        ["session:a", "agent:a-live", "session:b", "agent:b-old"]
    );
}

#[test]
fn plus_and_minus_fold_every_group_in_the_project_view() {
    let mut app = app_in_view(
        ViewMode::Project,
        vec![
            in_project("alpha", session("a")),
            in_project("beta", session("b")),
        ],
    );

    app.handle_key(press(KeyCode::Char('-')));
    let folded = row_labels(&app);
    app.handle_key(press(KeyCode::Char('+')));

    assert_eq!(folded, ["group:alpha", "group:beta"]);
    assert_eq!(row_labels(&app).len(), 4);
}

#[test]
fn fold_state_survives_a_refresh() {
    let mut app = app_with_refreshes(vec![
        vec![with_subagents("busy", vec![subagent("live", true)])],
        vec![with_subagents(
            "busy",
            vec![subagent("live", true), subagent("new", true)],
        )],
    ]);
    app.handle_key(press(KeyCode::Char(' ')));

    app.refresh();

    assert_eq!(row_labels(&app), ["session:busy"]);
}

#[test]
fn group_fold_state_survives_a_refresh() {
    let mut app = App::new(vec![Box::new(ScriptedProvider(
        vec![
            vec![in_project("alpha", session("a"))],
            vec![
                in_project("alpha", session("a")),
                in_project("alpha", session("b")),
            ],
        ]
        .into(),
    ))])
    .with_view(ViewMode::Project);
    app.refresh();
    app.handle_key(press(KeyCode::Char(' ')));

    app.refresh();

    assert_eq!(row_labels(&app), ["group:alpha"]);
}

#[test]
fn left_on_a_subagent_selects_the_subagent_or_session_that_spawned_it() {
    let mut app = app_with(vec![with_subagents(
        "busy",
        vec![
            subagent("planner", false),
            spawned_by("planner", subagent("worker", true)),
        ],
    )]);
    select_label(&mut app, "agent:worker");

    app.handle_key(press(KeyCode::Left));
    let after_first = selected_label(&app);
    app.handle_key(press(KeyCode::Char('h')));

    assert_eq!(after_first, "agent:planner");
    assert_eq!(selected_label(&app), "session:busy");
    assert_eq!(app.rows().len(), 3, "moving to a parent folds nothing");
}

#[test]
fn left_on_a_session_in_a_group_selects_the_group_header() {
    let mut app = app_in_view(ViewMode::Project, vec![in_project("alpha", session("a"))]);
    select_label(&mut app, "session:a");

    app.handle_key(press(KeyCode::Left));

    assert_eq!(selected_label(&app), "group:alpha");
}

#[test]
fn space_on_a_subagent_folds_its_session_and_selects_it() {
    let mut app = app_with(vec![with_subagents("busy", vec![subagent("live", true)])]);
    select_label(&mut app, "agent:live");

    app.handle_key(press(KeyCode::Char(' ')));

    assert_eq!(row_labels(&app), ["session:busy"]);
    assert_eq!(selected_label(&app), "session:busy");
}

#[test]
fn an_unfolded_session_shows_three_recent_finished_subagents_behind_an_earlier_row() {
    let mut subagents = finished_one_per_minute(5);
    subagents.push(subagent("live", true));
    let app = app_with(vec![with_subagents("busy", subagents)]);

    assert_eq!(
        row_labels(&app),
        [
            "session:busy",
            "agent:live",
            "agent:done4",
            "agent:done3",
            "agent:done2",
            "earlier:2",
        ]
    );
}

#[test]
fn the_earlier_row_belongs_to_the_row_of_its_session() {
    let mut subagents = finished_one_per_minute(5);
    subagents.push(subagent("live", true));
    let app = app_with(vec![
        with_subagents("first", Vec::new()),
        with_subagents("busy", subagents),
    ]);

    let earlier_row = app.rows().last().expect("earlier row");

    assert_eq!(earlier_row.parent_row(), Some(1));
}

#[test]
fn activating_the_earlier_row_shows_every_subagent() {
    for key in [KeyCode::Char(' '), KeyCode::Enter, KeyCode::Right] {
        let mut subagents = finished_one_per_minute(5);
        subagents.push(subagent("live", true));
        let mut app = app_with(vec![with_subagents("busy", subagents)]);
        select_label(&mut app, "earlier:2");

        app.handle_key(press(key));

        assert_eq!(app.rows().len(), 7, "{key:?}");
        assert!(
            !row_labels(&app)
                .iter()
                .any(|label| label.starts_with("earlier"))
        );
        assert_eq!(selected_label(&app), "session:busy", "{key:?}");
        assert_eq!(app.take_jump_request(), None);
    }
}
