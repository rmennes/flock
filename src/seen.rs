//! Which finished turns the user has already looked at, kept in
//! `$XDG_STATE_HOME/lek/seen.json` or `~/.local/state/lek/seen.json` so the marks
//! survive restarts. The file holds only session IDs and timestamps.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::state_file::{Versioned, read_versioned_if_present, write_atomically};
use crate::xdg;

use crate::model::{Attention, AttentionSource, EpochMillis, Session};

const FORMAT_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SeenFile<'a> {
    version: u32,
    seen: Cow<'a, BTreeMap<String, u64>>,
}

impl Versioned for SeenFile<'static> {
    const FORMAT_VERSION: u32 = FORMAT_VERSION;

    fn version(&self) -> u32 {
        self.version
    }
}

/// For each session, the status time of the latest turn the user has seen.
#[derive(Debug)]
pub(crate) struct SeenStore {
    path: PathBuf,
    seen: BTreeMap<String, u64>,
    /// The providers whose idle sessions this run has marked seen; `None` when none need it.
    seeded_providers: Option<HashSet<&'static str>>,
}

impl SeenStore {
    /// A missing file is a first run with nothing seen; an unreadable or invalid one is an
    /// error, so a damaged file is never overwritten unnoticed.
    pub(crate) fn load(path: PathBuf) -> anyhow::Result<Self> {
        let Some(file) = read_versioned_if_present::<SeenFile>(&path, "seen file")? else {
            return Ok(Self {
                path,
                seen: BTreeMap::new(),
                seeded_providers: Some(HashSet::new()),
            });
        };
        Ok(Self {
            path,
            seen: file.seen.into_owned(),
            seeded_providers: None,
        })
    }

    /// Has [`seed`](Self::seed) treat what is idle as seen, as it does unasked when the file
    /// did not exist.
    pub(crate) fn start_seeding(&mut self) {
        self.seeded_providers.get_or_insert_default();
    }

    /// Marks the idle sessions of each provider seen the first time it is listed, so a
    /// provider that only answers later does not flood the user with sessions that finished
    /// long ago. Returns whether any provider was listed for the first time.
    pub(crate) fn seed<'a>(
        &mut self,
        listed: impl IntoIterator<Item = (&'static str, &'a HashSet<String>)>,
        sessions: &[Session],
    ) -> bool {
        let Some(seeded_providers) = self.seeded_providers.as_mut() else {
            return false;
        };
        let newly_listed: Vec<&HashSet<String>> = listed
            .into_iter()
            .filter(|(provider, _)| seeded_providers.insert(provider))
            .map(|(_, session_ids)| session_ids)
            .collect();
        for session in sessions.iter().filter(|session| {
            session.attention == Attention::Idle
                && newly_listed
                    .iter()
                    .any(|session_ids| session_ids.contains(&session.session_id))
        }) {
            self.mark_seen(session);
        }
        !newly_listed.is_empty()
    }

    /// Only a session whose agent reported it idle at a known time, after at least one reply,
    /// can be unread; a state lek merely inferred is too uncertain to call unread, and a
    /// session with no reply yet (such as a fresh `/clear`) has no finished turn to read.
    pub(crate) fn is_unread(&self, session: &Session) -> bool {
        if session.attention != Attention::Idle
            || session.attention_source != AttentionSource::Reported
            || session.model.is_none()
        {
            return false;
        }
        let Some(EpochMillis(finished_at)) = session.status_updated_at else {
            return false;
        };
        self.seen
            .get(&session.session_id)
            .is_none_or(|&seen_at| seen_at < finished_at)
    }

    /// Marks the session's current status as seen; does nothing without a status time.
    pub(crate) fn mark_seen(&mut self, session: &Session) {
        let Some(EpochMillis(status_time)) = session.status_updated_at else {
            return;
        };
        let seen_at = self.seen.entry(session.session_id.clone()).or_default();
        *seen_at = (*seen_at).max(status_time);
    }

    /// Drops the marks of sessions that are gone, then writes the file atomically.
    pub(crate) fn save(&mut self, live_sessions: &[Session]) -> anyhow::Result<()> {
        let live_ids: HashSet<&str> = live_sessions
            .iter()
            .map(|session| session.session_id.as_str())
            .collect();
        self.seen
            .retain(|session_id, _| live_ids.contains(session_id.as_str()));
        self.save_without_pruning()
    }

    /// For when not every live session is known.
    pub(crate) fn save_without_pruning(&mut self) -> anyhow::Result<()> {
        let file = SeenFile {
            version: FORMAT_VERSION,
            seen: Cow::Borrowed(&self.seen),
        };
        write_atomically(&self.path, &file)
            .with_context(|| format!("writing {}", self.path.display()))
    }
}

