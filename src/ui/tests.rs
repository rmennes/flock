use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::{Position, Size};
use ratatui::style::Modifier;

use super::*;
use crate::actions::OpenCommandTemplate;
use crate::app::{Column, EnabledColumns, Panel, PanelVisibility, TableRow, ViewMode};
use crate::cost_ledger::{CostLedger, Day};
use crate::demo::{chat, realistic_sessions as demo_sessions};
use crate::jump::JumpOutcome;
use crate::model::{
    Attention, AttentionSource, ChatRole, EpochMillis, Location, Session, Subagent,
};
use crate::pending_request::PendingRequests;
use crate::provider::FixedProvider;
use crate::seen::SeenStore;

const SMALL: Size = Size::new(80, 24);
const MEDIUM: Size = Size::new(140, 40);
const LARGE: Size = Size::new(200, 50);

/// The demo sessions without the request block, so layout tests need not budget its rows.
fn demo_sessions_without_requests() -> Vec<Session> {
    let mut sessions = demo_sessions();
    for session in &mut sessions {
        session.pending_requests = PendingRequests::None;
    }
    sessions
}

fn render_to_terminal(app: &mut App, size: Size) -> Terminal<TestBackend> {
    let mut terminal =
        Terminal::new(TestBackend::new(size.width, size.height)).expect("test terminal");
    let frame_area = terminal
        .draw(|frame| render(frame, app))
        .expect("draw succeeds")
        .area;
    app.set_viewport(viewport(app, frame_area));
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
            recent_chat: chat(&[(ChatRole::User, "Also validate the email field")]),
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
            "U Also validate the email field",
            "enter jump",
        ],
    );
}

#[test]
fn empty_dashboard_shows_header_placeholder_and_key_hints() {
    let mut app = App::new(Vec::new());
    app.refresh();

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["flock", "no agents in the air", "/ search"]);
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

    assert_shows(&browsing, &["enter jump", "? help"]);
    assert_shows(&searching, &["esc cancel", "ranked by relevance"]);
    assert!(!searching.contains("? help"), "{searching}");
    assert_shows(&detail, &["? help", "esc back", "j/k scroll", "enter jump"]);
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

fn unread_tracking_app(sessions: Vec<Session>) -> (App, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("seen.json");
    SeenStore::load(path.clone())
        .expect("load empty store")
        .save(&[])
        .expect("save empty store");
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]).track_unread(Some(path));
    app.refresh();
    (app, directory)
}

fn finished_turn(name: &str) -> Session {
    Session {
        attention: Attention::Idle,
        attention_source: AttentionSource::Reported,
        status_updated_at: Some(EpochMillis(100)),
        model: Some("claude-sonnet-5-5".into()),
        ..named(name)
    }
}

#[test]
fn footer_shows_dismiss_only_for_an_unread_selected_session() {
    let (mut tracking, _directory) = unread_tracking_app(vec![finished_turn("one")]);
    let mut idle_tracking = App::new(Vec::new());
    let mut idle = app_with(vec![named("one")]);

    assert!(render_to_text(&mut tracking, LARGE).contains("d dismiss"));
    assert!(!render_to_text(&mut idle_tracking, LARGE).contains("d dismiss"));
    assert!(!render_to_text(&mut idle, LARGE).contains("d dismiss"));
}

#[test]
fn footer_hides_dismiss_when_the_selected_session_is_not_unread() {
    let (mut app, _directory) = unread_tracking_app(vec![
        finished_turn("unread"),
        Session {
            attention: Attention::Working,
            ..named("working")
        },
    ]);
    press(&mut app, KeyCode::Char('j'));

    let screen = render_to_text(&mut app, LARGE);

    assert!(!screen.contains("d dismiss"), "{screen}");
}

#[test]
fn a_seen_file_problem_replaces_the_key_hints() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("seen.json");
    std::fs::write(&path, "{not json").expect("write file");
    let mut app = App::new(Vec::new()).track_unread(Some(path));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["unread tracking is off", "invalid seen file"]);
    assert!(!screen.contains("j/k move"), "{screen}");
}

#[test]
fn kill_confirmation_replaces_the_key_hints() {
    let mut app = app_with(vec![Session {
        pid: 4242,
        process_start_time: Some("Mon Dec  7 14:26:39 2026".into()),
        ..named("one")
    }]);
    press(&mut app, KeyCode::Char('x'));

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["kill one (pid 4242)? y/n"]);
    assert!(!screen.contains("j/k move"), "{screen}");
}

#[test]
fn a_watch_warning_replaces_the_key_hints() {
    let mut app = app_with(vec![named("one")]);
    app.report_watch_error(&anyhow::anyhow!("too many open files"));

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["file watcher: too many open files"]);
    assert!(!screen.contains("j/k move"), "{screen}");
}

#[test]
fn a_kill_confirmation_hides_a_watch_warning() {
    let mut app = app_with(vec![Session {
        pid: 4242,
        process_start_time: Some("Mon Dec  7 14:26:39 2026".into()),
        ..named("one")
    }]);
    app.report_watch_error(&anyhow::anyhow!("too many open files"));
    press(&mut app, KeyCode::Char('x'));

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["kill one (pid 4242)? y/n"]);
    assert!(!screen.contains("file watcher"), "{screen}");
}

#[test]
fn footer_shows_kill_for_a_live_session_in_browse_and_detail_view() {
    let mut app = app_with(vec![named("one")]);
    let browsing = key_hints(&mut app, MEDIUM);
    press(&mut app, KeyCode::Tab);

    let detail = key_hints(&mut app, SMALL);

    assert!(browsing.contains(&"x kill".to_owned()), "{browsing:?}");
    assert!(detail.contains(&"x kill".to_owned()), "{detail:?}");
}

