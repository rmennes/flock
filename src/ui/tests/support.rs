use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Size};
use std::collections::HashSet;

use super::super::*;
use crate::app::{TableRow, ViewMode};
use crate::demo::realistic_sessions as demo_sessions;
use crate::model::{Attention, AttentionSource, EpochMillis, Location, Session};
use crate::pending_request::PendingRequests;
use crate::provider::FixedProvider;
use crate::seen::SeenStore;

pub(super) const SMALL: Size = Size::new(80, 24);

pub(super) const MEDIUM: Size = Size::new(140, 40);

pub(super) const LARGE: Size = Size::new(200, 50);

/// The demo sessions without the request block, so layout tests need not budget its rows. The
/// plan session is left out because it exists only for its request.
pub(super) fn demo_sessions_without_requests() -> Vec<Session> {
    let mut sessions = demo_sessions();
    sessions.retain(|session| session.attention != Attention::NeedsPlan);
    for session in &mut sessions {
        session.pending_requests = PendingRequests::None;
    }
    sessions
}

pub(super) fn render_to_terminal(app: &mut App, size: Size) -> Terminal<TestBackend> {
    let mut terminal =
        Terminal::new(TestBackend::new(size.width, size.height)).expect("test terminal");
    let frame_area = Rect::new(0, 0, size.width, size.height);
    app.set_viewport(viewport(app, frame_area));
    app.set_help_viewport(help_viewport(app, frame_area));
    terminal
        .draw(|frame| render(frame, app))
        .expect("draw succeeds");
    terminal
}

pub(in crate::ui) fn screen_text(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    buffer
        .content()
        .chunks(buffer.area.width.into())
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
        .collect()
}

/// The first cell of `text` where it first appears on screen.
pub(super) fn cell_of_text<'a>(terminal: &'a Terminal<TestBackend>, text: &str) -> &'a Cell {
    let screen = screen_text(terminal);
    let (row, line) = screen
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(text))
        .unwrap_or_else(|| panic!("missing {text:?} in\n{screen}"));
    let column = line[..line.find(text).expect("text on its line")]
        .chars()
        .count();
    &terminal.backend().buffer()[(
        u16::try_from(column).expect("column"),
        u16::try_from(row).expect("row"),
    )]
}

pub(super) fn render_to_text(app: &mut App, size: Size) -> String {
    screen_text(&render_to_terminal(app, size))
}

pub(super) fn app_with(sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
    app.refresh();
    app
}

pub(super) fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

pub(super) fn search_for(app: &mut App, query: &str) {
    press(app, KeyCode::Char('/'));
    for typed in query.chars() {
        press(app, KeyCode::Char(typed));
    }
}

pub(super) fn named(name: &str) -> Session {
    Session {
        session_id: name.into(),
        name: name.into(),
        ..Session::default()
    }
}

/// Where `needle` starts on the first line that also contains `row_marker`.
pub(super) fn position_in_row(screen: &str, row_marker: &str, needle: &str) -> Position {
    let (row, line) = screen
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(row_marker) && line.contains(needle))
        .unwrap_or_else(|| panic!("no line with {row_marker:?} and {needle:?} in\n{screen}"));
    let column = line[..line.find(needle).expect("needle in line")]
        .chars()
        .count();
    Position::new(column as u16, row as u16)
}

pub(super) fn line_containing<'a>(screen: &'a str, needle: &str) -> &'a str {
    screen
        .lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("missing {needle:?} in\n{screen}"))
}

pub(super) fn assert_shows(screen: &str, expected: &[&str]) {
    for text in expected {
        assert!(screen.contains(text), "missing {text:?} in\n{screen}");
    }
}

pub(super) fn unread_tracking_app(sessions: Vec<Session>) -> (App, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("seen.json");
    let mut store = SeenStore::load(path.clone()).expect("load empty store");
    let listed_before = HashSet::from(["before".to_owned()]);
    store.seed([("fixed", &listed_before)], &[]);
    store.save(&[]).expect("save the store of an earlier run");
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]).track_unread(Some(path));
    app.refresh();
    (app, directory)
}

pub(super) fn finished_turn(name: &str) -> Session {
    Session {
        attention: Attention::Idle,
        attention_source: AttentionSource::Reported,
        status_updated_at: Some(EpochMillis(100)),
        model: Some("claude-sonnet-5-5".into()),
        ..named(name)
    }
}

pub(super) const CAPTURE: Size = Size::new(144, 45);

pub(super) fn app_in_view(view: ViewMode, sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]).with_view(view);
    app.refresh();
    app
}

pub(super) fn lines_containing<'a>(screen: &'a str, needle: &str) -> Vec<&'a str> {
    screen
        .lines()
        .filter(|line| line.contains(needle))
        .collect()
}

/// The line right below the first one containing `needle`.
pub(super) fn line_after<'a>(screen: &'a str, needle: &str) -> &'a str {
    let mut lines = screen.lines().skip_while(|line| !line.contains(needle));
    lines.next();
    lines
        .next()
        .unwrap_or_else(|| panic!("nothing after {needle:?} in\n{screen}"))
}

pub(super) fn select_row_containing(app: &mut App, size: Size, needle: &str) {
    for _ in 0..app.rows().len() {
        let screen = render_to_text(app, size);
        let selected = app.selected_index().unwrap_or_default();
        let table_line = screen
            .lines()
            .nth(table_body_top(&screen) + selected)
            .unwrap_or_default();
        if table_line.contains(needle) {
            return;
        }
        press(app, KeyCode::Down);
    }
    panic!("no row with {needle:?}");
}

pub(super) fn table_body_top(screen: &str) -> usize {
    screen
        .lines()
        .position(|line| line.contains("STATE"))
        .expect("table header")
        + 1
}

pub(super) fn row_containing<'a>(screen: &'a str, needle: &str) -> Option<&'a str> {
    screen.lines().find(|line| line.contains(needle))
}

pub(super) fn footer_line(screen: &str) -> &str {
    screen.lines().last().expect("a footer line").trim_end()
}

pub(super) fn select_row_matching(app: &mut App, is_wanted: impl Fn(&TableRow) -> bool) {
    for _ in 0..app.rows().len() {
        if app.selected_row().is_some_and(&is_wanted) {
            return;
        }
        press(app, KeyCode::Char('j'));
    }
    panic!("no row matches");
}

pub(super) fn plan_session() -> Session {
    demo_sessions()
        .into_iter()
        .find(|session| session.attention == Attention::NeedsPlan)
        .expect("the demo has a session with a plan ready")
}

pub(super) fn permission_session() -> Session {
    demo_sessions()
        .into_iter()
        .find(|session| session.attention == Attention::NeedsPermission)
        .expect("the demo has a session waiting for permission")
}

pub(super) fn demo_location_in_tmux(session: Session) -> Session {
    Session {
        location: Location::Tmux { pane: "%1".into() },
        ..session
    }
}

pub(super) fn key_hints(app: &mut App, size: Size) -> Vec<String> {
    let screen = render_to_text(app, size);
    footer_line(&screen)
        .split("  ")
        .map(str::to_owned)
        .collect()
}
