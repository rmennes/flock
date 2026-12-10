use crossterm::event::KeyCode;

use crate::app::detail_view::DetailView;
use crate::app::tests::{
    app_in_view, app_with_refreshes, app_with_sessions, in_project, press, selected_session_id,
    session, status_message, waiting,
};
use crate::app::{App, ViewMode, Viewport};

fn app_in_detail_view(viewport: Viewport) -> App {
    let mut app = app_with_sessions(2);
    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Tab));
    app.set_viewport(viewport);
    app
}

fn detail_scroll_offset(app: &App) -> Option<u16> {
    app.detail_view().map(DetailView::scroll_offset)
}

const TALL_CONTENT: Viewport = Viewport {
    page_height: 10,
    max_scroll_offset: 25,
};

#[test]
fn tab_and_i_open_the_detail_view_at_the_top() {
    for key in [KeyCode::Tab, KeyCode::Char('i')] {
        let mut app = app_with_sessions(1);

        app.handle_key(press(key));

        assert_eq!(detail_scroll_offset(&app), Some(0));
    }
}

#[test]
fn tab_on_a_group_of_several_sessions_explains_why_no_detail_view_opens() {
    let mut app = app_in_view(
        ViewMode::Project,
        vec![
            in_project("alpha", session("a")),
            in_project("alpha", session("b")),
        ],
    );

    app.handle_key(press(KeyCode::Tab));

    assert_eq!(app.detail_view(), None);
    assert_eq!(
        status_message(&app).as_deref(),
        Some("select a single session to open its detail")
    );
}

#[test]
fn detail_view_scrolls_by_line_and_page_within_its_content() {
    let mut app = app_in_detail_view(TALL_CONTENT);
    let mut offsets = Vec::new();

    for code in [
        KeyCode::Char('j'),
        KeyCode::Down,
        KeyCode::PageDown,
        KeyCode::Char('k'),
        KeyCode::PageDown,
        KeyCode::PageDown,
        KeyCode::PageUp,
        KeyCode::Char('g'),
        KeyCode::Up,
        KeyCode::Char('G'),
    ] {
        app.handle_key(press(code));
        offsets.push(detail_scroll_offset(&app).unwrap_or_default());
    }

    assert_eq!(offsets, [1, 2, 12, 11, 21, 25, 15, 0, 0, 25]);
}

#[test]
fn shrinking_content_clamps_the_detail_scroll() {
    let mut app = app_in_detail_view(TALL_CONTENT);
    app.handle_key(press(KeyCode::Char('G')));

    app.set_viewport(Viewport {
        page_height: 10,
        max_scroll_offset: 4,
    });

    assert_eq!(detail_scroll_offset(&app), Some(4));
}

#[test]
fn esc_tab_and_q_close_the_detail_view_without_quitting() {
    for key in [KeyCode::Esc, KeyCode::Tab, KeyCode::Char('q')] {
        let mut app = app_in_detail_view(TALL_CONTENT);

        app.handle_key(press(key));

        assert!(app.detail_view().is_none());
        assert!(!app.should_quit());
        assert_eq!(selected_session_id(&app), Some("s2"));
    }
}

#[test]
fn enter_in_the_detail_view_jumps_and_keeps_it_open() {
    let mut app = app_in_detail_view(TALL_CONTENT);

    app.handle_key(press(KeyCode::Enter));

    assert!(app.take_jump_request().is_some());
    assert!(app.detail_view().is_some());
}

#[test]
fn detail_view_closes_when_its_session_ends() {
    let mut app = app_with_refreshes(vec![vec![session("a"), session("b")], vec![session("a")]]);
    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Tab));

    app.refresh();

    assert!(app.detail_view().is_none());
}

#[test]
fn detail_view_stays_open_while_its_session_moves() {
    let mut app = app_with_refreshes(vec![
        vec![session("a"), session("b")],
        vec![waiting("b"), session("a")],
    ]);
    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Tab));

    app.refresh();

    assert!(app.detail_view().is_some());
    assert_eq!(selected_session_id(&app), Some("b"));
}