#[test]
fn footer_hides_kill_for_ended_sessions() {
    let mut app = app_with(vec![Session {
        attention: Attention::Ended,
        ..named("one")
    }]);

    let hints = key_hints(&mut app, MEDIUM);

    assert!(!hints.contains(&"x kill".to_owned()), "{hints:?}");
}

#[test]
fn footer_hides_kill_for_the_earlier_subagents_row() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    let mut hints_per_row = Vec::new();
    for _ in 0..app.rows().len() {
        if matches!(app.selected_row(), Some(TableRow::EarlierSubagents(_))) {
            hints_per_row.push(key_hints(&mut app, LARGE));
        }
        press(&mut app, KeyCode::Char('j'));
    }

    assert!(!hints_per_row.is_empty());
    for hints in hints_per_row {
        assert!(!hints.contains(&"x kill".to_owned()), "{hints:?}");
    }
}

#[test]
fn footer_shows_next_waiting_only_when_a_session_needs_you() {
    let mut quiet = app_with(vec![named("one")]);
    let mut waiting = app_with(vec![Session {
        attention: Attention::NeedsAnswer,
        ..named("one")
    }]);

    assert!(!key_hints(&mut quiet, LARGE).contains(&"n/N waiting".to_owned()));
    assert!(key_hints(&mut waiting, LARGE).contains(&"n/N waiting".to_owned()));
}

fn permission_session() -> Session {
    demo_sessions()
        .into_iter()
        .find(|session| session.attention == Attention::NeedsPermission)
        .expect("the demo has a session waiting for permission")
}

fn demo_location_in_tmux(session: Session) -> Session {
    Session {
        location: Location::Tmux { pane: "%1".into() },
        ..session
    }
}

#[test]
fn footer_offers_allow_and_deny_only_when_prompt_answers_are_on() {
    let session = demo_location_in_tmux(permission_session());
    let mut enabled = app_with(vec![session.clone()]).allow_answering_prompts();
    let mut disabled = app_with(vec![session]);

    assert!(render_to_text(&mut enabled, LARGE).contains("a allow  D deny"));
    assert!(!render_to_text(&mut disabled, LARGE).contains("a allow"));
}

#[test]
fn footer_keeps_the_answer_hints_beside_the_request_summary_when_the_panel_is_hidden() {
    let session = demo_location_in_tmux(permission_session());
    let mut app = app_with(vec![session])
        .allow_answering_prompts()
        .with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Detail]));

    let screen = render_to_text(&mut app, LARGE);

    assert!(screen.contains("a allow  D deny  waiting:"), "{screen}");
}

#[test]
fn footer_explains_an_unsupported_terminal_instead_of_offering_the_keys() {
    let session = Session {
        location: Location::ITerm {
            tty: "/dev/ttys001".into(),
        },
        ..permission_session()
    };
    let mut app = app_with(vec![session]).allow_answering_prompts();

    let screen = render_to_text(&mut app, LARGE);

    assert!(
        screen.contains("can't answer prompts in this terminal"),
        "{screen}"
    );
    assert!(!screen.contains("a allow"));
}

#[test]
fn footer_omits_keys_that_only_live_in_the_help_popup() {
    let mut app = app_with(vec![named("one")]);

    let screen = render_to_text(&mut app, LARGE);

    for hint in ["v view", "s/S sort", "j/k move", "q quit"] {
        assert!(!screen.contains(hint), "{hint:?} in\n{screen}");
    }
}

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
fn session_with_problems_is_marked_and_explained() {
    let mut app = app_with(vec![Session {
        problems: vec!["reading transcript: permission denied".into()],
        ..named("one")
    }]);

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &["! one", "error   reading transcript: permission denied"],
    );
}

#[test]
fn small_dashboard_keeps_the_table_and_detail_pane_and_drops_the_overview() {
    let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(
        &screen,
        &[
            "ᵛᵥᵛ flock · 6 sessions · 2 need you · ≈$15.95+ · view: flat · sort: attention ▲",
            "STATE▲",
            "CMP%",
            "Fix login form validation",
            "permission",
            "82%",
            "12.3",
            "compacted 2×",
            "chat (9)",
            "⚙ Bash npm test",
        ],
    );
    for dropped in [" usage ", "CTX%", "TOKENS", "BRANCH", "HOST"] {
        assert!(!screen.contains(dropped), "{dropped:?} in\n{screen}");
    }
}

#[test]
fn medium_dashboard_adds_the_overview_band_and_every_column() {
    let mut app = app_with(demo_sessions_without_requests());

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &[
            "╭ ¹usage ",
            "╭ ²context ",
            "╭ sessions ",
            "tok/min",
            "total 14M",
            "input",
            "cache rd",
            "BRANCH",
            "HOST",
            "feat/retry",
            "93%",
        ],
    );
}

#[test]
fn large_dashboard_lists_every_session_in_the_context_panel() {
    let mut app = app_with(demo_sessions_without_requests());

    let screen = render_to_text(&mut app, LARGE);

    let scratch_lines = screen
        .lines()
        .filter(|line| line.contains("scratch"))
        .count();
    assert_eq!(scratch_lines, 2, "{screen}");
    assert!(!screen.contains("more"), "{screen}");
    assert_shows(&screen, &["A I added an email validator"]);
}

