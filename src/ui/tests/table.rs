use ratatui::layout::Position;
use ratatui::style::Modifier;

use super::super::*;
use super::support::*;
use crate::app::{App, Column, EnabledColumns, ViewMode};
use crate::demo::chat;
use crate::model::{
    Attention, AttentionSource, ChatRole, EpochMillis, Location, Session, SessionProcess,
    TokenUsage,
};
use crate::provider::FixedProvider;

#[test]
fn dashboard_fits_table_and_detail_pane_in_80_by_24() {
    let sessions = vec![
        Session {
            process: Some(SessionProcess {
                pid: 41001,
                start_time: "Mon Dec  7 14:26:39 2026".into(),
            }),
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
            "model   - · Claude Code · cli 2.1.337 · pid 41001",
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

    assert_shows(&screen, &["lek", "no agents in the air", "/ search"]);
}

#[test]
fn search_bar_shows_the_query_match_count_and_cursor() {
    let mut app = app_with(vec![named("lek"), named("abtop")]);
    search_for(&mut app, "le");

    let mut terminal = render_to_terminal(&mut app, SMALL);
    let screen = screen_text(&terminal);

    let bar = position_in_row(&screen, "/le", "/le");
    assert!(screen.contains("1/2"), "{screen}");
    assert!(!screen.contains("abtop"), "{screen}");
    assert_eq!(
        terminal.get_cursor_position().expect("cursor"),
        Position::new(3, bar.y)
    );
}

#[test]
fn matched_name_chars_are_highlighted() {
    let mut app = app_with(vec![named("my-lek")]);
    search_for(&mut app, "lek");

    let terminal = render_to_terminal(&mut app, SMALL);
    let screen = screen_text(&terminal);

    let name = position_in_row(&screen, "working?", "my-lek");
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
        cwd: home.join("git/rmennes/lek"),
        ..named("one")
    }]);
    let unfiltered = render_to_text(&mut app, SMALL);
    search_for(&mut app, "rmennes");

    let filtered = render_to_text(&mut app, SMALL);

    assert!(unfiltered.contains("~/g/r/lek"), "{unfiltered}");
    assert!(filtered.contains("…mennes/lek"), "{filtered}");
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
fn small_dashboard_keeps_the_table_and_detail_pane_and_drops_the_overview() {
    let mut app = app_in_view(ViewMode::Flat, demo_sessions_without_requests());

    let screen = render_to_text(&mut app, SMALL);

    assert_shows(
        &screen,
        &[
            "ᵛᵥᵛ lek · 6 sessions · 2 need you · ≈$15.95+ · view: flat · sort: attention ▲",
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
fn a_table_with_every_session_hidden_says_why() {
    let stale = Session {
        session_id: "stale".into(),
        attention: Attention::Idle,
        status_updated_at: Some(EpochMillis(1_000)),
        ..Session::default()
    };
    let mut app = App::new(vec![Box::new(FixedProvider(vec![stale]))]);
    app.refresh();
    app.apply_config(&crate::config::Config {
        hide_idle_after_mins: 30,
        ..Default::default()
    });

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["1 idle hidden", "idle too long to show"]);
}

#[test]
fn an_enabled_cache_column_shows_the_cache_hit_percentage() {
    let session = Session {
        session_id: "cached".into(),
        name: "cached".into(),
        tokens: TokenUsage {
            input: 5,
            output: 100,
            cache_read: 87,
            cache_write: 8,
        },
        ..Session::default()
    };
    let mut app = app_with(vec![session]);
    app.apply_config(&crate::config::Config {
        columns: EnabledColumns::with_changes(&[Column::CacheHit], &[]),
        ..Default::default()
    });

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["CACHE%"]);
    let row = line_containing(&screen, "working");
    assert!(row.contains("87%"), "{row}");
}
