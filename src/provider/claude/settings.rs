use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::Context;
use serde::Deserialize;

use crate::fs_util::read_to_string_if_present;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsFile {
    model: Option<String>,
    auto_compact_window: Option<serde_json::Value>,
    #[serde(default)]
    model_settings: HashMap<String, ModelOverrides>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelOverrides {
    auto_compact_window: Option<serde_json::Value>,
}

/// Claude Code's settings files that apply to one session. Project settings win over user
/// settings, and local files over shared ones.
#[derive(Default)]
pub(super) struct SessionSettings {
    files_by_precedence: Vec<Arc<SettingsFile>>,
}

impl SessionSettings {
    /// The `model` the session runs with, such as `opus[1m]`.
    pub(super) fn model(&self) -> Option<&str> {
        self.files_by_precedence
            .iter()
            .filter_map(|file| file.model.as_deref())
            .find(|model| !model.trim().is_empty())
    }

    /// `modelSettings.<model id>.autoCompactWindow`, else the top-level `autoCompactWindow`,
    /// merged the way Claude Code 2.1.337 merges them: a file that sets the top-level window
    /// drops the per-model windows of less important files, and a per-model `"auto"` means
    /// Claude Code's default rather than the top-level window.
    pub(super) fn auto_compact_window_tokens(&self, model_id: &str) -> Option<u64> {
        let mut top_level_window = None;
        let mut model_window = None;
        for file in self.files_by_precedence.iter().rev() {
            if let Some(window) = &file.auto_compact_window {
                top_level_window = Some(window);
                model_window = None;
            }
            if let Some(window) = file
                .model_settings
                .get(model_id)
                .and_then(|overrides| overrides.auto_compact_window.as_ref())
            {
                model_window = Some(window);
            }
        }
        model_window.or(top_level_window).and_then(positive_tokens)
    }
}

fn positive_tokens(setting: &serde_json::Value) -> Option<u64> {
    setting
        .as_f64()
        .filter(|tokens| *tokens >= 1.0)
        .map(|tokens| tokens as u64)
}

/// What identifies one version of a settings file; `None` stands for a file that is absent.
type FileStamp = Option<(SystemTime, u64)>;

struct CachedSettingsFile {
    stamp: FileStamp,
    file: Option<Arc<SettingsFile>>,
}

/// Remembers parsed settings files so the refresh every second re-reads only files that
/// changed.
#[derive(Default)]
pub(super) struct SettingsCache(HashMap<PathBuf, CachedSettingsFile>);

impl SettingsCache {
    pub(super) fn read_session_settings(
        &mut self,
        config_root: &Path,
        cwd: &Path,
    ) -> anyhow::Result<SessionSettings> {
        let mut files_by_precedence = Vec::new();
        for path in settings_paths_by_precedence(config_root, cwd) {
            if let Some(file) = self.read(path)? {
                files_by_precedence.push(file);
            }
        }
        Ok(SessionSettings {
            files_by_precedence,
        })
    }

    fn read(&mut self, path: PathBuf) -> anyhow::Result<Option<Arc<SettingsFile>>> {
        let stamp = stamp_of(&path)?;
        if let Some(cached) = self.0.get(&path).filter(|cached| cached.stamp == stamp) {
            return Ok(cached.file.clone());
        }
        let file = read_settings_file(&path)?.map(Arc::new);
        self.0.insert(
            path,
            CachedSettingsFile {
                stamp,
                file: file.clone(),
            },
        );
        Ok(file)
    }
}

fn stamp_of(path: &Path) -> anyhow::Result<FileStamp> {
    match std::fs::metadata(path) {
        Ok(metadata) => {
            let modified = metadata
                .modified()
                .with_context(|| format!("reading the modification time of {}", path.display()))?;
            Ok(Some((modified, metadata.len())))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

fn settings_paths_by_precedence(config_root: &Path, cwd: &Path) -> [PathBuf; 4] {
    let project_dir = cwd.join(".claude");
    [
        project_dir.join("settings.local.json"),
        project_dir.join("settings.json"),
        config_root.join("settings.local.json"),
        config_root.join("settings.json"),
    ]
}

fn read_settings_file(path: &Path) -> anyhow::Result<Option<SettingsFile>> {
    let Some(json) = read_to_string_if_present(path)? else {
        return Ok(None);
    };
    let file =
        serde_json::from_str(&json).with_context(|| format!("parsing {}", path.display()))?;
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPUS: &str = "claude-opus-5-5";

    struct Directories {
        config_root: tempfile::TempDir,
        project: tempfile::TempDir,
    }

    impl Directories {
        fn new() -> Self {
            let directories = Self {
                config_root: tempfile::tempdir().expect("config root"),
                project: tempfile::tempdir().expect("project"),
            };
            std::fs::create_dir_all(directories.project.path().join(".claude"))
                .expect("project settings dir");
            directories
        }

        fn write_user_settings(&self, json: &str) {
            std::fs::write(self.config_root.path().join("settings.json"), json)
                .expect("user settings");
        }

        fn write_project_settings(&self, file_name: &str, json: &str) {
            std::fs::write(self.project.path().join(".claude").join(file_name), json)
                .expect("project settings");
        }

        fn settings(&self) -> SessionSettings {
            SettingsCache::default()
                .read_session_settings(self.config_root.path(), self.project.path())
                .expect("read settings")
        }
    }

    #[test]
    fn user_settings_supply_the_model() {
        let directories = Directories::new();
        directories.write_user_settings(r#"{"model": "opus[1m]", "theme": "dark"}"#);

        assert_eq!(directories.settings().model(), Some("opus[1m]"));
    }

    #[test]
    fn project_local_settings_win() {
        let directories = Directories::new();
        directories.write_user_settings(r#"{"model": "opus"}"#);
        directories.write_project_settings("settings.json", r#"{"model": "sonnet"}"#);
        directories.write_project_settings("settings.local.json", r#"{"model": "sonnet[1m]"}"#);

        assert_eq!(directories.settings().model(), Some("sonnet[1m]"));
    }

    #[test]
    fn settings_without_a_model_fall_through() {
        let directories = Directories::new();
        directories.write_project_settings("settings.json", r#"{"permissions": {}}"#);

        assert_eq!(directories.settings().model(), None);
    }

    #[test]
    fn malformed_settings_are_an_error() {
        let directories = Directories::new();
        directories.write_project_settings("settings.json", "{not json");

        let error = SettingsCache::default()
            .read_session_settings(directories.config_root.path(), directories.project.path())
            .err()
            .expect("malformed settings");

        assert!(format!("{error:#}").contains("parsing"), "{error:#}");
    }

    #[test]
    fn per_model_auto_compact_window_wins_over_the_top_level_one() {
        let directories = Directories::new();
        directories.write_user_settings(
            r#"{"autoCompactWindow": 300000,
                "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 600000}}}"#,
        );

        assert_eq!(
            directories.settings().auto_compact_window_tokens(OPUS),
            Some(600_000)
        );
    }

    #[test]
    fn another_models_auto_compact_window_does_not_apply() {
        let directories = Directories::new();
        directories.write_user_settings(
            r#"{"modelSettings": {"claude-sonnet-5-5": {"autoCompactWindow": 1000000}}}"#,
        );

        assert_eq!(
            directories.settings().auto_compact_window_tokens(OPUS),
            None
        );
    }

    #[test]
    fn auto_per_model_window_leaves_the_window_unset_despite_a_top_level_one() {
        let directories = Directories::new();
        directories.write_user_settings(
            r#"{"autoCompactWindow": 300000,
                "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": "auto"}}}"#,
        );

        assert_eq!(
            directories.settings().auto_compact_window_tokens(OPUS),
            None
        );
    }

    #[test]
    fn project_top_level_window_drops_the_user_per_model_one() {
        let directories = Directories::new();
        directories.write_user_settings(
            r#"{"modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 1000000}}}"#,
        );
        directories.write_project_settings("settings.json", r#"{"autoCompactWindow": 500000}"#);

        assert_eq!(
            directories.settings().auto_compact_window_tokens(OPUS),
            Some(500_000)
        );
    }

    #[test]
    fn user_per_model_window_survives_project_settings_without_a_top_level_one() {
        let directories = Directories::new();
        directories.write_user_settings(
            r#"{"autoCompactWindow": 300000,
                "modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 1000000}}}"#,
        );
        directories.write_project_settings("settings.json", r#"{"permissions": {}}"#);

        assert_eq!(
            directories.settings().auto_compact_window_tokens(OPUS),
            Some(1_000_000)
        );
    }

    #[test]
    fn auto_top_level_window_leaves_the_window_unset() {
        let directories = Directories::new();
        directories.write_user_settings(r#"{"autoCompactWindow": "auto"}"#);

        assert_eq!(
            directories.settings().auto_compact_window_tokens(OPUS),
            None
        );
    }

    #[test]
    fn project_auto_compact_window_overrides_the_user_one() {
        let directories = Directories::new();
        directories.write_user_settings(r#"{"autoCompactWindow": 300000}"#);
        directories.write_project_settings("settings.json", r#"{"autoCompactWindow": 500000}"#);

        assert_eq!(
            directories.settings().auto_compact_window_tokens(OPUS),
            Some(500_000)
        );
    }

    #[test]
    fn an_unchanged_settings_file_is_not_read_again() {
        let directories = Directories::new();
        directories.write_user_settings(r#"{"model": "opus"}"#);
        let user_settings = directories.config_root.path().join("settings.json");
        let modified = std::fs::metadata(&user_settings)
            .and_then(|metadata| metadata.modified())
            .expect("modification time");
        let mut cache = SettingsCache::default();
        cache
            .read_session_settings(directories.config_root.path(), directories.project.path())
            .expect("first read");
        directories.write_user_settings(r#"{"model": "oops"}"#);
        std::fs::File::options()
            .write(true)
            .open(&user_settings)
            .and_then(|file| file.set_modified(modified))
            .expect("restore modification time");

        let settings = cache
            .read_session_settings(directories.config_root.path(), directories.project.path())
            .expect("second read");

        assert_eq!(settings.model(), Some("opus"));
    }

    #[test]
    fn a_changed_settings_file_is_read_again() {
        let directories = Directories::new();
        directories.write_user_settings(r#"{"model": "opus"}"#);
        let mut cache = SettingsCache::default();
        cache
            .read_session_settings(directories.config_root.path(), directories.project.path())
            .expect("first read");
        directories.write_user_settings(r#"{"model": "sonnet[1m]"}"#);

        let settings = cache
            .read_session_settings(directories.config_root.path(), directories.project.path())
            .expect("second read");

        assert_eq!(settings.model(), Some("sonnet[1m]"));
    }

    #[test]
    fn a_settings_file_created_after_it_was_missing_is_picked_up() {
        let directories = Directories::new();
        let mut cache = SettingsCache::default();
        cache
            .read_session_settings(directories.config_root.path(), directories.project.path())
            .expect("first read");
        directories.write_user_settings(r#"{"model": "opus"}"#);

        let settings = cache
            .read_session_settings(directories.config_root.path(), directories.project.path())
            .expect("second read");

        assert_eq!(settings.model(), Some("opus"));
    }

    fn write_file(directory: &tempfile::TempDir, content: &str) -> PathBuf {
        let path = directory.path().join("settings.json");
        std::fs::write(&path, content).expect("write settings");
        path
    }

    #[test]
    fn a_missing_settings_file_is_not_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");

        let file = read_settings_file(&directory.path().join("settings.json"));

        assert!(matches!(file, Ok(None)));
    }

    #[test]
    fn a_settings_file_with_only_unrelated_keys_is_read_with_nothing_set() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = write_file(&directory, r#"{"theme": "dark"}"#);

        let file = read_settings_file(&path)
            .expect("readable")
            .expect("file exists");

        assert_eq!(file.model, None);
        assert_eq!(file.auto_compact_window, None);
        assert!(file.model_settings.is_empty());
    }

    #[test]
    fn a_settings_file_with_only_some_known_keys_keeps_those() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = write_file(
            &directory,
            r#"{"model": "opus", "modelSettings": {"claude-opus-5-5": {}}}"#,
        );

        let file = read_settings_file(&path)
            .expect("readable")
            .expect("file exists");

        assert_eq!(file.model.as_deref(), Some("opus"));
        assert_eq!(file.auto_compact_window, None);
        assert!(file.model_settings.contains_key(OPUS));
    }

    #[test]
    fn a_malformed_settings_file_is_an_error_naming_the_file() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = write_file(&directory, "{not json");

        let error = read_settings_file(&path).err().expect("malformed");

        assert!(
            error.to_string().starts_with("parsing ")
                && error.to_string().ends_with("settings.json"),
            "{error:#}"
        );
    }

    #[test]
    fn a_settings_file_of_the_wrong_shape_is_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = write_file(&directory, r#"{"model": 5}"#);

        assert!(read_settings_file(&path).is_err());
    }

    #[test]
    fn an_unreadable_settings_file_is_an_error_naming_the_file() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("temp dir");
        let path = write_file(&directory, "{}");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000))
            .expect("make settings unreadable");

        let error = read_settings_file(&path).err().expect("unreadable");

        assert!(error.to_string().starts_with("reading "), "{error:#}");
    }
}