#[test]
fn context_percentages_are_coloured_by_how_full_the_window_is() {
    let mut app = app_with(demo_sessions_without_requests());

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
fn an_estimated_compaction_window_is_marked_with_a_tilde() {
    let mut app = app_with(demo_sessions_without_requests());
    select_row_containing(&mut app, MEDIUM, "Dashboard");

    let screen = render_to_text(&mut app, MEDIUM);

    let row = line_containing(&screen, "▾ Dashboard");
    assert!(row.contains("~40%   16%"), "{row}");
    assert_shows(&screen, &["40%  160k/~400k", "16%  160k/1.0M"]);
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
fn detail_view_shows_the_whole_chat_tail_wrapped_and_labelled() {
    let mut app = app_with(demo_sessions_without_requests());
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, Size::new(140, 44));

    assert_shows(
        &screen,
        &[
            "Fix login form validation · webapp-d0",
            "chat (9)",
            "U The login form accepts empty passwords",
            "⚙ Read src/components/LoginForm.tsx",
            "A I added an email validator next to the password check.",
            "  The error now renders under the field instead of in a toast.",
            "⚙ Bash npm test",
            "state   permission",
            "started 1h ago",
            "session 0c1d-webapp",
        ],
    );
    assert!(!screen.contains("╭ sessions "), "{screen}");
}

#[test]
fn detail_view_scrolls_to_the_end_of_a_long_answer() {
    let long_answer = (1..=60)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut app = app_with(vec![Session {
        recent_chat: chat(&[(ChatRole::Assistant, &long_answer)]),
        ..named("long")
    }]);
    press(&mut app, KeyCode::Char('i'));
    let top = render_to_text(&mut app, SMALL);

    press(&mut app, KeyCode::Char('G'));
    let bottom = render_to_text(&mut app, SMALL);

    assert!(!top.contains("line 60"), "{top}");
    assert_shows(&bottom, &["  line 60", "55-74/74"]);
    assert!(!bottom.contains("chat (1)"), "{bottom}");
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

const CAPTURE: Size = Size::new(144, 45);

fn app_in_view(view: ViewMode, sessions: Vec<Session>) -> App {
    let mut app = App::new(vec![Box::new(FixedProvider(sessions))]).with_view(view);
    app.refresh();
    app
}

fn lines_containing<'a>(screen: &'a str, needle: &str) -> Vec<&'a str> {
    screen
        .lines()
        .filter(|line| line.contains(needle))
        .collect()
}

/// The line right below the first one containing `needle`.
fn line_after<'a>(screen: &'a str, needle: &str) -> &'a str {
    let mut lines = screen.lines().skip_while(|line| !line.contains(needle));
    lines.next();
    lines
        .next()
        .unwrap_or_else(|| panic!("nothing after {needle:?} in\n{screen}"))
}

fn select_row_containing(app: &mut App, size: Size, needle: &str) {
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

fn table_body_top(screen: &str) -> usize {
    screen
        .lines()
        .position(|line| line.contains("STATE"))
        .expect("table header")
        + 1
}

#[test]
fn header_starts_with_the_mark_in_the_accent_colour() {
    let mut app = app_with(vec![named("one")]);

    let terminal = render_to_terminal(&mut app, SMALL);
    let screen = screen_text(&terminal);

    assert!(screen.starts_with("ᵛᵥᵛ flock · 1 session"), "{screen}");
    let flock = position_in_row(&screen, "ᵛᵥᵛ", "flock");
    assert_eq!(flock.x, 4, "each bird is one column wide");
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(0, 0)].fg, Color::Cyan);
    assert_eq!(buffer[(2, 0)].fg, Color::Cyan);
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
fn header_names_the_current_view_and_v_cycles_it() {
    let mut app = app_with(vec![named("one")]);
    let mut headers = Vec::new();

    for _ in 0..4 {
        let screen = render_to_text(&mut app, SMALL);
        headers.push(screen.lines().next().unwrap_or_default().to_owned());
        press(&mut app, KeyCode::Char('v'));
    }

    for (header, view) in headers.iter().zip(["tree", "project", "host", "flat"]) {
        assert!(header.contains(&format!("view: {view}")), "{header}");
    }
}

#[test]
fn tree_view_unfolds_running_subagents_and_folds_the_rest() {
    for size in [SMALL, CAPTURE] {
        let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());

        let screen = render_to_text(&mut app, size);

        assert_shows(
            &screen,
            &[
                "▾ Fix login form",
                "├─ ● test-runner",
                "├─ ● Explore Find every form",
                "└─ +22 earlier",
                "├─ ● code-reviewer",
                "└─ ✓ Plan Design",
                "   ├─ ✓ Explore Map",
            ],
        );
        assert!(
            line_after(&screen, "+22 earlier").contains("question"),
            "{screen}"
        );
    }
}

#[test]
fn a_folded_session_summarises_its_subagents() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, CAPTURE);

    assert_shows(&screen, &["▸ Backfill partitions", "4 subagents"]);
    press(&mut app, KeyCode::Char('-'));
    let folded = render_to_text(&mut app, LARGE);
    assert_shows(&folded, &["▸ Fix login form", "27 subagents · 2 running"]);
    assert!(!folded.contains("├─"), "{folded}");
}

