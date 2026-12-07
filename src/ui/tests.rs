use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::{Position, Size};
use ratatui::style::Modifier;

use super::*;
use crate::app::test_sessions::realistic_sessions;
use crate::jump::JumpOutcome;
use crate::model::{Attention, AttentionSource, Location, Session};
use crate::provider::FixedProvider;

const SMALL: Size = Size::new(80, 24);
const MEDIUM: Size = Size::new(120, 40);
const LARGE: Size = Size::new(200, 50);

fn render_to_terminal(app: &mut App, size: Size) -> Terminal<TestBackend> {
    let mut terminal =
        Terminal::new(TestBackend::new(size.width, size.height)).expect("test terminal");
    let frame_area = terminal
        .draw(|frame| render(frame, app))
        .expect("draw succeeds")
        .area;
    app.set_detail_viewport(detail_viewport(app, frame_area));
    terminal
}

fn screen_text(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    buffer
        .content()
        .chunks(buffer.area.width.into())
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
        .collect()
}

fn render_to_text(app: &mut App, size: Size) -> String {
    screen_text(&render_to_terminal(app, size))
}

fn app_with(sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
    app.refresh();
    app
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn search_for(app: &mut App, query: &str) {
    press(app, KeyCode::Char('/'));
    for typed in query.chars() {
        press(app, KeyCode::Char(typed));
    }
}

fn named(name: &str) -> Session {
    Session {
        session_id: name.into(),
        name: name.into(),
        ..Session::default()
    }
}

/// Where `needle` starts on the first line that also contains `row_marker`.
fn position_in_row(screen: &str, row_marker: &str, needle: &str) -> Position {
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

fn line_containing<'a>(screen: &'a str, needle: &str) -> &'a str {
    screen
        .lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("missing {needle:?} in\n{screen}"))
}

fn assert_shows(screen: &str, expected: &[&str]) {
    for text in expected {
        assert!(screen.contains(text), "missing {text:?} in\n{screen}");
    }
}

#[test]
fn dashboard_fits_table_and_detail_pane_in_80_by_24() {
    let sessions = vec![
        Session {
            pid: 41001,
            session_id: "s-1".into(),
            name: "webapp-d0".into(),
            cwd: "/srv/webapp".into(),
            git_branch: Some("fix/login".into()),
            entrypoint: "cli".into(),
            version: Some("2.1.337".into()),
            attention: Attention::NeedsPermission,
            attention_source: AttentionSource::Reported,
            waiting_reason: Some("permission prompt".into()),
            last_prompt: Some("Also validate the email field".into()),
            ..Session::default()
        },
        Session {
            session_id: "s-2".into(),
            name: "connector-w3".into(),
            attention: Attention::Working,
            attention_source: AttentionSource::Inferred,
            current_task: Some("Edit src/lib.rs".into()),
            ..Session::default()
        },
    ];
    let mut app = app_with(sessions);

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(
        &screen,
        &[
            "TASK",
            "permission prompt",
            "working?",
            "Edit src/lib.rs",
            "fix/login",
            "model   - · cli 2.1.337 · pid 41001",
            "Also validate the email field",
            "q quit",
        ],
    );
}

#[test]
fn empty_dashboard_shows_header_placeholder_and_key_hints() {
    let mut app = App::new(Vec::new());
    app.refresh();

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["flock", "No running agent sessions", "q quit"]);
}

#[test]
fn header_counts_sessions_waiting_for_the_user() {
    let mut app = app_with(vec![
        Session {
            attention: Attention::NeedsPermission,
            ..named("fix-login")
        },
        named("refactor"),
    ]);

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["2 sessions · 1 need you", "fix-login"]);
}

#[test]
fn search_bar_shows_the_query_match_count_and_cursor() {
    let mut app = app_with(vec![named("flock"), named("abtop")]);
    search_for(&mut app, "flo");

    let mut terminal = render_to_terminal(&mut app, SMALL);
    let screen = screen_text(&terminal);

    let bar = position_in_row(&screen, "/flo", "/flo");
    assert!(screen.contains("1/2"), "{screen}");
    assert!(!screen.contains("abtop"), "{screen}");
    assert_eq!(
        terminal.get_cursor_position().expect("cursor"),
        Position::new(4, bar.y)
    );
}

