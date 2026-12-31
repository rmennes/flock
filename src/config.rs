//! The optional config file, `$XDG_CONFIG_HOME/lek/config.toml` or `~/.config/lek/config.toml`.
//! lek reads it at startup and rewrites it from the settings overlay (`config_writer`). Unknown keys are rejected so a typo is reported instead of ignored.
//!
//! Top-level keys choose the starting view and sort and the history window; the `[columns]`,
//! `[panels]`, `[detail]`, `[notify]` and `[actions]` tables cover the rest. See docs/configuration.md
//! for every key.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};
use serde::Deserialize;

use crate::actions::OpenCommandTemplate;
use crate::app::{Column, EnabledColumns, Panel, PanelVisibility, SortColumn, SortOrder, ViewMode};
use crate::command_line::split_command;
use crate::fs_util::read_to_string_if_present;
use crate::history::HistoryWindow;
use crate::named_choice::NamedChoice;
use crate::notify::{NotifyConfig, NotifyState};
use crate::xdg;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub history: HistoryWindow,
    /// Zero hides nothing.
    pub hide_idle_after_mins: u64,
    pub view: ViewMode,
    pub sort: SortColumn,
    pub columns: EnabledColumns,
    pub panels: PanelVisibility,
    pub notify: NotifyConfig,
    pub track_unread: bool,
    pub track_cost: bool,
    pub follow_detail: bool,
    pub allow_from_dashboard: bool,
    pub open_command: Option<OpenCommandTemplate>,
}