#[test]
fn long_subagent_descriptions_are_cut_not_wrapped() {
    let mut sessions = demo_sessions_without_requests();
    sessions[0].subagents[25].description = Some("word ".repeat(80));

    for size in [SMALL, CAPTURE] {
        let mut app = app_in_view(ViewMode::Tree, sessions.clone());

        let screen = render_to_text(&mut app, size);

        let row = line_containing(&screen, "● Explore word word");
        assert!(row.ends_with('│'), "{row}");
        assert!(
            line_after(&screen, "● Explore word").contains("general-purpose"),
            "{screen}"
        );
    }
}

#[test]
fn subagent_rows_show_tokens_cost_and_age_in_their_columns() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, CAPTURE);

    let row = line_containing(&screen, "● Explore Find every form");
    assert!(row.contains(" 42k  0.04   1m"), "{row}");
}

#[test]
fn a_pinned_session_shows_the_pin_marker_and_its_nickname() {
    let mut app = app_with(vec![named("flock"), named("abtop")]);
    press(&mut app, KeyCode::Char('p'));
    press(&mut app, KeyCode::Char('r'));
    for typed in "mine".chars() {
        press(&mut app, KeyCode::Char(typed));
    }
    press(&mut app, KeyCode::Enter);

    let screen = render_to_text(&mut app, SMALL);

    let pinned_lines = lines_containing(&screen, "★");
    assert_eq!(pinned_lines.len(), 1, "{screen}");
    assert!(pinned_lines[0].contains("mine"), "{screen}");
}

#[test]
fn a_pinned_group_shows_the_pin_marker() {
    let mut app = app_in_view(ViewMode::Host, demo_sessions_without_requests());
    press(&mut app, KeyCode::Char('p'));

    let screen = render_to_text(&mut app, SMALL);

    assert_eq!(lines_containing(&screen, "▾ ★ ").len(), 1, "{screen}");
}

#[test]
fn the_nickname_input_replaces_the_search_bar_with_its_own_hints() {
    let mut app = app_with(vec![named("flock")]);
    press(&mut app, KeyCode::Char('r'));

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["nickname: ", "enter save"]);
}

#[test]
fn project_view_groups_sessions_under_their_repository() {
    for size in [SMALL, CAPTURE] {
        let mut app = app_in_view(ViewMode::Project, demo_sessions_without_requests());

        let screen = render_to_text(&mut app, size);

        assert_shows(
            &screen,
            &[
                "▾ webapp  1 session · ≈$12.34 · 1 need",
                "▾ pipeline  1 session",
            ],
        );
        assert!(
            line_after(&screen, "▾ webapp").contains("Fix login form"),
            "{screen}"
        );
        assert!(!screen.contains("├─"), "{screen}");
    }
}

#[test]
fn host_view_groups_sessions_by_where_they_run() {
    for size in [SMALL, CAPTURE] {
        let mut app = app_in_view(ViewMode::Host, demo_sessions_without_requests());

        let screen = render_to_text(&mut app, size);

        assert_shows(
            &screen,
            &["▾ Rex  1 session", "▾ iTerm", "▾ tmux", "▾ Unknown"],
        );
    }
}

#[test]
fn flat_view_shows_one_row_per_session_without_markers() {
    for size in [SMALL, CAPTURE] {
        let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

        let screen = render_to_text(&mut app, size);

        assert!(!screen.contains('▾') && !screen.contains("├─"), "{screen}");
        assert_shows(&screen, &["permission  Fix login form"]);
    }
}

#[test]
fn a_folded_group_hides_its_sessions() {
    let mut app = app_in_view(ViewMode::Project, demo_sessions_without_requests());

    press(&mut app, KeyCode::Char(' '));
    let screen = render_to_text(&mut app, CAPTURE);

    assert_shows(&screen, &["▸ webapp  1 session"]);
    assert!(
        line_after(&screen, "▸ webapp").contains("▾ connector"),
        "{screen}"
    );
}

#[test]
fn search_in_project_view_keeps_the_group_header_of_a_match() {
    let mut app = app_in_view(ViewMode::Project, demo_sessions_without_requests());
    search_for(&mut app, "snowflake");

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(&screen, &["▾ connector", "Snowflake conne"]);
    assert!(!screen.contains("▾ webapp"), "{screen}");
}

#[test]
fn search_reveals_matching_subagents_under_their_session() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    search_for(&mut app, "toasts");

    let screen = render_to_text(&mut app, CAPTURE);

    assert_shows(
        &screen,
        &[
            "▾ Fix login form",
            "✓ Explore List components that show toasts",
        ],
    );
    assert!(!screen.contains("test-runner"), "{screen}");
}

#[test]
fn chat_log_sits_beside_the_stats_on_a_wide_terminal() {
    let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, CAPTURE);

    let first_detail_line = line_containing(&screen, "Waiting for approval");
    assert!(first_detail_line.contains("chat (9)"), "{screen}");
    let newest = line_containing(&screen, "⚙ Bash npm test");
    assert!(newest.contains("│"), "{newest}");
    assert_shows(
        &screen,
        &[
            "U The login form accepts empty passwords",
            "A The password check only runs on blur, so submitting skips it.",
        ],
    );
}

#[test]
fn chat_log_is_stacked_below_the_stats_on_a_narrow_terminal() {
    let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, SMALL);

    let lines: Vec<&str> = screen.lines().collect();
    let last_stat_row = lines
        .iter()
        .position(|line| line.contains("context ■"))
        .expect("context line");
    assert!(lines[last_stat_row + 1].contains("chat (9)"), "{screen}");
    assert!(
        lines[lines.len() - 3].contains("⚙ Bash npm test"),
        "{screen}"
    );
}