#[test]
fn matched_name_chars_are_highlighted() {
    let mut app = app_with(vec![named("my-flock")]);
    search_for(&mut app, "flock");

    let terminal = render_to_terminal(&mut app, SMALL);
    let screen = screen_text(&terminal);

    let name = position_in_row(&screen, "working?", "my-flock");
    let buffer = terminal.backend().buffer();
    assert!(
        !buffer[(name.x, name.y)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );
    assert!(
        buffer[(name.x + 3, name.y)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );
}

#[test]
fn matched_title_chars_are_highlighted_in_the_name_column() {
    let mut app = app_with(vec![Session {
        title: Some("Fix login form".into()),
        ..named("webapp-d0")
    }]);
    search_for(&mut app, "login");

    let terminal = render_to_terminal(&mut app, SMALL);
    let screen = screen_text(&terminal);

    let title = position_in_row(&screen, "working?", "Fix login f");
    let buffer = terminal.backend().buffer();
    assert!(
        !buffer[(title.x, title.y)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );
    assert!(
        buffer[(title.x + 4, title.y)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );
}

#[test]
fn directory_shows_the_searched_form_while_filtering() {
    let home = dirs::home_dir().unwrap_or_default();
    let mut app = app_with(vec![Session {
        cwd: home.join("git/rmennes/flock"),
        ..named("one")
    }]);
    let unfiltered = render_to_text(&mut app, SMALL);
    search_for(&mut app, "rmennes");

    let filtered = render_to_text(&mut app, SMALL);

    assert!(unfiltered.contains("~/g/r/flock"), "{unfiltered}");
    assert!(filtered.contains("…nnes/flock"), "{filtered}");
}

#[test]
fn location_is_tagged_in_the_table_and_described_in_the_detail_pane() {
    let mut app = app_with(vec![Session {
        location: Location::Rex {
            block_id: "block:01a2".into(),
        },
        ..named("one")
    }]);

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(&screen, &["HOST", " rex ", "where   Rex block block:01a2"]);
}

#[test]
fn footer_hints_follow_the_mode() {
    let mut app = app_with(vec![named("one")]);
    let browsing = render_to_text(&mut app, SMALL);
    search_for(&mut app, "o");
    let searching = render_to_text(&mut app, SMALL);
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Tab);

    let detail = render_to_text(&mut app, SMALL);

    assert_shows(&browsing, &["/ search", "s/S sort"]);
    assert_shows(&searching, &["esc cancel", "ranked by relevance"]);
    assert_shows(&detail, &["esc/tab/q back", "g/G top/bottom"]);
}

#[test]
fn jump_outcome_replaces_the_key_hints() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Enter);
    app.take_jump_request();
    app.finish_jump(Ok(JumpOutcome::FocusedWithHint("enable remote control")));

    let screen = render_to_text(&mut app, SMALL);

    assert!(
        screen.contains("jumped to one; enable remote control"),
        "{screen}"
    );
}

#[test]
fn session_with_collect_errors_is_marked_and_explained() {
    let mut app = app_with(vec![Session {
        collect_errors: vec!["reading transcript: permission denied".into()],
        ..named("one")
    }]);

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(
        &screen,
        &["! one", "error   reading transcript: permission denied"],
    );
}

#[test]
fn small_dashboard_keeps_the_table_and_detail_pane_and_drops_the_overview() {
    let mut app = app_with(realistic_sessions());

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(
        &screen,
        &[
            "flock · 6 sessions · 2 need you · ≈$15.95+ · sort: attention ▲",
            "STATE▲",
            "CTX%",
            "Fix login form validation",
            "permission",
            "82%",
            "1.2M",
            "12.3",
            "compacted 2×",
            "PR https://github.com/acme/webapp/pull/482",
            "asked   Also validate the email field",
            "answer  I added an email validator",
        ],
    );
    for dropped in [" usage ", "TOKENS", "BRANCH", "HOST"] {
        assert!(!screen.contains(dropped), "{dropped:?} in\n{screen}");
    }
}

#[test]
fn medium_dashboard_adds_the_overview_band_and_every_column() {
    let mut app = app_with(realistic_sessions());

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &[
            "╭ usage ",
            "╭ context ",
            "╭ sessions ",
            "tok/min",
            "total 14M",
            "input",
            "cache rd",
            "BRANCH",
            "HOST",
            "feat/retry-429",
            "93%",
        ],
    );
}

