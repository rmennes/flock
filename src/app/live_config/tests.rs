use std::time::Duration;

use super::StateFiles;
use crate::app::scripted_provider::ScriptedProvider;
use crate::app::tests::{app_with, row_labels, session, waiting};
use crate::app::{App, Column, EnabledColumns, Panel, PanelVisibility, SortColumn, ViewMode};
use crate::config::Config;
use crate::model::{Attention, AttentionSource, EpochMillis, Session};
use crate::notify::NotifyConfig;

fn state_files_in(directory: &tempfile::TempDir) -> StateFiles {
    StateFiles {
        seen: Some(directory.path().join("seen.json")),
        cost_ledger: Some(directory.path().join("cost.json")),
    }
}

fn finished(session_id: &str, status_time: u64) -> Session {
    Session {
        attention: Attention::Idle,
        attention_source: AttentionSource::Reported,
        status_updated_at: Some(EpochMillis(status_time)),
        model: Some("claude-sonnet-5-5".into()),
        ..session(session_id)
    }
}

fn notifying_immediately() -> Config {
    Config {
        notify: NotifyConfig {
            enabled: true,
            after: Duration::ZERO,
            ..NotifyConfig::default()
        },
        ..Config::default()
    }
}

#[test]
fn applying_a_config_replaces_view_sort_columns_and_panels() {
    let mut app = app_with(vec![session("a")]);
    let config = Config {
        view: ViewMode::Host,
        sort: SortColumn::Cost,
        columns: EnabledColumns::with_changes(&[Column::Repository], &[Column::Host]),
        panels: PanelVisibility::with_hidden(&[Panel::Usage]),
        ..Config::default()
    };

    app.apply_config_with(&config, StateFiles::none());

    assert_eq!(app.view(), ViewMode::Host);
    assert_eq!(app.sort_order().column, SortColumn::Cost);
    assert!(app.enabled_columns().contains(Column::Repository));
    assert!(!app.enabled_columns().contains(Column::Host));
    assert!(!app.panel_visibility().is_visible(Panel::Usage));
    assert!(row_labels(&app)[0].starts_with("group:"));
}

#[test]
fn applying_a_config_keeps_the_selected_session_selected() {
    let mut app = app_with(vec![session("a"), session("b")]);
    app.select_next();

    app.apply_config_with(
        &Config {
            view: ViewMode::Flat,
            ..Config::default()
        },
        StateFiles::none(),
    );

    assert_eq!(
        app.selected_session()
            .map(|selected| selected.session_id.as_str()),
        Some("b")
    );
}

#[test]
fn applying_a_config_can_turn_prompt_answering_off_again() {
    let mut app = app_with(Vec::new());
    let allowing = Config {
        allow_from_dashboard: true,
        ..Config::default()
    };

    app.apply_config_with(&allowing, StateFiles::none());
    assert!(app.can_answer_prompts());
    app.apply_config_with(&Config::default(), StateFiles::none());

    assert!(!app.can_answer_prompts());
}

#[test]
fn turning_unread_tracking_on_does_not_flag_sessions_that_already_finished() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut app = app_with(vec![finished("old", 100)]);
    let config = Config {
        track_unread: true,
        ..Config::default()
    };

    app.apply_config_with(&config, state_files_in(&directory));
    app.refresh();

    assert!(app.is_tracking_unread());
    assert_eq!(app.sessions()[0].attention, Attention::Idle);
}

#[test]
fn turning_unread_tracking_off_drops_the_unread_state_but_keeps_the_file() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut app = App::new(vec![Box::new(ScriptedProvider(
        vec![
            vec![finished("old", 100)],
            vec![finished("old", 100), finished("new", 200)],
        ]
        .into(),
    ))]);
    let tracking = Config {
        track_unread: true,
        ..Config::default()
    };
    app.apply_config_with(&tracking, state_files_in(&directory));
    app.refresh();
    app.refresh();
    assert_eq!(app.sessions()[1].attention, Attention::Unread);

    app.apply_config_with(&Config::default(), state_files_in(&directory));

    assert!(!app.is_tracking_unread());
    assert_eq!(app.sessions()[1].attention, Attention::Idle);
    assert!(directory.path().join("seen.json").exists());
}

