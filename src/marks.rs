//! The pins and nicknames the user set, kept in `marks.json` next to `seen.json` so they
//! survive restarts. The file holds only keys and the nicknames the user typed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::{fs, io};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::model::Session;
use crate::seen;
use crate::state_file::write_atomically;

const FORMAT_VERSION: u32 = 1;
const SESSION_KEY_PREFIX: &str = "session:";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarksFile {
    version: u32,
    pins: BTreeSet<String>,
    nicknames: BTreeMap<String, String>,
}

/// Pins are keyed by `session_key` or by the key of a project or host group; nicknames by
/// `session_key`.
#[derive(Debug, Default)]
pub struct MarksStore {
    path: Option<PathBuf>,
    pins: BTreeSet<String>,
    nicknames: BTreeMap<String, String>,
}

pub(crate) fn session_key(session_id: &str) -> String {
    format!("{SESSION_KEY_PREFIX}{session_id}")
}

impl MarksStore {
    /// A missing file means nothing is marked yet; an unreadable or invalid one is an error,
    /// so a damaged file is never overwritten unnoticed.
    pub fn load(path: PathBuf) -> anyhow::Result<Self> {
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    path: Some(path),
                    ..Self::default()
                });
            }
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        };
        let file =
            parse(&text).with_context(|| format!("invalid marks file {}", path.display()))?;
        Ok(Self {
            path: Some(path),
            pins: file.pins,
            nicknames: file.nicknames,
        })
    }

    /// A store that never touches the disk.
    pub fn in_memory(pinned_keys: &[String], nicknames: &[(&str, &str)]) -> Self {
        Self {
            path: None,
            pins: pinned_keys.iter().cloned().collect(),
            nicknames: nicknames
                .iter()
                .map(|(session_id, nickname)| (session_key(session_id), (*nickname).to_owned()))
                .collect(),
        }
    }

    pub fn is_pinned(&self, key: &str) -> bool {
        self.pins.contains(key)
    }

    /// Returns whether the key is pinned afterwards.
    pub fn toggle_pin(&mut self, key: &str) -> bool {
        if self.pins.remove(key) {
            return false;
        }
        self.pins.insert(key.to_owned());
        true
    }

    pub fn nickname(&self, session_id: &str) -> Option<&str> {
        self.nicknames
            .get(&session_key(session_id))
            .map(String::as_str)
    }

    pub fn apply_nicknames(&self, sessions: &mut [Session]) {
        for session in sessions {
            session.nickname = self.nickname(&session.session_id).map(str::to_owned);
        }
    }

    /// A blank nickname clears the one set before.
    pub fn set_nickname(&mut self, session_id: &str, nickname: &str) {
        let key = session_key(session_id);
        let nickname = nickname.trim();
        if nickname.is_empty() {
            self.nicknames.remove(&key);
        } else {
            self.nicknames.insert(key, nickname.to_owned());
        }
    }

    /// Drops the pins and nicknames of sessions that are gone, then writes the file
    /// atomically. Pins of projects and hosts stay: they apply again when sessions return.
    pub fn save(&mut self, live_sessions: &[Session]) -> anyhow::Result<()> {
        let live_keys: BTreeSet<String> = live_sessions
            .iter()
            .map(|session| session_key(&session.session_id))
            .collect();
        let is_live_or_group =
            |key: &String| !key.starts_with(SESSION_KEY_PREFIX) || live_keys.contains(key);
        self.pins.retain(is_live_or_group);
        self.nicknames.retain(|key, _| is_live_or_group(key));
        let Some(path) = self.path.as_ref() else {
            return Ok(());
        };
        let file = MarksFile {
            version: FORMAT_VERSION,
            pins: self.pins.clone(),
            nicknames: self.nicknames.clone(),
        };
        write_atomically(path, &file).with_context(|| format!("writing {}", path.display()))
    }
}

fn parse(text: &str) -> anyhow::Result<MarksFile> {
    let file: MarksFile = serde_json::from_str(text)?;
    if file.version != FORMAT_VERSION {
        bail!(
            "unsupported version {}, expected {FORMAT_VERSION}",
            file.version
        );
    }
    Ok(file)
}

