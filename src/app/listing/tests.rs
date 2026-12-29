use std::collections::VecDeque;

use crate::app::App;
use crate::marks::{self, MarksStore};
use crate::model::{Attention, AttentionSource, EpochMillis, Session};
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
