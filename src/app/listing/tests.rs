use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::live_config::StateFiles;
use crate::app::{App, FooterMessage};
use crate::config::Config;
use crate::marks::{self, MarksStore};
use crate::model::{Attention, AttentionSource, EpochMillis, Session, TokenUsage};
use crate::notify::{NotifyConfig, NotifyState};
use crate::provider::{FixedProvider, Provider};
use crate::seen::SeenStore;

/// Reports the scripted batches in order, repeating the last; `None` is a failed collection.
struct FlakyProvider(VecDeque<Option<Vec<Session>>>);

impl Provider for FlakyProvider {
    fn name(&self) -> &'static str {
        "flaky"
    }

    fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
        let batch = if self.0.len() > 1 {
            self.0.pop_front()
        } else {
            self.0.front().cloned()
        };
        batch
            .flatten()
            .ok_or_else(|| anyhow::anyhow!("server unreachable"))
    }
}

fn session(id: &str) -> Session {
    Session {
        session_id: id.into(),
        name: id.into(),
        ..Session::default()
    }
}

fn finished_session(id: &str) -> Session {
    Session {
        attention: Attention::Idle,
        attention_source: AttentionSource::Reported,
        status_updated_at: Some(EpochMillis(100)),
        model: Some("model".into()),
        ..session(id)
    }
}

fn app_with_healthy_and_flaky(healthy: Session, flaky_batches: Vec<Option<Vec<Session>>>) -> App {
    App::new(vec![
        Box::new(FixedProvider(vec![healthy])),
        Box::new(FlakyProvider(flaky_batches.into())),
    ])
}

fn session_ids(app: &App) -> Vec<&str> {
    let mut ids: Vec<&str> = app
        .sessions()
        .iter()
        .map(|session| session.session_id.as_str())
        .collect();
    ids.sort_unstable();
    ids
}

#[test]
fn a_failing_provider_is_reported_while_the_others_still_show() {
    let mut app = app_with_healthy_and_flaky(session("healthy"), vec![None]);

    app.refresh();

    assert_eq!(session_ids(&app), ["healthy"]);
    assert_eq!(
        app.refresh_error(),
        Some("collecting flaky sessions: server unreachable")
    );
}

#[test]
fn a_provider_that_starts_failing_keeps_its_last_sessions() {
    let mut app = app_with_healthy_and_flaky(
        session("healthy"),
        vec![Some(vec![session("remote")]), None],
    );
    app.refresh();

    app.refresh();
    app.refresh();

    assert_eq!(session_ids(&app), ["healthy", "remote"]);
    assert!(app.refresh_error().is_some());
}

#[test]
fn a_recovered_provider_replaces_its_kept_sessions_and_clears_the_error() {
    let mut app = app_with_healthy_and_flaky(
        session("healthy"),
        vec![Some(vec![session("old")]), None, Some(vec![session("new")])],
    );
    app.refresh();
    app.refresh();

    app.refresh();

    assert_eq!(session_ids(&app), ["healthy", "new"]);
    assert_eq!(app.refresh_error(), None);
}

#[test]
fn saving_marks_keeps_those_of_a_provider_that_has_not_answered() {
    let directory = tempfile::tempdir().expect("temp dir");
    let marks_path = directory.path().join("marks.json");
    let mut earlier_run = MarksStore::load(marks_path.clone()).expect("store loads");
    earlier_run.set_nickname("remote", "deploy");
    earlier_run.toggle_pin(&marks::session_key("remote"));
    earlier_run
        .save(&[session("remote")])
        .expect("save succeeds");
    let mut app = app_with_healthy_and_flaky(session("healthy"), vec![None])
        .track_marks(Some(marks_path.clone()));
    app.refresh();

    app.handle_pin_key();

    let reloaded = MarksStore::load(marks_path).expect("store loads");
    assert_eq!(reloaded.nickname("remote"), Some("deploy"));
    assert!(reloaded.is_pinned(&marks::session_key("remote")));
    assert!(reloaded.is_pinned(&marks::session_key("healthy")));
}

#[test]
fn saving_unread_marks_keeps_those_of_a_provider_that_has_not_answered() {
    let directory = tempfile::tempdir().expect("temp dir");
    let seen_path = directory.path().join("seen.json");
    let mut earlier_run = SeenStore::load(seen_path.clone()).expect("store loads");
    earlier_run.mark_seen(&finished_session("remote"));
    earlier_run
        .save(&[finished_session("remote")])
        .expect("save succeeds");
    let mut app = app_with_healthy_and_flaky(finished_session("healthy"), vec![None])
        .track_unread(Some(seen_path.clone()));
    app.refresh();

    app.dismiss_selected_if_unread();

    let reloaded = SeenStore::load(seen_path).expect("store loads");
    assert!(!reloaded.is_unread(&finished_session("remote")));
    assert!(!reloaded.is_unread(&finished_session("healthy")));
}