#[test]
fn chat_lines_are_cut_with_an_ellipsis_never_wrapped() {
    let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, CAPTURE);

    let row = line_containing(&screen, "A The password check only runs");
    assert!(row.contains('…'), "{row}");
    assert!(
        line_after(&screen, "A The password check").contains("⚙ Edit"),
        "{screen}"
    );
}

#[test]
fn a_selected_subagent_fills_the_detail_pane() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_containing(&mut app, CAPTURE, "test-runner");

    let screen = render_to_text(&mut app, CAPTURE);

    assert_shows(
        &screen,
        &[
            "test-runner · Fix login form validation",
            "type    test-runner",
            "task    Run the auth test suite and report failures",
            "model   claude-sonnet-4-5",
            "state   running",
            "tokens  8.0k",
            "cost    ≈$0.02",
            "started 2m ago  last active 1m ago",
        ],
    );
}

#[test]
fn a_selected_group_of_several_sessions_lists_its_members() {
    let mut sessions = demo_sessions_without_requests();
    sessions.push(Session {
        attention: Attention::Idle,
        attention_source: AttentionSource::Reported,
        location: Location::Rex {
            block_id: "block:0b77".into(),
        },
        ..named("docs-writer")
    });
    let mut app = app_in_view(ViewMode::Host, sessions);

    let screen = render_to_text(&mut app, CAPTURE);

    assert_shows(
        &screen,
        &[
            "▾ Rex  2 sessions",
            "╭ ³Rex ",
            "permission ≈$12.3   Fix login form validation",
            "idle       ≈$-      docs-writer",
        ],
    );
}

#[test]
fn every_view_renders_on_tiny_terminals() {
    for view in ViewMode::ALL {
        for (width, height) in [(1, 1), (10, 5), (20, 8), (40, 12)] {
            let mut app = app_in_view(view, demo_sessions_without_requests());
            render_to_text(&mut app, Size::new(width, height));
            press(&mut app, KeyCode::Char('G'));
            render_to_text(&mut app, Size::new(width, height));
        }
    }
}

fn running_subagent(description: &str, model: &str) -> Subagent {
    Subagent {
        agent_id: description.into(),
        agent_type: "Explore".into(),
        description: Some(description.into()),
        model: Some(model.into()),
        is_running: true,
        ..Subagent::default()
    }
}

fn opus_session_with_subagents(subagents: Vec<Subagent>) -> Session {
    Session {
        model: Some("claude-opus-4-5-20251101".into()),
        subagents,
        ..named("parent")
    }
}

#[test]
fn the_model_column_shows_family_and_version_in_a_subdued_colour() {
    let mut app = app_with(vec![opus_session_with_subagents(Vec::new())]);

    let terminal = render_to_terminal(&mut app, MEDIUM);
    let screen = screen_text(&terminal);

    let model = position_in_row(&screen, "parent", "opus 4.5");
    let cell = &terminal.backend().buffer()[(model.x, model.y)];
    assert_eq!(cell.fg, Color::Magenta);
    assert!(cell.modifier.contains(Modifier::DIM));
    assert!(
        line_containing(&screen, "STATE").contains("MODEL"),
        "{screen}"
    );
}

#[test]
fn a_subagent_on_its_sessions_model_shows_a_ditto_mark_and_another_model_in_full() {
    let long_task = "word ".repeat(30);
    let mut app = app_in_view(
        ViewMode::Tree,
        vec![opus_session_with_subagents(vec![
            running_subagent(&format!("same {long_task}"), "claude-opus-4-5"),
            running_subagent(&format!("other {long_task}"), "claude-haiku-4-5"),
        ])],
    );

    let screen = render_to_text(&mut app, MEDIUM);

    assert!(
        line_containing(&screen, "Explore same").contains(" ″ "),
        "{screen}"
    );
    assert!(
        line_containing(&screen, "Explore other").contains(" haiku 4.5 "),
        "{screen}"
    );
}

