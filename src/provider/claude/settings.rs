use std::io;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Deserialize;

#[derive(Deserialize)]
struct ModelSetting {
    model: Option<String>,
}

/// The `model` a session runs with according to Claude Code's settings files, such as
/// `opus[1m]`. Project settings win over user settings, and local files over shared ones.
pub fn configured_model(config_root: &Path, cwd: &Path) -> anyhow::Result<Option<String>> {
    for path in settings_paths_by_precedence(config_root, cwd) {
        if let Some(model) = read_model_setting(&path)? {
            return Ok(Some(model));
        }
    }
    Ok(None)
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

fn read_model_setting(path: &Path) -> anyhow::Result<Option<String>> {
    let json = match std::fs::read_to_string(path) {
        Ok(json) => json,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    let setting: ModelSetting =
        serde_json::from_str(&json).with_context(|| format!("parsing {}", path.display()))?;
    Ok(setting.model.filter(|model| !model.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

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

        fn configured_model(&self) -> anyhow::Result<Option<String>> {
            configured_model(self.config_root.path(), self.project.path())
        }
    }

    #[test]
    fn user_settings_supply_the_model() {
        let directories = Directories::new();
        directories.write_user_settings(r#"{"model": "opus[1m]", "theme": "dark"}"#);

        assert_eq!(
            directories
                .configured_model()
                .expect("read settings")
                .as_deref(),
            Some("opus[1m]")
        );
    }

    #[test]
    fn project_local_settings_win() {
        let directories = Directories::new();
        directories.write_user_settings(r#"{"model": "opus"}"#);
        directories.write_project_settings("settings.json", r#"{"model": "sonnet"}"#);
        directories.write_project_settings("settings.local.json", r#"{"model": "sonnet[1m]"}"#);

        assert_eq!(
            directories
                .configured_model()
                .expect("read settings")
                .as_deref(),
            Some("sonnet[1m]")
        );
    }

    #[test]
    fn settings_without_a_model_fall_through() {
        let directories = Directories::new();
        directories.write_project_settings("settings.json", r#"{"permissions": {}}"#);

        assert_eq!(directories.configured_model().expect("read settings"), None);
    }

    #[test]
    fn malformed_settings_are_an_error() {
        let directories = Directories::new();
        directories.write_project_settings("settings.json", "{not json");

        let error = directories
            .configured_model()
            .expect_err("malformed settings");

        assert!(format!("{error:#}").contains("parsing"), "{error:#}");
    }
}
