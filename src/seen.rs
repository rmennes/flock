//! Which finished turns the user has already looked at, kept in
//! `$XDG_STATE_HOME/flock/seen.json` or `~/.local/state/flock/seen.json` so the marks
//! survive restarts. The file holds only session IDs and timestamps.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::{env, fs, io};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::state_file::write_atomically;

use crate::model::{Attention, AttentionSource, EpochMillis, Session};

const FORMAT_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SeenFile {
    version: u32,
    seen: BTreeMap<String, u64>,
}

/// For each session, the status time of the latest turn the user has seen.
#[derive(Debug)]
pub(crate) struct SeenStore {
    path: PathBuf,
    seen: BTreeMap<String, u64>,
    needs_seeding: bool,
}

impl SeenStore {
    /// A missing file is a first run with nothing seen; an unreadable or invalid one is an
    /// error, so a damaged file is never overwritten unnoticed.
    pub(crate) fn load(path: PathBuf) -> anyhow::Result<Self> {
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    path,
                    seen: BTreeMap::new(),
                    needs_seeding: true,
                });
            }
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        };
        let seen = parse(&text).with_context(|| format!("invalid seen file {}", path.display()))?;
        Ok(Self {
            path,
            seen,
            needs_seeding: false,
        })
    }

    /// True when the file did not exist and [`mark_idle_sessions_seen`](Self::mark_idle_sessions_seen)
    /// has not run yet.
    pub(crate) fn needs_seeding(&self) -> bool {
        self.needs_seeding
    }

    /// Only a session whose agent reported it idle at a known time, after at least one reply,
    /// can be unread; a state flock merely inferred is too uncertain to call unread, and a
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

    /// Marks every idle session seen, so turning the feature on does not flood the user
    /// with sessions that finished long ago.
    pub(crate) fn mark_idle_sessions_seen(&mut self, sessions: &[Session]) {
        self.needs_seeding = false;
        for session in sessions
            .iter()
            .filter(|session| session.attention == Attention::Idle)
        {
            self.mark_seen(session);
        }
    }

    /// Drops the marks of sessions that are gone, then writes the file atomically.
    pub(crate) fn save(&mut self, live_sessions: &[Session]) -> anyhow::Result<()> {
        let live_ids: HashSet<&str> = live_sessions
            .iter()
            .map(|session| session.session_id.as_str())
            .collect();
        self.seen
            .retain(|session_id, _| live_ids.contains(session_id.as_str()));
        let file = SeenFile {
            version: FORMAT_VERSION,
            seen: self.seen.clone(),
        };
        write_atomically(&self.path, &file)
            .with_context(|| format!("writing {}", self.path.display()))
    }
}

fn parse(text: &str) -> anyhow::Result<BTreeMap<String, u64>> {
    let file: SeenFile = serde_json::from_str(text)?;
    if file.version != FORMAT_VERSION {
        bail!(
            "unsupported version {}, expected {FORMAT_VERSION}",
            file.version
        );
    }
    Ok(file.seen)
}

pub fn state_path() -> Option<PathBuf> {
    state_path_from(env::var_os("XDG_STATE_HOME"), dirs::home_dir())
}

/// `$XDG_STATE_HOME` counts only when absolute, as the XDG base directory spec requires.
fn state_path_from(xdg_state_home: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    let state_home = xdg_state_home
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| home.join(".local").join("state")))?;
    Some(state_home.join("flock").join("seen.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        directory.path().join("flock").join("seen.json")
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

    #[test]
    fn a_missing_file_needs_seeding_until_idle_sessions_are_marked() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        assert!(store.needs_seeding());

        store.mark_idle_sessions_seen(&[]);

        assert!(!store.needs_seeding());
    }

    #[test]
    fn an_existing_file_needs_no_seeding() {
        let directory = tempfile::tempdir().expect("temp dir");
        store_in(&directory).save(&[]).expect("save succeeds");

        assert!(!store_in(&directory).needs_seeding());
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
        let blocker = directory.path().join("flock");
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
    fn idle_sessions_are_marked_seen_and_others_are_not() {
        let directory = tempfile::tempdir().expect("temp dir");
        let working = Session {
            attention: Attention::Working,
            ..session("busy", Some(100))
        };
        let mut store = store_in(&directory);

        store.mark_idle_sessions_seen(&[session("idle", Some(100)), working]);

        assert!(!store.is_unread(&session("idle", Some(100))));
        assert!(store.is_unread(&session("busy", Some(100))));
    }

    #[test]
    fn xdg_state_home_wins_over_home() {
        let path = state_path_from(Some("/xdg".into()), Some(PathBuf::from("/home/dev")));

        assert_eq!(path, Some(PathBuf::from("/xdg/flock/seen.json")));
    }

    #[test]
    fn without_xdg_state_home_the_path_is_under_local_state() {
        let path = state_path_from(None, Some(PathBuf::from("/home/dev")));

        assert_eq!(
            path,
            Some(PathBuf::from("/home/dev/.local/state/flock/seen.json"))
        );
    }

    #[test]
    fn a_relative_xdg_state_home_is_ignored() {
        let path = state_path_from(Some("state".into()), Some(PathBuf::from("/home/dev")));

        assert_eq!(
            path,
            Some(PathBuf::from("/home/dev/.local/state/flock/seen.json"))
        );
    }

    #[test]
    fn no_home_and_no_xdg_state_home_means_no_path() {
        assert_eq!(state_path_from(None, None), None);
    }
}