#[test]
fn a_folded_sonnet_session_keeps_its_count_of_subagents_on_another_model() {
    let mut app = app_in_view(
        ViewMode::Tree,
        vec![Session {
            model: Some("claude-sonnet-4-5".into()),
            ..opus_session_with_subagents(vec![
                running_subagent("first", "claude-haiku-4-5"),
                running_subagent("second", "claude-haiku-4-5"),
            ])
        }],
    );
    press(&mut app, KeyCode::Char('-'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert!(
        line_containing(&screen, "▸ parent").contains("sonnet 4.5 +2"),
        "{screen}"
    );
}

#[test]
fn a_folded_session_counts_subagents_on_another_model() {
    let mut app = app_in_view(
        ViewMode::Tree,
        vec![opus_session_with_subagents(vec![
            running_subagent("same", "claude-opus-4-5"),
            running_subagent("haiku", "claude-haiku-4-5"),
            running_subagent("sonnet", "claude-sonnet-4-5"),
        ])],
    );
    press(&mut app, KeyCode::Char('-'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert!(
        line_containing(&screen, "▸ parent").contains("opus 4.5 +2"),
        "{screen}"
    );
}

#[test]
fn a_shown_repository_column_names_the_main_repository_of_a_worktree() {
    let parent = tempfile::tempdir().expect("temp dir");
    let worktree_git_dir = parent.path().join("webapp/.git/worktrees/feature");
    std::fs::create_dir_all(&worktree_git_dir).expect("worktree git dir");
    std::fs::write(worktree_git_dir.join("commondir"), "../..").expect("commondir");
    let worktree = parent.path().join("webapp-feature");
    std::fs::create_dir_all(&worktree).expect("worktree dir");
    std::fs::write(
        worktree.join(".git"),
        format!("gitdir: {}", worktree_git_dir.display()),
    )
    .expect("git file");
    let session = Session {
        cwd: worktree,
        ..named("feature-work")
    };
    let mut app = App::new(vec![Box::new(FixedProvider(vec![session]))])
        .with_enabled_columns(EnabledColumns::with_changes(&[Column::Repository], &[]));
    app.refresh();

    let terminal = render_to_terminal(&mut app, MEDIUM);
    let screen = screen_text(&terminal);

    assert!(
        line_containing(&screen, "STATE").contains("REPO"),
        "{screen}"
    );
    let marker = position_in_row(&screen, "feature-work", "webapp [WT]");
    let worktree_flag = &terminal.backend().buffer()[(marker.x + 7, marker.y)];
    assert!(worktree_flag.modifier.contains(Modifier::DIM));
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

fn row_containing<'a>(screen: &'a str, needle: &str) -> Option<&'a str> {
    screen.lines().find(|line| line.contains(needle))
}

#[test]
fn every_toggleable_panel_title_leads_with_its_number() {
    let mut app = app_with(demo_sessions_without_requests());

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["╭ ¹usage ", "╭ ²context ", "╭ ³"]);
}

#[test]
fn panel_number_is_highlighted_apart_from_the_title() {
    let mut app = app_with(demo_sessions_without_requests());

    let terminal = render_to_terminal(&mut app, LARGE);

    let screen = screen_text(&terminal);
    let usage_digit = position_in_row(&screen, "usage", "¹usage");
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(usage_digit.x, usage_digit.y)].fg, Color::Yellow);
    assert_ne!(buffer[(usage_digit.x + 1, usage_digit.y)].fg, Color::Yellow);
    let digit_cell = &buffer[(usage_digit.x, usage_digit.y)];
    let name_cell = &buffer[(usage_digit.x + 1, usage_digit.y)];
    assert!(!digit_cell.modifier.contains(Modifier::BOLD));
    assert!(name_cell.modifier.contains(Modifier::BOLD));
}

#[test]
fn the_session_table_title_has_no_number() {
    let mut app = app_with(vec![named("one")]);

    let screen = render_to_text(&mut app, LARGE);

    let table_title = row_containing(&screen, " sessions ").expect("table title");
    assert!(!table_title.contains(char::is_numeric), "{table_title}");
}

#[test]
fn pressing_a_number_hides_and_shows_its_panel() {
    let mut app = app_with(demo_sessions_without_requests());

    press(&mut app, KeyCode::Char('1'));
    let without_usage = render_to_text(&mut app, LARGE);
    press(&mut app, KeyCode::Char('1'));
    let with_usage = render_to_text(&mut app, LARGE);

    assert!(!without_usage.contains("╭ ¹usage"), "{without_usage}");
    assert!(with_usage.contains("╭ ¹usage"), "{with_usage}");
}

#[test]
fn hiding_the_usage_panel_gives_the_context_panel_the_full_width() {
    let mut app = app_with(demo_sessions_without_requests());
    let both = render_to_text(&mut app, LARGE);
    press(&mut app, KeyCode::Char('1'));

    let context_only = render_to_text(&mut app, LARGE);

    let title_column = |screen: &str| {
        row_containing(screen, "context ·")
            .and_then(|line| line.find("context ·"))
            .expect("context title")
    };
    assert!(
        title_column(&context_only) < title_column(&both),
        "{context_only}"
    );
    assert!(!context_only.contains("╭ ¹usage"), "{context_only}");
}

#[test]
fn hiding_the_detail_panel_leaves_the_table_the_freed_rows() {
    let mut app = app_with(demo_sessions_without_requests());
    let table_rows = |screen: &str| screen.lines().filter(|line| line.contains('│')).count();
    let before = table_rows(&render_to_text(&mut app, MEDIUM));

    press(&mut app, KeyCode::Char('3'));
    let after = render_to_text(&mut app, MEDIUM);

    assert!(!after.contains("╭ ³"), "{after}");
    assert!(table_rows(&after) >= before, "{after}");
}

#[test]
fn hiding_every_panel_leaves_only_the_session_table() {
    let mut app = app_with(demo_sessions_without_requests());
    for digit in ['1', '2', '3'] {
        press(&mut app, KeyCode::Char(digit));
    }

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(&screen, &[" sessions "]);
    for hidden in ["╭ ¹usage", "╭ ²context", "╭ ³", "tok/min"] {
        assert!(!screen.contains(hidden), "{hidden:?} in\n{screen}");
    }
}

#[test]
fn footer_does_not_list_the_panel_number_keys() {
    let mut app = app_with(vec![named("one")]);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["enter jump", "? help"]);
    assert!(!screen.contains("3 detail"), "{screen}");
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

fn header_line(app: &mut App, size: Size) -> String {
    let screen = render_to_text(app, size);
    screen
        .lines()
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_owned()
}

fn app_with_observed_cost(tracking_started_days_ago: i64, cost_usd: f64, size: Size) -> String {
    let today = Day::today();
    let ledger = CostLedger::in_memory(
        today.days_before(tracking_started_days_ago),
        &[(today, cost_usd)],
    );
    let mut app = App::new(Vec::new()).with_cost_ledger(ledger);
    header_line(&mut app, size)
}