pub fn state_path() -> Option<PathBuf> {
    state_path_from(env::var_os("XDG_STATE_HOME"), dirs::home_dir())
}

fn state_path_from(xdg_state_home: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    xdg::lek_directory(xdg_state_home, home, &[".local", "state"])
        .map(|directory| directory.join("seen.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn session(session_id: &str, status_time: Option<u64>) -> Session {
        Session {
            session_id: session_id.into(),
            attention: Attention::Idle,
            attention_source: AttentionSource::Reported,
            status_updated_at: status_time.map(EpochMillis),
            model: Some("claude-sonnet-5-5".into()),
            ..Session::default()
        }
    }

    fn seen_path(directory: &tempfile::TempDir) -> PathBuf {
        directory.path().join("lek").join("seen.json")
    }

    fn store_in(directory: &tempfile::TempDir) -> SeenStore {
        SeenStore::load(seen_path(directory)).expect("store loads")
    }

    #[test]
    fn a_session_never_seen_is_unread() {
        let directory = tempfile::tempdir().expect("temp dir");

        assert!(store_in(&directory).is_unread(&session("a", Some(100))));
    }

    #[test]
    fn a_session_seen_at_its_status_time_is_read() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.mark_seen(&session("a", Some(100)));

        assert!(!store.is_unread(&session("a", Some(100))));
    }

    #[test]
    fn a_session_seen_before_its_status_time_is_unread() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.mark_seen(&session("a", Some(100)));

        assert!(store.is_unread(&session("a", Some(101))));
    }

    #[test]
    fn a_session_without_a_status_time_is_never_unread() {
        let directory = tempfile::tempdir().expect("temp dir");

        assert!(!store_in(&directory).is_unread(&session("a", None)));
    }

    #[test]
    fn a_session_with_an_inferred_state_is_never_unread() {
        let directory = tempfile::tempdir().expect("temp dir");
        let inferred = Session {
            attention_source: AttentionSource::Inferred,
            ..session("a", Some(100))
        };

        assert!(!store_in(&directory).is_unread(&inferred));
    }

    #[test]
    fn a_session_without_a_reply_yet_is_never_unread() {
        let directory = tempfile::tempdir().expect("temp dir");
        let cleared = Session {
            model: None,
            ..session("a", Some(100))
        };

        assert!(!store_in(&directory).is_unread(&cleared));
    }

    #[test]
    fn a_session_that_is_not_idle_is_never_unread() {
        let directory = tempfile::tempdir().expect("temp dir");
        let working = Session {
            attention: Attention::Working,
            ..session("a", Some(100))
        };

        assert!(!store_in(&directory).is_unread(&working));
    }

    #[test]
    fn marking_an_older_status_keeps_the_newer_mark() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.mark_seen(&session("a", Some(200)));

        store.mark_seen(&session("a", Some(100)));

        assert!(!store.is_unread(&session("a", Some(200))));
    }

    #[test]
    fn marks_survive_a_save_and_load() {
        let directory = tempfile::tempdir().expect("temp dir");
        let live = [session("a", Some(100))];
        let mut store = store_in(&directory);
        store.mark_seen(&live[0]);
        store.save(&live).expect("save succeeds");

        let reloaded = store_in(&directory);

        assert!(!reloaded.is_unread(&live[0]));
        assert!(reloaded.is_unread(&session("a", Some(101))));
    }

    #[test]
    fn the_file_holds_only_the_version_and_session_times() {
        let directory = tempfile::tempdir().expect("temp dir");
        let live = [session("a", Some(100))];
        let mut store = store_in(&directory);
        store.mark_seen(&live[0]);

        store.save(&live).expect("save succeeds");

        let text = fs::read_to_string(seen_path(&directory)).expect("file exists");
        let json: serde_json::Value = serde_json::from_str(&text).expect("valid json");
        assert_eq!(json, serde_json::json!({"version": 1, "seen": {"a": 100}}));
    }

    #[test]
    fn saving_prunes_sessions_that_are_gone() {
        let directory = tempfile::tempdir().expect("temp dir");
        let gone = session("gone", Some(100));
        let live = session("live", Some(100));
        let mut store = store_in(&directory);
        store.mark_seen(&gone);
        store.mark_seen(&live);

        store
            .save(std::slice::from_ref(&live))
            .expect("save succeeds");

        let reloaded = store_in(&directory);
        assert!(reloaded.is_unread(&gone));
        assert!(!reloaded.is_unread(&live));
    }

    #[test]
    fn saving_leaves_no_temporary_file_behind() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);

        store.save(&[]).expect("save succeeds");

        let names: Vec<_> = fs::read_dir(seen_path(&directory).parent().expect("parent"))
            .expect("state directory exists")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(names, ["seen.json"]);
    }

    fn listing_of(session_ids: &[&str]) -> HashSet<String> {
        session_ids.iter().map(|&id| id.to_owned()).collect()
    }

    #[test]
    fn a_missing_file_seeds_each_provider_once() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        let ids = listing_of(&["a"]);

        assert!(store.seed([("first", &ids)], &[]));
        assert!(!store.seed([("first", &ids)], &[session("a", Some(100))]));

        assert!(store.is_unread(&session("a", Some(100))));
    }

    #[test]
    fn an_existing_file_needs_no_seeding() {
        let directory = tempfile::tempdir().expect("temp dir");
        store_in(&directory).save(&[]).expect("save succeeds");

        let mut store = store_in(&directory);

        assert!(!store.seed([("first", &listing_of(&["a"]))], &[]));
    }

    #[test]
    fn a_corrupt_file_is_an_error_naming_the_path() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = seen_path(&directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(&path, "{not json").expect("write file");

        let error = SeenStore::load(path.clone()).expect_err("corrupt file is rejected");

        assert!(format!("{error:#}").contains(&path.display().to_string()));
        assert_eq!(fs::read_to_string(&path).expect("file kept"), "{not json");
    }

    #[test]
    fn an_unknown_format_version_is_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = seen_path(&directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(&path, r#"{"version": 2, "seen": {}}"#).expect("write file");

        let error = SeenStore::load(path).expect_err("version is rejected");

        assert!(format!("{error:#}").contains("unsupported version 2"));
    }

    #[test]
    fn an_unreadable_path_is_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");

        let error = SeenStore::load(directory.path().to_path_buf()).expect_err("a directory");

        assert!(format!("{error:#}").contains("reading"));
    }

    #[test]
    fn a_failed_write_is_an_error_and_keeps_the_marks_in_memory() {
        let directory = tempfile::tempdir().expect("temp dir");
        let blocker = directory.path().join("lek");
        let live = [session("a", Some(100))];
        let mut store = store_in(&directory);
        fs::write(&blocker, "a file where the state directory should be").expect("write blocker");
        store.mark_seen(&live[0]);

        let error = store.save(&live).expect_err("directory cannot be created");

        assert!(format!("{error:#}").contains("writing"));
        assert!(!store.is_unread(&live[0]));
    }

    #[test]
    fn a_failed_replace_leaves_no_temporary_file_behind() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        let path = seen_path(&directory);
        fs::create_dir_all(&path).expect("directory in the way");

        let error = store.save(&[]).expect_err("rename onto a directory fails");

        assert!(format!("{error:#}").contains(&path.display().to_string()));
        let leftovers = fs::read_dir(path.parent().expect("parent"))
            .expect("read state directory")
            .filter(|entry| {
                entry.as_ref().expect("entry").path().extension() == Some("tmp".as_ref())
            })
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn seeding_marks_idle_sessions_seen_and_others_not() {
        let directory = tempfile::tempdir().expect("temp dir");
        let working = Session {
            attention: Attention::Working,
            ..session("busy", Some(100))
        };
        let mut store = store_in(&directory);

        store.seed(
            [("first", &listing_of(&["idle", "busy"]))],
            &[session("idle", Some(100)), working],
        );

        assert!(!store.is_unread(&session("idle", Some(100))));
        assert!(store.is_unread(&session("busy", Some(100))));
    }

    #[test]
    fn xdg_state_home_wins_over_home() {
        let path = state_path_from(Some("/xdg".into()), Some(PathBuf::from("/home/dev")));

        assert_eq!(path, Some(PathBuf::from("/xdg/lek/seen.json")));
    }

    #[test]
    fn without_xdg_state_home_the_path_is_under_local_state() {
        let path = state_path_from(None, Some(PathBuf::from("/home/dev")));

        assert_eq!(
            path,
            Some(PathBuf::from("/home/dev/.local/state/lek/seen.json"))
        );
    }

    #[test]
    fn a_relative_xdg_state_home_is_ignored() {
        let path = state_path_from(Some("state".into()), Some(PathBuf::from("/home/dev")));

        assert_eq!(
            path,
            Some(PathBuf::from("/home/dev/.local/state/lek/seen.json"))
        );
    }

    #[test]
    fn no_home_and_no_xdg_state_home_means_no_path() {
        assert_eq!(state_path_from(None, None), None);
    }
}
