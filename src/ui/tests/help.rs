use crossterm::event::KeyCode;
use ratatui::layout::Size;

use super::support::*;
use crate::app::App;

#[test]
fn help_popup_lists_every_browse_key() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('?'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &[
            "v  ",
            "cycle the view",
            "space",
            "fold or unfold",
            "s/S",
            "sort column",
            "quit",
        ],
    );
}

#[test]
fn help_popup_lists_dismiss_only_while_unread_tracking_is_on() {
    let (mut tracking, _directory) = unread_tracking_app(vec![finished_turn("one")]);
    let mut not_tracking = app_with(vec![named("one")]);
    press(&mut tracking, KeyCode::Char('?'));
    press(&mut not_tracking, KeyCode::Char('?'));

    assert!(render_to_text(&mut tracking, MEDIUM).contains("dismiss an unread session"));
    assert!(!render_to_text(&mut not_tracking, MEDIUM).contains("dismiss an unread session"));
}

#[test]
fn help_popup_closes_on_esc_question_mark_and_q_without_quitting() {
    for closing_key in [KeyCode::Esc, KeyCode::Char('?'), KeyCode::Char('q')] {
        let mut app = app_with(vec![named("one")]);
        press(&mut app, KeyCode::Char('?'));

        press(&mut app, closing_key);

        let screen = render_to_text(&mut app, MEDIUM);
        assert!(!screen.contains("cycle the view"), "{screen}");
        assert!(!app.should_quit());
    }
}

#[test]
fn question_mark_while_searching_is_typed_into_the_query() {
    let mut app = app_with(vec![named("one")]);

    search_for(&mut app, "?");

    let screen = render_to_text(&mut app, MEDIUM);
    assert!(!screen.contains("cycle the view"), "{screen}");
    assert!(!app.is_help_open());
    assert_eq!(app.search_query().map(|query| query.text()), Some("?"));
}

#[test]
fn help_popup_opens_over_the_detail_view_with_its_own_keys() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('?'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &["pgup/pgdn", "scroll a page", "back to the dashboard"],
    );
    assert!(!screen.contains("cycle the view"), "{screen}");
}

#[test]
fn help_popup_renders_on_tiny_terminals_without_panicking() {
    for size in [Size::new(1, 1), Size::new(10, 3), Size::new(30, 8)] {
        let mut dashboard = app_with(vec![named("one")]);
        let mut detail = app_with(vec![named("one")]);
        press(&mut detail, KeyCode::Tab);
        press(&mut dashboard, KeyCode::Char('?'));
        press(&mut detail, KeyCode::Char('?'));

        render_to_text(&mut dashboard, size);
        render_to_text(&mut detail, size);
    }
}

#[test]
fn help_popup_documents_the_panel_number_keys() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('?'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &["1 2 3", "toggle the usage, context and detail panels"],
    );
}

#[test]
fn help_popup_lists_the_open_and_copy_keys() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('?'));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        &screen,
        &[
            "open its directory",
            "open its pull request",
            "copy its path",
        ],
    );
}

#[test]
fn help_popup_scrolls_to_the_keys_below_the_fold() {
    let mut app = app_with_help_on_a_short_terminal();
    let before = render_to_text(&mut app, SHORT);
    assert!(!before.contains("quit"), "{before}");
    assert!(before.contains("pgup/pgdn scroll"), "{before}");

    for _ in 0..3 {
        press(&mut app, KeyCode::PageDown);
    }
    let after = render_to_text(&mut app, SHORT);

    assert!(after.contains("quit"), "{after}");
    assert!(!after.contains("jump to the selected agent"), "{after}");
}

#[test]
fn help_popup_shows_no_scroll_hint_when_everything_fits() {
    let mut app = app_with_help_on_a_short_terminal();

    let screen = render_to_text(&mut app, MEDIUM);

    assert!(!screen.contains("pgup/pgdn scroll"), "{screen}");
}

#[test]
fn tab_switches_the_help_popup_between_keys_and_glossary() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('?'));

    press(&mut app, KeyCode::Tab);
    let glossary = render_to_text(&mut app, LARGE);
    press(&mut app, KeyCode::Tab);
    let keys = render_to_text(&mut app, LARGE);

    assert_shows(
        &glossary,
        &["cache wr", "Text the API processed and stored"],
    );
    assert!(!glossary.contains("cycle the view"), "{glossary}");
    assert_shows(&keys, &["cycle the view"]);
}

#[test]
fn the_glossary_wraps_to_a_narrow_terminal() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('?'));
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, Size::new(40, 60));

    assert_shows(&screen, &["subagent", "result."]);
}

const SHORT: Size = Size::new(80, 12);

fn app_with_help_on_a_short_terminal() -> App {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('?'));
    app
}