#[test]
fn header_shows_the_observed_cost_and_start_at_the_right_edge() {
    let header = app_with_observed_cost(3, 12.5, LARGE);

    let expected_start = Day::today().days_before(3).short_label();
    assert!(
        header.ends_with(&format!("30d ≈$12.50 · since {expected_start}")),
        "{header}"
    );
    assert_eq!(header.chars().count(), usize::from(LARGE.width));
}

#[test]
fn header_omits_since_once_tracking_is_older_than_the_window() {
    let header = app_with_observed_cost(30, 12.5, LARGE);

    assert!(header.ends_with("30d ≈$12.50"), "{header}");
}

#[test]
fn header_drops_the_observed_cost_when_it_does_not_fit() {
    let header = app_with_observed_cost(3, 12.5, Size::new(50, 10));

    assert!(!header.contains("30d"), "{header}");
    assert!(header.contains("flock"), "{header}");
}

#[test]
fn header_hides_the_observed_cost_when_cost_tracking_is_off() {
    let mut app = App::new(Vec::new());

    assert!(!header_line(&mut app, LARGE).contains("30d"));
}

#[test]
fn a_session_cost_increase_is_recorded_and_survives_a_restart() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("observed_cost.json");
    let session_at = |cost_usd| Session {
        estimated_cost_usd: Some(cost_usd),
        ..named("a")
    };
    let mut first_run = App::new(vec![Box::new(FixedProvider(vec![session_at(1.0)]))])
        .track_cost(Some(path.clone()));
    first_run.refresh();
    let mut restarted =
        App::new(vec![Box::new(FixedProvider(vec![session_at(1.75)]))]).track_cost(Some(path));
    restarted.refresh();

    let header = header_line(&mut restarted, LARGE);

    assert!(header.contains("30d ≈$0.75"), "{header}");
}

#[test]
fn a_corrupt_cost_file_is_reported_in_the_footer_and_turns_the_figure_off() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("observed_cost.json");
    std::fs::write(&path, "{not json").expect("write file");
    let mut app = App::new(Vec::new()).track_cost(Some(path));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        &screen,
        &["observed cost is off", "invalid observed cost file"],
    );
    assert!(!screen.contains("30d"), "{screen}");
}

#[cfg(unix)]
#[test]
fn a_cost_file_that_cannot_be_written_is_reported_in_the_footer() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().expect("temp dir");
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o555))
        .expect("set mode");
    let session = Session {
        estimated_cost_usd: Some(1.0),
        ..named("a")
    };
    let mut app = App::new(vec![Box::new(FixedProvider(vec![session]))])
        .track_cost(Some(directory.path().join("observed_cost.json")));

    app.refresh();
    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["observed cost not saved"]);
}

#[test]
fn detail_panel_leads_with_the_request_a_session_waits_on() {
    let mut app = app_with(demo_sessions());

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &[
            "Waiting for approval · 2m",
            "Bash · main thread",
            "npm test -- --coverage src/components/LoginForm",
        ],
    );
}

#[test]
fn footer_summarises_the_request_when_the_detail_panel_is_hidden() {
    let mut app = app_with(demo_sessions());
    press(&mut app, KeyCode::Char('3'));

    let screen = render_to_text(&mut app, MEDIUM);

    assert_shows(
        &screen,
        &["waiting: Bash npm test -- --coverage src/components/LoginForm"],
    );
    assert!(!screen.contains("Waiting for approval"), "{screen}");
}

#[test]
fn copy_menu_lists_every_target_and_dims_the_ones_without_data() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('y'));

    let terminal = render_to_terminal(&mut app, MEDIUM);
    let screen = screen_text(&terminal);

    assert_shows(
        &screen,
        &[
            "p  copy path",
            "b  copy branch",
            "u  copy PR URL",
            "c  copy cd command",
        ],
    );
    let branch_position = position_in_row(&screen, "copy branch", "copy branch");
    let cell = &terminal.backend().buffer()[(branch_position.x, branch_position.y)];
    assert!(cell.modifier.contains(ratatui::style::Modifier::DIM));
}

#[test]
fn footer_offers_open_and_copy_for_a_live_session() {
    let mut app = app_with(vec![named("one")]).with_open_command(Some(
        OpenCommandTemplate::parse("goland {dir}").expect("valid template"),
    ));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["o open", "y copy"]);
    assert!(!screen.contains("O PR"), "{screen}");
}

fn key_hints(app: &mut App, size: Size) -> Vec<String> {
    let screen = render_to_text(app, size);
    footer_line(&screen)
        .split("  ")
        .map(str::to_owned)
        .collect()
}

fn footer_line(screen: &str) -> &str {
    screen.lines().last().expect("a footer line").trim_end()
}

fn select_row_matching(app: &mut App, is_wanted: impl Fn(&TableRow) -> bool) {
    for _ in 0..app.rows().len() {
        if app.selected_row().is_some_and(&is_wanted) {
            return;
        }
        press(app, KeyCode::Char('j'));
    }
    panic!("no row matches");
}

fn session_with_everything() -> Session {
    Session {
        pr_url: Some("https://github.com/acme/app/pull/1".into()),
        ..named("one")
    }
}

#[test]
fn footer_lists_the_selected_session_keys_before_the_global_ones() {
    let mut app = app_with(vec![session_with_everything()]).with_open_command(Some(
        OpenCommandTemplate::parse("goland {dir}").expect("valid template"),
    ));

    let screen = render_to_text(&mut app, Size::new(120, 40));

    assert!(
        footer_line(&screen).starts_with(
            "enter jump  tab detail  p pin  r rename  o open  y copy  O PR  x kill  ? help  / search"
        ),
        "{screen}"
    );
}

