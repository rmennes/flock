use crossterm::event::KeyCode;
use ratatui::layout::Size;
use ratatui::style::Modifier;

use super::super::*;
use super::support::*;
use crate::app::{Column, EnabledColumns, ViewMode};
use crate::model::{Attention, AttentionSource, Location, Session, Subagent};
use crate::named_choice::NamedChoice;
use crate::provider::FixedProvider;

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
                "   ├─ ● Explore Read",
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
    for &view in ViewMode::ALL {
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
