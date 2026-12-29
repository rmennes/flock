//! Re-collecting sessions: the event loop runs the slow collection off the UI thread, and the
//! result is applied here once it arrives.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use super::App;
use crate::provider::{self, Collection, Provider};

/// Providers are stateful, so a collection holds the lock; a synchronous refresh waits for it.
pub(super) type SharedProviders = Arc<Mutex<Vec<Box<dyn Provider>>>>;

pub(super) fn share(providers: Vec<Box<dyn Provider>>) -> SharedProviders {
    Arc::new(Mutex::new(providers))
}

pub(super) fn lock(providers: &SharedProviders) -> MutexGuard<'_, Vec<Box<dyn Provider>>> {
    // A provider that panicked mid-collect leaves only cache state behind, which the next
    // collect rebuilds.
    providers.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A collection the event loop should run off the UI thread, then report with
/// [`App::finish_collection`].
pub struct CollectionRequest {
    providers: SharedProviders,
}

impl CollectionRequest {
    pub fn collect(self) -> Collection {
        provider::collect_all(&mut lock(&self.providers))
    }
}

impl App {
    /// Asks the event loop for a collection. While one runs, further requests merge into a
    /// single follow-up so collections never overlap.
    pub fn request_refresh(&mut self) {
        if self.in_flight.is_collecting {
            self.in_flight.has_queued_collection = true;
            return;
        }
        self.in_flight.is_collecting = true;
        self.requested_collection = Some(CollectionRequest {
            providers: Arc::clone(&self.providers),
        });
    }

    /// Hands the event loop the collection to run, if any.
    pub fn take_collection_request(&mut self) -> Option<CollectionRequest> {
        self.requested_collection.take()
    }

    pub fn finish_collection(&mut self, collection: Collection) {
        self.in_flight.is_collecting = false;
        self.apply_collected(collection);
        if std::mem::take(&mut self.in_flight.has_queued_collection) {
            self.request_refresh();
        }
    }

    /// Collects on the calling thread, for callers that need the answer before they go on.
    pub fn refresh(&mut self) {
        let collection = provider::collect_all(&mut lock(&self.providers));
        self.apply_collected(collection);
    }

    /// A failed provider keeps its previous sessions on screen and its error is kept for the
    /// footer. The selection follows the selected session to its new position; if it ended,
    /// the row at the same position is selected and the detail view, if open, closes.
    fn apply_collected(&mut self, collection: Collection) {
        let selected = self.selected_row_identity();
        self.diagnostics.refresh_error = collection.failure_summary();
        let has_news = !collection.is_total_failure();
        self.listing.update(&mut self.sessions, collection);
        if has_news {
            self.apply_nicknames();
            self.seed_newly_listed_providers();
            self.mark_unread_sessions();
            self.record_observed_cost();
            self.resolve_repositories();
            let now = Instant::now();
            self.record_token_rates(now);
            if let Some(notifier) = self.notifier.as_mut() {
                notifier.observe(&self.sessions, now);
            }
        }
        self.rebuild_rows_keeping_selection(selected);
        self.close_detail_view_if_its_session_ended();
        self.request_chat_history_if_needed();
    }

    pub(super) fn record_token_rates(&mut self, now: Instant) {
        let listing = &self.listing;
        let freshly_read = self
            .sessions
            .iter()
            .filter(|session| !listing.is_stale(&session.session_id));
        self.token_rates.record(freshly_read, now);
    }
}

#[cfg(test)]
mod tests {
    use super::super::scripted_provider::ScriptedProvider;
    use super::*;
    use crate::model::Session;
    use crate::provider::FixedProvider;

    fn session(name: &str) -> Session {
        Session {
            name: name.into(),
            session_id: name.into(),
            ..Session::default()
        }
    }

    fn app_with_sessions(names: &[&str]) -> App {
        let sessions = names.iter().map(|name| session(name)).collect();
        App::new(vec![Box::new(FixedProvider(sessions))])
    }

    fn collect_requested(app: &mut App) -> Collection {
        app.take_collection_request()
            .expect("a collection was requested")
            .collect()
    }

    struct FailingProvider;

    impl Provider for FailingProvider {
        fn name(&self) -> &'static str {
            "failing"
        }

        fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
            anyhow::bail!("disk unreadable")
        }
    }

    #[test]
    fn a_collected_result_updates_the_sessions() {
        let mut app = app_with_sessions(&["a", "b"]);
        app.request_refresh();

        let collection = collect_requested(&mut app);
        app.finish_collection(collection);

        assert_eq!(app.sessions().len(), 2);
        assert_eq!(app.rows().len(), 2);
    }

    #[test]
    fn a_collected_result_keeps_the_selected_session_selected() {
        let batches = vec![
            vec![session("a"), session("b")],
            vec![session("b"), session("a")],
        ];
        let mut app = App::new(vec![Box::new(ScriptedProvider(batches.into()))]);
        app.refresh();
        app.select_next();
        let selected_before = app.selected_session().map(|selected| selected.name.clone());

        app.request_refresh();
        let collection = collect_requested(&mut app);
        app.finish_collection(collection);

        let selected_after = app.selected_session().map(|selected| selected.name.clone());
        assert_eq!(selected_after, selected_before);
    }

    #[test]
    fn overlapping_requests_coalesce_into_one_follow_up_collection() {
        let mut app = app_with_sessions(&["a"]);

        app.request_refresh();
        app.request_refresh();
        app.request_refresh();
        let first = collect_requested(&mut app);

        assert!(app.take_collection_request().is_none());

        app.finish_collection(first);
        let follow_up = collect_requested(&mut app);
        app.finish_collection(follow_up);

        assert!(app.take_collection_request().is_none());
    }

    #[test]
    fn a_request_with_nothing_in_flight_is_handed_out_once() {
        let mut app = app_with_sessions(&["a"]);

        app.request_refresh();

        assert!(app.take_collection_request().is_some());
        assert!(app.take_collection_request().is_none());
    }

    #[test]
    fn a_collection_error_is_shown_and_keeps_the_previous_sessions() {
        let mut app = app_with_sessions(&["a"]);
        app.refresh();
        app.providers = share(vec![Box::new(FailingProvider)]);

        app.request_refresh();
        let collection = collect_requested(&mut app);
        app.finish_collection(collection);

        assert_eq!(
            app.refresh_error(),
            Some("collecting failing sessions: disk unreadable")
        );
        assert_eq!(app.sessions().len(), 1);
    }
}