impl Config {
    pub fn sort_order(&self) -> SortOrder {
        SortOrder::by(self.sort)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    view: Option<String>,
    sort: Option<String>,
    #[serde(default)]
    columns: ColumnsTable,
    #[serde(default)]
    panels: PanelsTable,
    #[serde(default)]
    notify: NotifyTable,
    #[serde(default)]
    track_unread: bool,
    #[serde(default)]
    track_cost: bool,
    #[serde(default)]
    actions: ActionsTable,
    #[serde(default)]
    detail: DetailTable,
    #[serde(default)]
    hide_idle_after_mins: u64,
    history_days: Option<u64>,
    history_limit: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionsTable {
    #[serde(default)]
    allow_from_dashboard: bool,
    open_command: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct DetailTable {
    #[serde(default)]
    follow: bool,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnsTable {
    #[serde(default)]
    show: Vec<String>,
    #[serde(default)]
    hide: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PanelsTable {
    #[serde(default)]
    hide: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct NotifyTable {
    #[serde(default)]
    enabled: bool,
    on: Option<Vec<String>>,
    after_secs: Option<u64>,
    #[serde(default)]
    bell: bool,
    #[serde(default)]
    command: String,
}

/// Reads the config file. A missing file means the defaults; an unreadable or invalid one
/// is an error naming the offending key.
pub fn load() -> anyhow::Result<Config> {
    match default_path() {
        Some(path) => load_from(&path),
        None => Ok(Config::default()),
    }
}

pub(crate) fn default_path() -> Option<PathBuf> {
    config_path(env::var_os("XDG_CONFIG_HOME"), dirs::home_dir())
}

/// What the settings overlay starts from: the file's config, or the defaults plus the reason
/// the file could not be used.
pub(crate) struct EditableConfig {
    pub config: Config,
    pub load_error: Option<String>,
}

pub(crate) fn load_for_editing(path: &Path) -> EditableConfig {
    match load_from(path) {
        Ok(config) => EditableConfig {
            config,
            load_error: None,
        },
        Err(error) => EditableConfig {
            config: Config::default(),
            load_error: Some(format!("{error:#}")),
        },
    }
}

pub(crate) fn load_from(path: &Path) -> anyhow::Result<Config> {
    let Some(text) = read_to_string_if_present(path)? else {
        return Ok(Config::default());
    };
    parse(&text).with_context(|| format!("invalid config file {}", path.display()))
}

pub fn parse_view(name: &str) -> anyhow::Result<ViewMode> {
    parse_choice("view", name)
}

pub(crate) fn parse(text: &str) -> anyhow::Result<Config> {
    let file: ConfigFile = toml::from_str(text)?;
    let view = file.view.as_deref().map(parse_view).transpose()?;
    let sort = file
        .sort
        .as_deref()
        .map(|name| parse_choice("sort", name))
        .transpose()?;
    Ok(Config {
        view: view.unwrap_or_default(),
        sort: sort.unwrap_or_default(),
        columns: parse_columns(&file.columns)?,
        panels: parse_panels(&file.panels)?,
        history: parse_history_window(&file)?,
        notify: parse_notify(file.notify)?,
        track_unread: file.track_unread,
        track_cost: file.track_cost,
        hide_idle_after_mins: file.hide_idle_after_mins,
        follow_detail: file.detail.follow,
        allow_from_dashboard: file.actions.allow_from_dashboard,
        open_command: parse_open_command(&file.actions)?,
    })
}

fn parse_open_command(table: &ActionsTable) -> anyhow::Result<Option<OpenCommandTemplate>> {
    let Some(template) = table
        .open_command
        .as_deref()
        .filter(|template| !template.is_empty())
    else {
        return Ok(None);
    };
    let parsed =
        OpenCommandTemplate::parse(template).context("invalid value for `actions.open_command`")?;
    Ok(Some(parsed))
}

fn parse_history_window(file: &ConfigFile) -> anyhow::Result<HistoryWindow> {
    let defaults = HistoryWindow::default();
    let days = file.history_days.unwrap_or(defaults.days);
    let limit = file.history_limit.unwrap_or(defaults.limit);
    if days == 0 {
        bail!("`history_days` must be at least 1");
    }
    if limit == 0 {
        bail!("`history_limit` must be at least 1");
    }
    Ok(HistoryWindow { days, limit })
}

fn parse_columns(table: &ColumnsTable) -> anyhow::Result<EnabledColumns> {
    let shown = parse_choices::<Column>("columns.show", &table.show)?;
    let hidden = parse_choices::<Column>("columns.hide", &table.hide)?;
    if let Some(column) = hidden.iter().find(|column| column.is_always_shown()) {
        bail!(
            "column {:?} in `columns.hide` is always shown and cannot be hidden",
            column.name()
        );
    }
    if let Some(column) = shown.iter().find(|column| hidden.contains(column)) {
        bail!(
            "column {:?} is in both `columns.show` and `columns.hide`",
            column.name()
        );
    }
    Ok(EnabledColumns::with_changes(&shown, &hidden))
}

fn parse_panels(table: &PanelsTable) -> anyhow::Result<PanelVisibility> {
    let hidden: Vec<Panel> = parse_choices("panels.hide", &table.hide)?;
    Ok(PanelVisibility::with_hidden(&hidden))
}

fn parse_notify(table: NotifyTable) -> anyhow::Result<NotifyConfig> {
    let defaults = NotifyConfig::default();
    let on = match &table.on {
        Some(names) => parse_choices::<NotifyState>("notify.on", names)?,
        None => defaults.on,
    };
    let command = split_command(&table.command).context("invalid `notify.command`")?;
    Ok(NotifyConfig {
        enabled: table.enabled,
        on,
        after: table.after_secs.map_or(defaults.after, Duration::from_secs),
        bell: table.bell,
        command,
    })
}

fn parse_choices<T: NamedChoice>(key: &str, names: &[String]) -> anyhow::Result<Vec<T>> {
    names.iter().map(|name| parse_choice(key, name)).collect()
}

fn parse_choice<T: NamedChoice>(key: &str, name: &str) -> anyhow::Result<T> {
    T::from_name(name).with_context(|| {
        invalid_value_message(
            key,
            name,
            &T::ALL
                .iter()
                .map(|choice| choice.name())
                .collect::<Vec<_>>(),
        )
    })
}

fn invalid_value_message(key: &str, value: &str, allowed: &[&str]) -> String {
    format!(
        "invalid value {value:?} for `{key}`, expected one of: {}",
        allowed.join(", ")
    )
}

fn config_path(xdg_config_home: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    xdg::lek_directory(xdg_config_home, home, &[".config"])
        .map(|directory| directory.join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn error_message(text: &str) -> String {
        format!("{:#}", parse(text).expect_err("config is rejected"))
    }

    #[test]
    fn history_defaults_to_seven_days_and_a_hundred_sessions() {
        let config = parse("").expect("empty config parses");

        assert_eq!(
            config.history,
            HistoryWindow {
                days: 7,
                limit: 100
            }
        );
    }

    #[test]
    fn history_days_and_limit_can_be_set() {
        let config = parse("history_days = 30\nhistory_limit = 20\n").expect("config parses");

        assert_eq!(
            config.history,
            HistoryWindow {
                days: 30,
                limit: 20
            }
        );
    }

    #[test]
    fn a_zero_history_window_names_the_key() {
        for key in ["history_days", "history_limit"] {
            let message = error_message(&format!("{key} = 0"));

            assert!(message.contains(&format!("`{key}`")), "{message}");
        }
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
    fn columns_turns_on_opt_in_columns_and_hides_others() {
        let config = parse("[columns]\nshow = [\"repo\"]\nhide = [\"dir\", \"host\"]\n")
            .expect("config parses");

        assert_eq!(
            config.columns,
            EnabledColumns::with_changes(&[Column::Repository], &[Column::Directory, Column::Host])
        );
    }

    #[test]
    fn without_columns_the_default_columns_are_enabled() {
        let config = parse("view = \"flat\"").expect("config parses");

        assert_eq!(config.columns, EnabledColumns::default());
    }

    #[test]
    fn an_unknown_column_names_the_key_and_the_choices() {
        let message = error_message("[columns]\nhide = [\"speed\"]");

        assert!(message.contains("`columns.hide`"), "{message}");
        assert!(
            message.contains("state, name, agent, repo, dir"),
            "{message}"
        );
    }

    #[test]
    fn state_and_name_cannot_be_hidden() {
        for column in ["state", "name"] {
            let message = error_message(&format!("[columns]\nhide = [\"{column}\"]"));

            assert!(message.contains("cannot be hidden"), "{message}");
            assert!(message.contains(column), "{message}");
        }
    }

    #[test]
    fn a_column_both_shown_and_hidden_is_rejected() {
        let message = error_message("[columns]\nshow = [\"repo\"]\nhide = [\"repo\"]");

        assert!(
            message.contains("both `columns.show` and `columns.hide`"),
            "{message}"
        );
    }

    #[test]
    fn the_detail_view_follows_only_when_configured_to() {
        assert!(!parse("").expect("parses").follow_detail);
        assert!(
            parse("[detail]\nfollow = true")
                .expect("parses")
                .follow_detail
        );
    }

    #[test]
    fn open_command_is_unset_by_default_and_when_empty() {
        assert_eq!(parse("").expect("parses").open_command, None);
        let config = parse("[actions]\nopen_command = \"\"").expect("parses");

        assert_eq!(config.open_command, None);
    }

    #[test]
    fn open_command_is_parsed_from_the_actions_table() {
        let config = parse("[actions]\nopen_command = \"goland {dir}\"").expect("parses");

        assert_eq!(
            config.open_command,
            Some(OpenCommandTemplate::parse("goland {dir}").expect("valid"))
        );
    }

    #[test]
    fn an_open_command_with_an_unterminated_quote_names_the_key() {
        let message = error_message("[actions]\nopen_command = \"code 'oops {dir}\"");

        assert!(message.contains("open_command"), "{message}");
        assert!(message.contains("unterminated quote"), "{message}");
    }

    #[test]
    fn an_open_command_without_the_placeholder_names_the_key() {
        let message = error_message("[actions]\nopen_command = \"goland\"");

        assert!(message.contains("`actions.open_command`"), "{message}");
        assert!(message.contains("{dir}"), "{message}");
    }

    #[test]
    fn an_unknown_key_under_columns_is_named() {
        let message = error_message("[columns]\nwidth = 3");

        assert!(message.contains("width"), "{message}");
    }

    #[test]
    fn without_panels_every_panel_is_visible() {
        let config = parse("view = \"flat\"").expect("config parses");

        assert_eq!(config.panels, PanelVisibility::default());
    }

    #[test]
    fn panels_hide_starts_the_listed_panels_hidden() {
        let config = parse("[panels]\nhide = [\"usage\", \"detail\"]").expect("config parses");

        assert_eq!(
            config.panels,
            PanelVisibility::with_hidden(&[Panel::Usage, Panel::Detail])
        );
    }

    #[test]
    fn an_unknown_panel_names_the_key_and_the_choices() {
        let message = error_message("[panels]\nhide = [\"table\"]");

        assert!(message.contains("`panels.hide`"), "{message}");
        assert!(message.contains("table"), "{message}");
        assert!(message.contains("usage, context, detail"), "{message}");
    }

    #[test]
    fn an_unknown_key_under_panels_is_named() {
        let message = error_message("[panels]\nshow = [\"usage\"]");

        assert!(message.contains("show"), "{message}");
    }

    #[test]
    fn notifications_are_off_by_default_and_cover_the_states_that_need_you() {
        let config = parse("").expect("empty config parses");

        assert_eq!(config.notify, NotifyConfig::default());
        assert!(!config.notify.enabled);
        assert_eq!(
            config.notify.on,
            [
                NotifyState::Permission,
                NotifyState::Plan,
                NotifyState::Answer,
                NotifyState::Error
            ]
        );
    }

    #[test]
    fn the_notify_table_sets_every_option() {
        let config = parse(
            "[notify]\nenabled = true\non = [\"finished\"]\nafter_secs = 3\nbell = true\ncommand = \"say {name}\"",
        )
        .expect("config parses");

        assert_eq!(
            config.notify,
            NotifyConfig {
                enabled: true,
                on: vec![NotifyState::Finished],
                after: Duration::from_secs(3),
                bell: true,
                command: vec!["say".to_owned(), "{name}".to_owned()],
            }
        );
    }

    #[test]
    fn an_unknown_notify_state_names_the_key_and_the_choices() {
        let message = error_message("[notify]\non = [\"sound\"]");

        assert!(message.contains("`notify.on`"), "{message}");
        assert!(
            message.contains("permission, plan, answer, error, finished"),
            "{message}"
        );
    }

    #[test]
    fn a_notify_command_with_an_unterminated_quote_names_the_key() {
        let message = error_message("[notify]\ncommand = \"say 'oops\"");

        assert!(message.contains("`notify.command`"), "{message}");
    }

    #[test]
    fn an_unknown_key_under_notify_is_named() {
        let message = error_message("[notify]\nsound = true");

        assert!(message.contains("sound"), "{message}");
    }

    #[test]
    fn unread_tracking_is_off_by_default() {
        assert!(!parse("").expect("empty config parses").track_unread);
    }

    #[test]
    fn track_unread_turns_unread_tracking_on() {
        assert!(
            parse("track_unread = true")
                .expect("config parses")
                .track_unread
        );
    }

    #[test]
    fn track_unread_must_be_a_boolean() {
        let message = error_message("track_unread = \"yes\"");

        assert!(message.contains("track_unread"), "{message}");
    }

    #[test]
    fn idle_sessions_are_never_hidden_by_default() {
        assert_eq!(parse("").expect("parses").hide_idle_after_mins, 0);
    }

    #[test]
    fn hide_idle_after_mins_sets_how_long_an_idle_session_stays() {
        let config = parse("hide_idle_after_mins = 30").expect("parses");

        assert_eq!(config.hide_idle_after_mins, 30);
    }

    #[test]
    fn cost_tracking_is_off_by_default() {
        assert!(!parse("").expect("empty config parses").track_cost);
    }

    #[test]
    fn track_cost_turns_cost_tracking_on() {
        assert!(
            parse("track_cost = true")
                .expect("config parses")
                .track_cost
        );
    }

    #[test]
    fn track_cost_must_be_a_boolean() {
        let message = error_message("track_cost = \"yes\"");

        assert!(message.contains("track_cost"), "{message}");
    }

    #[test]
    fn answering_prompts_from_the_dashboard_is_off_by_default() {
        assert!(!parse("").expect("empty config parses").allow_from_dashboard);
    }

    #[test]
    fn allow_from_dashboard_turns_prompt_answers_on() {
        let config = parse("[actions]\nallow_from_dashboard = true").expect("config parses");

        assert!(config.allow_from_dashboard);
    }

    #[test]
    fn allow_from_dashboard_must_be_a_boolean() {
        let message = error_message("[actions]\nallow_from_dashboard = \"yes\"");

        assert!(message.contains("allow_from_dashboard"), "{message}");
    }

    #[test]
    fn an_unknown_key_under_actions_is_named() {
        let message = error_message("[actions]\nconfirm = true");

        assert!(message.contains("confirm"), "{message}");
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
    fn loading_for_editing_reports_an_invalid_file_and_falls_back_to_the_defaults() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("config.toml");
        fs::write(&path, "view = \"forest\"").expect("write config");

        let editable = load_for_editing(&path);

        assert_eq!(editable.config, Config::default());
        assert!(editable.load_error.expect("an error").contains("forest"));
    }

    #[test]
    fn loading_for_editing_a_missing_file_is_the_defaults_without_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");

        let editable = load_for_editing(&directory.path().join("config.toml"));

        assert_eq!(editable.config, Config::default());
        assert_eq!(editable.load_error, None);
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

        assert_eq!(path, Some(PathBuf::from("/xdg/lek/config.toml")));
    }

    #[test]
    fn a_relative_xdg_config_home_is_ignored() {
        let path = config_path(Some("xdg".into()), Some(PathBuf::from("/home/dev")));

        assert_eq!(
            path,
            Some(PathBuf::from("/home/dev/.config/lek/config.toml"))
        );
    }

    #[test]
    fn an_unknown_column_in_show_names_that_key() {
        let message = error_message("[columns]\nshow = [\"speed\"]");

        assert!(message.contains("`columns.show`"), "{message}");
    }

    #[test]
    fn an_unknown_sort_column_lists_the_allowed_choices() {
        let message = error_message("sort = \"speed\"");

        assert!(message.contains("expected one of:"), "{message}");
        for choice in SortColumn::ALL.iter().map(|choice| choice.name()) {
            assert!(message.contains(choice), "{message}");
        }
    }

    #[test]
    fn an_unknown_view_lists_the_allowed_choices() {
        let message = error_message("view = \"forest\"");

        for choice in ViewMode::ALL.iter().map(|choice| choice.name()) {
            assert!(message.contains(choice), "{message}");
        }
    }

    #[test]
    fn an_unknown_panel_lists_every_panel() {
        let message = error_message("[panels]\nhide = [\"sidebar\"]");

        for choice in Panel::ALL.iter().map(|choice| choice.name()) {
            assert!(message.contains(choice), "{message}");
        }
    }

    #[test]
    fn notify_after_secs_sets_the_delay() {
        let config = parse("[notify]\nafter_secs = 90").expect("config parses");

        assert_eq!(config.notify.after, Duration::from_secs(90));
    }

    #[test]
    fn an_empty_notify_on_list_notifies_for_no_state() {
        let config = parse("[notify]\non = []").expect("config parses");

        assert!(config.notify.on.is_empty());
    }

    #[test]
    fn only_the_history_days_can_be_set_while_the_limit_keeps_its_default() {
        let config = parse("history_days = 30").expect("config parses");

        assert_eq!(config.history.days, 30);
        assert_eq!(config.history.limit, HistoryWindow::default().limit);
    }

    #[test]
    fn a_negative_history_limit_is_rejected() {
        let message = error_message("history_limit = -1");

        assert!(message.contains("history_limit"), "{message}");
    }

    #[test]
    fn without_xdg_config_home_or_home_there_is_no_path() {
        assert_eq!(config_path(None, None), None);
    }

    #[test]
    fn without_xdg_config_home_the_path_is_under_dot_config() {
        let path = config_path(None, Some(PathBuf::from("/home/dev")));

        assert_eq!(
            path,
            Some(PathBuf::from("/home/dev/.config/lek/config.toml"))
        );
    }
}