#[test]
fn an_unusable_unread_file_is_reported_when_tracking_is_turned_on() {
    let directory = tempfile::tempdir().expect("temp dir");
    std::fs::write(directory.path().join("seen.json"), "not json").expect("write");
    let mut app = app_with(Vec::new());
    let config = Config {
        track_unread: true,
        ..Config::default()
    };

    app.apply_config_with(&config, state_files_in(&directory));

    assert!(!app.is_tracking_unread());
    assert!(
        app.seen_error()
            .is_some_and(|error| error.starts_with("unread tracking is off"))
    );
}

#[test]
fn turning_cost_tracking_on_does_not_count_what_sessions_cost_before() {
    let directory = tempfile::tempdir().expect("temp dir");
    let expensive = Session {
        estimated_cost_usd: Some(5.0),
        ..session("a")
    };
    let mut app = app_with(vec![expensive]);
    let config = Config {
        track_cost: true,
        ..Config::default()
    };

    app.apply_config_with(&config, state_files_in(&directory));
    app.refresh();

    let summary = app.observed_cost().expect("tracking is on");
    assert_eq!(summary.total_usd, 0.0);
}

#[test]
fn turning_cost_tracking_off_hides_the_total_but_keeps_the_file() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut app = app_with(vec![session("a")]);
    let tracking = Config {
        track_cost: true,
        ..Config::default()
    };
    app.apply_config_with(&tracking, state_files_in(&directory));
    app.refresh();
    let ledger_file = directory.path().join("cost.json");
    let was_written = ledger_file.exists();

    app.apply_config_with(&Config::default(), state_files_in(&directory));

    assert!(app.observed_cost().is_none());
    assert_eq!(ledger_file.exists(), was_written);
}

#[test]
fn enabling_notifications_skips_sessions_that_are_already_waiting() {
    let mut app = App::new(vec![Box::new(ScriptedProvider(
        vec![
            vec![waiting("old")],
            vec![waiting("old")],
            vec![waiting("old"), waiting("new")],
        ]
        .into(),
    ))]);
    app.refresh();

    app.apply_config_with(&notifying_immediately(), StateFiles::none());
    app.refresh();
    assert!(app.take_pending_notification().is_none());
    app.refresh();

    let pending = app
        .take_pending_notification()
        .expect("a new session waits");
    assert_eq!(pending.notification.name, "new");
}

#[test]
fn reapplying_an_enabled_notify_config_keeps_the_terminal_focus() {
    let mut app = app_with(Vec::new());
    app.apply_config_with(&notifying_immediately(), StateFiles::none());
    app.set_terminal_focus(true);

    app.apply_config_with(&notifying_immediately(), StateFiles::none());
    app.providers =
        crate::app::refresh::share(vec![Box::new(crate::provider::FixedProvider(vec![
            waiting("a"),
        ]))]);
    app.refresh();
    app.refresh();

    assert!(app.take_pending_notification().is_none());
}

#[test]
fn a_notifier_enabled_while_the_terminal_is_focused_starts_focused() {
    let mut app = app_with(Vec::new());
    app.set_terminal_focus(true);

    app.apply_config_with(&notifying_immediately(), StateFiles::none());
    app.providers =
        crate::app::refresh::share(vec![Box::new(crate::provider::FixedProvider(vec![
            waiting("a"),
        ]))]);
    app.refresh();
    app.refresh();

    assert!(app.take_pending_notification().is_none());
}

#[test]
fn disabling_notifications_drops_the_notifier() {
    let mut app = app_with(Vec::new());
    app.apply_config_with(&notifying_immediately(), StateFiles::none());
    assert!(app.is_notifying());

    app.apply_config_with(&Config::default(), StateFiles::none());

    assert!(!app.is_notifying());
}

#[test]
fn copying_session_state_reflects_toggled_panels_and_a_changed_view() {
    let mut app = app_with(vec![session("a")]);
    app.toggle_panel(Panel::Context);
    app.change_view(ViewMode::Project);
    let mut config = Config::default();

    app.copy_session_state_into(&mut config);

    assert_eq!(config.view, ViewMode::Project);
    assert!(!config.panels.is_visible(Panel::Context));
    assert!(config.panels.is_visible(Panel::Usage));
}

#[test]
fn copying_session_state_reflects_the_sort_column_and_columns() {
    let mut app = app_with(vec![session("a")]);
    let configured = Config {
        sort: SortColumn::Tokens,
        columns: EnabledColumns::with_changes(&[Column::Repository], &[]),
        ..Config::default()
    };
    app.apply_config_with(&configured, StateFiles::none());
    let mut config = Config::default();

    app.copy_session_state_into(&mut config);

    assert_eq!(config.sort, SortColumn::Tokens);
    assert_eq!(config.columns, configured.columns);
}