fn tracking_unread_and_notifying_of_finished_sessions() -> Config {
    Config {
        track_unread: true,
        notify: NotifyConfig {
            enabled: true,
            after: Duration::ZERO,
            on: vec![NotifyState::Finished],
            ..NotifyConfig::default()
        },
        ..Config::default()
    }
}

fn attention_of(app: &App, session_id: &str) -> Attention {
    app.sessions()
        .iter()
        .find(|session| session.session_id == session_id)
        .expect("the session is listed")
        .attention
}

#[test]
fn a_provider_first_answering_later_has_its_idle_sessions_seeded_as_seen() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut app = app_with_healthy_and_flaky(
        finished_session("healthy"),
        vec![None, Some(vec![finished_session("remote")])],
    );
    app.apply_config_with(
        &tracking_unread_and_notifying_of_finished_sessions(),
        StateFiles {
            seen: Some(directory.path().join("seen.json")),
            cost_ledger: None,
        },
    );
    app.refresh();

    app.refresh();

    assert_eq!(attention_of(&app, "remote"), Attention::Idle);
    assert_eq!(app.take_pending_notification(), None);
}

#[test]
fn a_provider_unlisted_when_tracking_is_switched_on_is_seeded_when_it_answers() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut app = app_with_healthy_and_flaky(
        finished_session("healthy"),
        vec![None, Some(vec![finished_session("remote")])],
    );
    app.refresh();
    app.apply_config_with(
        &tracking_unread_and_notifying_of_finished_sessions(),
        StateFiles {
            seen: Some(directory.path().join("seen.json")),
            cost_ledger: None,
        },
    );

    app.refresh();

    assert_eq!(attention_of(&app, "remote"), Attention::Idle);
    assert_eq!(app.take_pending_notification(), None);
}

#[test]
fn a_session_finishing_after_its_provider_was_seeded_is_unread() {
    let directory = tempfile::tempdir().expect("temp dir");
    let finished_later = Session {
        status_updated_at: Some(EpochMillis(200)),
        ..finished_session("remote")
    };
    let mut app = app_with_healthy_and_flaky(
        finished_session("healthy"),
        vec![
            None,
            Some(vec![finished_session("remote")]),
            Some(vec![finished_later]),
        ],
    )
    .track_unread(Some(directory.path().join("seen.json")));
    app.refresh();
    app.refresh();

    app.refresh();

    assert_eq!(attention_of(&app, "remote"), Attention::Unread);
}

#[test]
fn a_failing_provider_does_not_reorder_tied_sessions() {
    let mut app = app_with_healthy_and_flaky(
        session("healthy"),
        vec![Some(vec![session("remote")]), None],
    );
    app.refresh();
    let order_before: Vec<String> = app
        .sessions()
        .iter()
        .map(|s| s.session_id.clone())
        .collect();

    app.refresh();

    let order_after: Vec<String> = app
        .sessions()
        .iter()
        .map(|s| s.session_id.clone())
        .collect();
    assert_eq!(order_after, order_before);
}

#[test]
fn a_provider_failure_does_not_hide_another_standing_error() {
    let mut app = app_with_healthy_and_flaky(session("healthy"), vec![None]).track_marks(None);
    app.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE));
    app.refresh();
    let after_the_action_status = Instant::now() + Duration::from_secs(60);

    let message = app.footer_message(after_the_action_status);

    let Some(FooterMessage::Error { text, .. }) = message else {
        panic!("expected a standing error, got {message:?}");
    };
    assert_eq!(Some(text), app.marks_error());
}

#[test]
fn recovering_from_an_outage_does_not_spike_the_token_rate() {
    let with_tokens = |output| Session {
        tokens: TokenUsage {
            output,
            ..TokenUsage::default()
        },
        ..session("remote")
    };
    let mut app = app_with_healthy_and_flaky(
        session("healthy"),
        vec![
            Some(vec![with_tokens(100)]),
            None,
            Some(vec![with_tokens(1_000)]),
        ],
    );
    let start = Instant::now();
    app.refresh();
    app.refresh();
    app.record_token_rates(start + Duration::from_secs(10));
    app.refresh();

    app.record_token_rates(start + Duration::from_secs(20));

    assert_eq!(app.token_rates().latest_total(), Some(0));
}
