//! Which finished turns the user has already looked at, kept in
//! `$XDG_STATE_HOME/lek/seen.json` or `~/.local/state/lek/seen.json` so the marks
//! survive restarts. The file holds only session IDs, timestamps and provider names.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::state_file::{Versioned, read_versioned_if_present, write_atomically};
use crate::xdg;

use crate::model::{Attention, AttentionSource, EpochMillis, Session};

const FORMAT_VERSION: u32 = 1;
/// Seeded in every existing file, so the file only records the providers added since.
const ALWAYS_SEEDED_PROVIDER: &str = "claude";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SeenFile<'a> {
    version: u32,
    seen: Cow<'a, BTreeMap<String, u64>>,
    /// Left out while empty, so that earlier versions, which reject unknown fields, can
    /// still read the file of someone who only uses Claude Code.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    seeded: Cow<'a, BTreeSet<String>>,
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
    /// The providers whose idle sessions have been marked seen once.
    seeded_providers: BTreeSet<String>,
    /// Set until a first run has written its file.
    is_new_file: bool,
}

impl SeenStore {
    /// A missing file is a first run with nothing seen; an unreadable or invalid one is an
    /// error, so a damaged file is never overwritten unnoticed.
    pub(crate) fn load(path: PathBuf) -> anyhow::Result<Self> {
        let Some(file) = read_versioned_if_present::<SeenFile>(&path, "seen file")? else {
            return Ok(Self {
                path,
                seen: BTreeMap::new(),
                seeded_providers: BTreeSet::new(),
                is_new_file: true,
            });
        };
        let mut seeded_providers = file.seeded.into_owned();
        seeded_providers.insert(ALWAYS_SEEDED_PROVIDER.to_owned());
        Ok(Self {
            path,
            seen: file.seen.into_owned(),
            seeded_providers,
            is_new_file: false,
        })
    }

    /// Has [`seed`](Self::seed) treat what is idle as seen, as it does unasked when the file
    /// did not exist.
    pub(crate) fn start_seeding(&mut self) {
        self.seeded_providers.clear();
    }

    /// Marks the idle sessions of each provider seen the first time it lists any, so a
    /// provider that is new to the user does not flood them with sessions that finished long
    /// ago. An agent whose server is not running lists none. Returns whether there is
    /// something to write.
    pub(crate) fn seed<'a>(
        &mut self,
        listed: impl IntoIterator<Item = (&'static str, &'a HashSet<String>)>,
        sessions: &[Session],
    ) -> bool {
        let newly_listed: Vec<&HashSet<String>> = listed
            .into_iter()
            .filter(|(provider, session_ids)| {
                !session_ids.is_empty() && self.seeded_providers.insert((*provider).to_owned())
            })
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
        std::mem::take(&mut self.is_new_file) || !newly_listed.is_empty()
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
        let recorded_providers: BTreeSet<String> = self
            .seeded_providers
            .iter()
            .filter(|provider| *provider != ALWAYS_SEEDED_PROVIDER)
            .cloned()
            .collect();
        let file = SeenFile {
            version: FORMAT_VERSION,
            seen: Cow::Borrowed(&self.seen),
            seeded: Cow::Owned(recorded_providers),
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
    fn an_existing_file_needs_no_seeding_of_a_provider_it_records() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut first_run = store_in(&directory);
        first_run.seed([("first", &listing_of(&["a"]))], &[]);
        first_run.save(&[]).expect("save succeeds");

        let mut store = store_in(&directory);

        assert!(!store.seed([("first", &listing_of(&["a"]))], &[]));
    }

    fn write_file(directory: &tempfile::TempDir, content: &str) {
        let path = seen_path(directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(path, content).expect("write file");
    }

    #[test]
    fn a_provider_listing_nothing_gives_nothing_to_write_to_an_existing_file() {
        let directory = tempfile::tempdir().expect("temp dir");
        write_file(&directory, r#"{"version":1,"seen":{}}"#);
        let mut store = store_in(&directory);

        assert!(!store.seed([("opencode", &listing_of(&[]))], &[]));
    }

    #[test]
    fn a_provider_that_listed_nothing_is_seeded_when_it_first_lists_a_session() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.seed([("opencode", &listing_of(&[]))], &[]);

        store.seed(
            [("opencode", &listing_of(&["a"]))],
            &[session("a", Some(100))],
        );

        assert!(!store.is_unread(&session("a", Some(100))));
    }

    #[test]
    fn a_file_without_the_marker_has_claude_seeded_and_no_other_provider() {
        let directory = tempfile::tempdir().expect("temp dir");
        write_file(&directory, r#"{"version":1,"seen":{}}"#);
        let mut store = store_in(&directory);

        assert!(!store.seed([("claude", &listing_of(&["a"]))], &[]));
        assert!(store.seed(
            [("opencode", &listing_of(&["b"]))],
            &[session("b", Some(100))]
        ));

        assert!(!store.is_unread(&session("b", Some(100))));
    }

    #[test]
    fn a_seeded_provider_is_remembered_across_runs() {
        let directory = tempfile::tempdir().expect("temp dir");
        write_file(&directory, r#"{"version":1,"seen":{}}"#);
        let mut store = store_in(&directory);
        store.seed([("opencode", &listing_of(&["a"]))], &[]);
        store.save(&[]).expect("save succeeds");

        let mut reloaded = store_in(&directory);

        assert!(!reloaded.seed([("opencode", &listing_of(&["a"]))], &[]));
    }

    #[test]
    fn a_provider_that_has_listed_nothing_is_seeded_again_in_the_next_run() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.seed([("opencode", &listing_of(&[]))], &[]);
        store.save(&[]).expect("save succeeds");

        let mut reloaded = store_in(&directory);

        assert!(reloaded.seed([("opencode", &listing_of(&["a"]))], &[]));
    }

    #[test]
    fn a_provider_is_recorded_once_it_lists_a_session() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.seed([("opencode", &listing_of(&[]))], &[]);

        assert!(store.seed([("opencode", &listing_of(&["a"]))], &[]));
        store.save(&[]).expect("save succeeds");

        assert!(!store_in(&directory).seed([("opencode", &listing_of(&["a"]))], &[]));
    }

    #[test]
    fn the_file_of_a_claude_only_user_stays_readable_by_earlier_versions() {
        let directory = tempfile::tempdir().expect("temp dir");
        write_file(&directory, r#"{"version":1,"seen":{}}"#);

        store_in(&directory).save(&[]).expect("save succeeds");

        let written = fs::read_to_string(seen_path(&directory)).expect("file");
        assert!(!written.contains("seeded"), "{written}");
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