pub fn state_path() -> Option<PathBuf> {
    seen::state_path().map(|seen_path| seen_path.with_file_name("marks.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(session_id: &str) -> Session {
        Session {
            session_id: session_id.into(),
            ..Session::default()
        }
    }

    fn marks_path(directory: &tempfile::TempDir) -> PathBuf {
        directory.path().join("flock").join("marks.json")
    }

    fn store_in(directory: &tempfile::TempDir) -> MarksStore {
        MarksStore::load(marks_path(directory)).expect("store loads")
    }

    #[test]
    fn toggling_a_pin_twice_unpins_it() {
        let mut store = MarksStore::default();

        assert!(store.toggle_pin("project:/work/webapp"));
        assert!(!store.toggle_pin("project:/work/webapp"));

        assert!(!store.is_pinned("project:/work/webapp"));
    }

    #[test]
    fn a_nickname_is_trimmed() {
        let mut store = MarksStore::default();

        store.set_nickname("a", "  login fix ");

        assert_eq!(store.nickname("a"), Some("login fix"));
    }

    #[test]
    fn a_blank_nickname_clears_the_previous_one() {
        let mut store = MarksStore::default();
        store.set_nickname("a", "login fix");

        store.set_nickname("a", "   ");

        assert_eq!(store.nickname("a"), None);
    }

    #[test]
    fn marks_survive_a_save_and_load() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.toggle_pin(&session_key("a"));
        store.set_nickname("a", "login fix");
        store.save(&[session("a")]).expect("save succeeds");

        let reloaded = store_in(&directory);

        assert!(reloaded.is_pinned(&session_key("a")));
        assert_eq!(reloaded.nickname("a"), Some("login fix"));
    }

    #[test]
    fn saving_prunes_pins_and_nicknames_of_sessions_that_are_gone() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.toggle_pin(&session_key("gone"));
        store.set_nickname("gone", "old");

        store.save(&[session("live")]).expect("save succeeds");

        let reloaded = store_in(&directory);
        assert!(!reloaded.is_pinned(&session_key("gone")));
        assert_eq!(reloaded.nickname("gone"), None);
    }

    #[test]
    fn saving_keeps_pins_of_groups_without_live_sessions() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.toggle_pin("project:/work/webapp");
        store.toggle_pin("host:tmux");

        store.save(&[]).expect("save succeeds");

        let reloaded = store_in(&directory);
        assert!(reloaded.is_pinned("project:/work/webapp"));
        assert!(reloaded.is_pinned("host:tmux"));
    }

    #[test]
    fn the_file_holds_only_the_version_pins_and_nicknames() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        store.toggle_pin("host:tmux");
        store.set_nickname("a", "login fix");

        store.save(&[session("a")]).expect("save succeeds");

        let text = fs::read_to_string(marks_path(&directory)).expect("file exists");
        let json: serde_json::Value = serde_json::from_str(&text).expect("valid json");
        assert_eq!(
            json,
            serde_json::json!({
                "version": 1,
                "pins": ["host:tmux"],
                "nicknames": {"session:a": "login fix"},
            })
        );
    }

    #[test]
    fn an_in_memory_store_saves_without_writing_a_file() {
        let mut store = MarksStore::in_memory(&[session_key("a")], &[("a", "login fix")]);

        store.save(&[session("a")]).expect("save succeeds");

        assert!(store.is_pinned(&session_key("a")));
        assert_eq!(store.nickname("a"), Some("login fix"));
    }

    #[test]
    fn a_corrupt_file_is_an_error_naming_the_path_and_is_left_alone() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = marks_path(&directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(&path, "{not json").expect("write file");

        let error = MarksStore::load(path.clone()).expect_err("corrupt file is rejected");

        assert!(format!("{error:#}").contains(&path.display().to_string()));
        assert_eq!(fs::read_to_string(&path).expect("file kept"), "{not json");
    }

    #[test]
    fn a_file_with_unknown_fields_is_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = marks_path(&directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(
            &path,
            r#"{"version": 1, "pins": [], "nicknames": {}, "extra": 1}"#,
        )
        .expect("write file");

        assert!(MarksStore::load(path).is_err());
    }

    #[test]
    fn an_unknown_format_version_is_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = marks_path(&directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(&path, r#"{"version": 2, "pins": [], "nicknames": {}}"#).expect("write file");

        let error = MarksStore::load(path).expect_err("version is rejected");

        assert!(format!("{error:#}").contains("unsupported version 2"));
    }

    #[test]
    fn a_failed_write_is_an_error_and_keeps_the_marks_in_memory() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        fs::write(directory.path().join("flock"), "a file in the way").expect("write blocker");
        store.set_nickname("a", "login fix");

        let error = store
            .save(&[session("a")])
            .expect_err("directory cannot be created");

        assert!(format!("{error:#}").contains("writing"));
        assert_eq!(store.nickname("a"), Some("login fix"));
    }

    #[test]
    fn a_failed_replace_leaves_no_temporary_file_behind() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut store = store_in(&directory);
        let path = marks_path(&directory);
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
    fn the_marks_file_sits_next_to_the_seen_file() {
        let seen_path = seen::state_path().expect("a home directory exists");

        let marks_path = state_path().expect("a home directory exists");

        assert_eq!(marks_path, seen_path.with_file_name("marks.json"));
    }
}