#[test]
fn large_dashboard_lists_every_session_in_the_context_panel() {
    let mut app = app_with(realistic_sessions());

    let screen = render_to_text(&mut app, LARGE);

    let scratch_lines = screen
        .lines()
        .filter(|line| line.contains("scratch"))
        .count();
    assert_eq!(scratch_lines, 2, "{screen}");
    assert!(!screen.contains("more"), "{screen}");
    assert_shows(&screen, &["answer  I added an email validator"]);
}

#[test]
fn context_percentages_are_coloured_by_how_full_the_window_is() {
    let mut app = app_with(realistic_sessions());

    let terminal = render_to_terminal(&mut app, MEDIUM);
    let screen = screen_text(&terminal);

    let buffer = terminal.backend().buffer();
    let critical = position_in_row(&screen, "question", "93%");
    let warning = position_in_row(&screen, "permission", "82%");
    let fine = position_in_row(&screen, "Dashboard", "40%");
    assert_eq!(buffer[(critical.x, critical.y)].fg, Color::Red);
    assert_eq!(buffer[(warning.x, warning.y)].fg, Color::Yellow);
    assert_eq!(buffer[(fine.x, fine.y)].fg, Color::Green);
}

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
    let mut app = app_with(realistic_sessions());
    for _ in 0..5 {
        press(&mut app, KeyCode::Char('s'));
    }

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["≈$▼", "sort: cost ▼"]);
    assert!(!screen.contains("STATE▲"), "{screen}");
}

#[test]
fn search_replaces_the_sort_hint_with_relevance() {
    let mut app = app_with(realistic_sessions());
    search_for(&mut app, "login");

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["sort: relevance"]);
    assert!(!screen.contains("STATE▲"), "{screen}");
}

#[test]
fn detail_view_shows_the_full_question_and_answer() {
    let mut app = app_with(realistic_sessions());
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &[
            "Fix login form validation · webapp-d0",
            "last question",
            "Also validate the email field and show the error inline",
            "last answer",
            "old toast.",
            "state   permission",
            "started 1h ago",
            "session 0c1d-webapp",
        ],
    );
    assert!(!screen.contains("╭ sessions "), "{screen}");
}

#[test]
fn detail_view_scrolls_to_the_end_of_a_long_answer() {
    let mut app = app_with(vec![Session {
        last_answer: Some(
            (1..=60)
                .map(|line| format!("line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        ..named("long")
    }]);
    press(&mut app, KeyCode::Char('i'));
    let top = render_to_text(&mut app, SMALL);

    press(&mut app, KeyCode::Char('G'));
    let bottom = render_to_text(&mut app, SMALL);

    assert!(!top.contains("line 60"), "{top}");
    assert_shows(&bottom, &["line 60", "56-75/75"]);
    assert!(!bottom.contains("last answer"), "{bottom}");
}

#[test]
fn rendering_never_panics_on_tiny_or_narrow_terminals() {
    for (width, height) in [(1, 1), (10, 5), (20, 8), (40, 12), (60, 16), (79, 23)] {
        let mut app = app_with(realistic_sessions());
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
    let mut app = app_with(realistic_sessions());

    let screen = render_to_text(&mut app, Size::new(40, 24));

    assert_shows(&screen, &["permission", "Fix login"]);
}