#[test]
fn footer_offers_fold_on_a_session_only_when_it_has_subagents() {
    let mut with_subagents = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(
        &mut with_subagents,
        |row| matches!(row, TableRow::Session(session_row) if session_row.fold != crate::app::Fold::Leaf),
    );
    let mut without = app_with(vec![named("one")]);

    assert!(
        footer_line(&render_to_text(&mut with_subagents, LARGE)).contains("enter jump  space fold")
    );
    assert!(!footer_line(&render_to_text(&mut without, LARGE)).contains("space fold"));
}

#[test]
fn footer_says_x_kills_the_whole_session_on_a_subagent_row() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(&mut app, |row| matches!(row, TableRow::Subagent(_)));
    let mut session_app = app_with(vec![named("one")]);

    assert!(footer_line(&render_to_text(&mut app, LARGE)).contains("x kill session"));
    assert!(!footer_line(&render_to_text(&mut session_app, LARGE)).contains("x kill session"));
}

#[test]
fn kill_prompt_on_a_subagent_row_names_the_subagent() {
    let mut app = app_in_view(
        ViewMode::Tree,
        vec![Session {
            pid: 4242,
            process_start_time: Some("Mon Dec  7 14:26:39 2026".into()),
            subagents: vec![Subagent {
                agent_id: "a1".into(),
                agent_type: "Explore".into(),
                is_running: true,
                ..Subagent::default()
            }],
            ..named("one")
        }],
    );
    select_row_matching(&mut app, |row| matches!(row, TableRow::Subagent(_)));
    press(&mut app, KeyCode::Char('x'));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        &screen,
        &["kill one (pid 4242), which runs subagent Explore? y/n"],
    );
}

#[test]
fn o_without_an_open_command_explains_how_to_set_it_up_on_one_line() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('o'));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        footer_line(&screen),
        &["o needs [actions] open_command in config.toml, e.g. open_command = \"goland {dir}\""],
    );
}

#[test]
fn footer_clips_at_the_end_on_a_narrow_terminal() {
    let mut app = app_with(vec![session_with_everything()]).with_open_command(Some(
        OpenCommandTemplate::parse("goland {dir}").expect("valid template"),
    ));

    let screen = render_to_text(&mut app, SMALL);

    let footer = footer_line(&screen);
    assert!(
        footer.starts_with("enter jump  tab detail  p pin  r rename  o open"),
        "{footer}"
    );
    assert!(footer.chars().count() <= 80, "{footer}");
    assert!(footer.contains("? help"), "{footer}");
    assert!(!footer.contains("/ search"), "{footer}");
}

#[test]
fn footer_leads_with_allow_and_deny_for_a_waiting_session() {
    let session = demo_location_in_tmux(permission_session());
    let mut app = app_with(vec![session]).allow_answering_prompts();

    let screen = render_to_text(&mut app, LARGE);

    assert!(
        footer_line(&screen).starts_with("a allow  D deny  enter jump"),
        "{screen}"
    );
}

#[test]
fn footer_offers_pin_only_for_a_top_level_row() {
    let mut flat = app_in_view(ViewMode::Flat, vec![named("one")]);
    let mut grouped = app_in_view(ViewMode::Project, vec![named("one")]);
    select_row_matching(&mut grouped, |row| matches!(row, TableRow::Session(_)));

    assert!(footer_line(&render_to_text(&mut flat, LARGE)).contains("p pin"));
    assert!(!footer_line(&render_to_text(&mut grouped, LARGE)).contains("p pin"));
}

#[test]
fn footer_for_a_group_row_offers_fold_and_pin_but_not_rename() {
    let mut app = app_in_view(ViewMode::Project, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, LARGE);

    let footer = footer_line(&screen);
    assert_shows(footer, &["space fold", "p pin"]);
    assert!(!footer.contains("r rename"), "{footer}");
}

#[test]
fn footer_for_a_subagent_row_offers_the_session_keys_but_not_pin_or_rename() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(&mut app, |row| matches!(row, TableRow::Subagent(_)));

    let screen = render_to_text(&mut app, LARGE);

    let footer = footer_line(&screen);
    assert_shows(
        footer,
        &["enter jump", "space fold", "tab detail", "y copy"],
    );
    assert!(!footer.contains("p pin"), "{footer}");
    assert!(!footer.contains("r rename"), "{footer}");
}

#[test]
fn footer_for_the_earlier_subagents_row_offers_to_show_all() {
    let mut app = app_in_view(ViewMode::Tree, demo_sessions_without_requests());
    select_row_matching(&mut app, |row| matches!(row, TableRow::EarlierSubagents(_)));

    let screen = render_to_text(&mut app, LARGE);

    let footer = footer_line(&screen);
    assert!(footer.starts_with("enter show all"), "{footer}");
    assert!(!footer.contains("enter jump"), "{footer}");
    assert!(!footer.contains("x kill"), "{footer}");
}

#[test]
fn footer_for_the_detail_view_lists_the_session_actions() {
    let mut app = app_with(vec![session_with_everything()]);
    press(&mut app, KeyCode::Tab);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        footer_line(&screen),
        &[
            "enter jump",
            "esc back",
            "j/k scroll",
            "y copy",
            "O PR",
            "x kill",
            "? help",
        ],
    );
}

#[test]
fn footer_offers_the_pull_request_only_when_the_session_has_one() {
    let mut app = app_with(vec![Session {
        pr_url: Some("https://github.com/acme/app/pull/1".into()),
        ..named("one")
    }]);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["O PR"]);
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
