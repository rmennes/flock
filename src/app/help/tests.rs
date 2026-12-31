use crossterm::event::KeyCode;

use crate::app::tests::{app_with_sessions, press};
use crate::app::{App, HelpTab, Viewport};

const TALL_HELP: Viewport = Viewport {
    page_height: 5,
    max_scroll_offset: 12,
};

fn app_with_help_open(viewport: Viewport) -> App {
    let mut app = app_with_sessions(1);
    app.handle_key(press(KeyCode::Char('?')));
    app.set_help_viewport(viewport);
    app
}

#[test]
fn arrow_keys_scroll_the_help_one_line_and_stop_at_both_ends() {
    let mut app = app_with_help_open(TALL_HELP);

    app.handle_key(press(KeyCode::Up));
    assert_eq!(app.help_scroll_offset(), 0);

    app.handle_key(press(KeyCode::Down));
    app.handle_key(press(KeyCode::Down));
    assert_eq!(app.help_scroll_offset(), 2);

    for _ in 0..20 {
        app.handle_key(press(KeyCode::Down));
    }
    assert_eq!(app.help_scroll_offset(), 12);
}

#[test]
fn page_keys_scroll_the_help_by_the_visible_rows() {
    let mut app = app_with_help_open(TALL_HELP);

    app.handle_key(press(KeyCode::PageDown));
    assert_eq!(app.help_scroll_offset(), 5);

    app.handle_key(press(KeyCode::PageDown));
    app.handle_key(press(KeyCode::PageDown));
    assert_eq!(app.help_scroll_offset(), 12);

    app.handle_key(press(KeyCode::PageUp));
    assert_eq!(app.help_scroll_offset(), 7);
}

#[test]
fn scrolling_the_help_leaves_the_screen_underneath_alone() {
    let mut app = app_with_sessions(3);
    app.handle_key(press(KeyCode::Char('?')));
    app.set_help_viewport(TALL_HELP);
    let selected_before = selected_id(&app);

    app.handle_key(press(KeyCode::Down));
    app.handle_key(press(KeyCode::PageDown));

    assert_eq!(selected_id(&app), selected_before);
}

#[test]
fn reopening_the_help_starts_at_the_top() {
    let mut app = app_with_help_open(TALL_HELP);
    app.handle_key(press(KeyCode::PageDown));
    app.handle_key(press(KeyCode::Esc));

    app.handle_key(press(KeyCode::Char('?')));

    assert_eq!(app.help_scroll_offset(), 0);
}

#[test]
fn the_offset_is_pulled_back_when_the_help_grows_to_fit() {
    let mut app = app_with_help_open(TALL_HELP);
    app.handle_key(press(KeyCode::PageDown));
    app.handle_key(press(KeyCode::PageDown));

    app.set_help_viewport(Viewport {
        page_height: 40,
        max_scroll_offset: 0,
    });

    assert_eq!(app.help_scroll_offset(), 0);
}

#[test]
fn switching_tabs_starts_the_other_tab_at_the_top() {
    let mut app = app_with_help_open(TALL_HELP);
    app.handle_key(press(KeyCode::PageDown));

    app.handle_key(press(KeyCode::Tab));

    assert_eq!(app.help_tab(), HelpTab::Glossary);
    assert_eq!(app.help_scroll_offset(), 0);
}

#[test]
fn reopening_the_help_starts_on_the_keys() {
    let mut app = app_with_help_open(TALL_HELP);
    app.handle_key(press(KeyCode::Tab));
    app.handle_key(press(KeyCode::Esc));

    app.handle_key(press(KeyCode::Char('?')));

    assert_eq!(app.help_tab(), HelpTab::Keys);
}

fn selected_id(app: &App) -> Option<String> {
    app.selected_session()
        .map(|session| session.session_id.clone())
}
