//! The optional config file, `$XDG_CONFIG_HOME/flock/config.toml` or
//! `~/.config/flock/config.toml`, with the view and sort column to start in. flock only
//! reads it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use anyhow::Context;
use serde::Deserialize;

use crate::app::{SortColumn, SortOrder, ViewMode};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Config {
    pub view: ViewMode,
    pub sort: SortColumn,
}

impl Config {
    pub fn sort_order(self) -> SortOrder {
        SortOrder::by(self.sort)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    view: Option<String>,
    sort: Option<String>,
}

/// Reads the config file. A missing file means the defaults; an unreadable or invalid one
/// is an error naming the offending key.
pub fn load() -> anyhow::Result<Config> {
    match config_path(env::var_os("XDG_CONFIG_HOME"), dirs::home_dir()) {
        Some(path) => load_from(&path),
        None => Ok(Config::default()),
    }
}

pub fn load_from(path: &Path) -> anyhow::Result<Config> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    parse(&text).with_context(|| format!("invalid config file {}", path.display()))
}

pub fn parse_view(name: &str) -> anyhow::Result<ViewMode> {
    ViewMode::from_name(name)
        .with_context(|| invalid_value_message("view", name, &ViewMode::ALL.map(ViewMode::name)))
}

fn parse(text: &str) -> anyhow::Result<Config> {
    let file: ConfigFile = toml::from_str(text)?;
    let view = file.view.as_deref().map(parse_view).transpose()?;
    let sort = file.sort.as_deref().map(parse_sort).transpose()?;
    Ok(Config {
        view: view.unwrap_or_default(),
        sort: sort.unwrap_or_default(),
    })
}

fn parse_sort(name: &str) -> anyhow::Result<SortColumn> {
    SortColumn::from_name(name).with_context(|| {
        invalid_value_message("sort", name, &SortColumn::ALL.map(SortColumn::name))
    })
}

fn invalid_value_message(key: &str, value: &str, allowed: &[&str]) -> String {
    format!(
        "invalid value {value:?} for `{key}`, expected one of: {}",
        allowed.join(", ")
    )
}

/// `$XDG_CONFIG_HOME` counts only when absolute, as the XDG base directory spec requires.
fn config_path(xdg_config_home: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    let config_home = xdg_config_home
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| home.join(".config")))?;
    Some(config_home.join("flock").join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error_message(text: &str) -> String {
        format!("{:#}", parse(text).expect_err("config is rejected"))
    }

    #[test]
    fn an_empty_file_means_tree_view_sorted_by_attention() {
        let config = parse("").expect("empty config parses");

        assert_eq!(config.view, ViewMode::Tree);
        assert_eq!(config.sort_order(), SortOrder::default());
    }

    #[test]
    fn a_missing_file_means_the_defaults() {
        let directory = tempfile::tempdir().expect("temp dir");

        let config = load_from(&directory.path().join("config.toml")).expect("defaults");

        assert_eq!(config, Config::default());
    }

    #[test]
    fn both_keys_set_the_view_and_sort_column() {
        let config = parse("view = \"project\"\nsort = \"cost\"\n").expect("config parses");

        assert_eq!(config.view, ViewMode::Project);
        assert_eq!(config.sort_order(), SortOrder::by(SortColumn::Cost));
    }

    #[test]
    fn an_unknown_view_names_the_key_and_the_choices() {
        let message = error_message("view = \"forest\"");

        assert!(message.contains("`view`"), "{message}");
        assert!(message.contains("flat, tree, project, host"), "{message}");
    }

    #[test]
    fn an_unknown_sort_column_names_the_key() {
        let message = error_message("sort = \"speed\"");

        assert!(message.contains("`sort`"), "{message}");
        assert!(message.contains("attention, name, age"), "{message}");
    }

    #[test]
    fn an_unknown_key_is_named() {
        let message = error_message("theme = \"dark\"");

        assert!(message.contains("theme"), "{message}");
    }

    #[test]
    fn a_value_of_the_wrong_type_names_the_key() {
        let message = error_message("view = 3");

        assert!(message.contains("view"), "{message}");
    }

    #[test]
    fn an_invalid_file_names_its_path() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("config.toml");
        fs::write(&path, "view = \"forest\"").expect("write config");

        let message = format!("{:#}", load_from(&path).expect_err("config is rejected"));

        assert!(message.contains(&path.display().to_string()), "{message}");
    }

    #[test]
    fn xdg_config_home_wins_over_home() {
        let path = config_path(Some("/xdg".into()), Some(PathBuf::from("/home/dev")));

        assert_eq!(path, Some(PathBuf::from("/xdg/flock/config.toml")));
    }

    #[test]
    fn a_relative_xdg_config_home_is_ignored() {
        let path = config_path(Some("xdg".into()), Some(PathBuf::from("/home/dev")));

        assert_eq!(
            path,
            Some(PathBuf::from("/home/dev/.config/flock/config.toml"))
        );
    }
}
