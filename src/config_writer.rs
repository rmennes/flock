//! Writes a [`Config`] back to the config file, editing only the keys whose meaning changed so
//! the user's comments and layout survive. A key equal to its default is removed rather than
//! written.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

use crate::app::{Column, Panel};
use crate::command_line::join_command;
use crate::config::{Config, parse};
use crate::fs_util::{read_to_string_if_present, write_text_atomically};
use crate::named_choice::NamedChoice;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SaveOutcome {
    /// Where the previous file went when it could not be edited in place.
    pub backup: Option<PathBuf>,
}

struct Setting {
    table: Option<&'static str>,
    key: &'static str,
    /// `None` when the wanted value is the default, which the file leaves out.
    value: Option<Value>,
    is_unchanged: bool,
}

/// An unreadable-as-config file is copied to `<file>.bak` and replaced; a valid one is edited
/// in place.
pub(crate) fn save(path: &Path, config: &Config) -> anyhow::Result<SaveOutcome> {
    let existing_text = read_to_string_if_present(path)?;
    let (mut document, existing_config, backup) = match existing_text {
        None => (DocumentMut::new(), Config::default(), None),
        Some(text) => match editable_document(&text) {
            Some((document, existing_config)) => (document, existing_config, None),
            None => (DocumentMut::new(), Config::default(), Some(back_up(path)?)),
        },
    };
    for setting in settings(&existing_config, config) {
        apply(&mut document, setting);
    }
    write_text_atomically(path, &document.to_string())?;
    Ok(SaveOutcome { backup })
}

fn editable_document(text: &str) -> Option<(DocumentMut, Config)> {
    let config = parse(text).ok()?;
    let document = text.parse::<DocumentMut>().ok()?;
    Some((document, config))
}

fn back_up(path: &Path) -> anyhow::Result<PathBuf> {
    let mut backup_name = path
        .file_name()
        .context("config path has no file name")?
        .to_owned();
    backup_name.push(OsString::from(".bak"));
    let backup_path = path.with_file_name(backup_name);
    fs::copy(path, &backup_path)
        .with_context(|| format!("backing up {} to {}", path.display(), backup_path.display()))?;
    Ok(backup_path)
}

struct Configs<'a> {
    existing: &'a Config,
    wanted: &'a Config,
    defaults: Config,
}

impl Configs<'_> {
    fn top_level<T: PartialEq>(
        &self,
        key: &'static str,
        project: fn(&Config) -> T,
        encode: fn(T) -> Value,
    ) -> Setting {
        self.setting((None, key), project, encode)
    }

    fn setting<T: PartialEq>(
        &self,
        (table, key): (Option<&'static str>, &'static str),
        project: fn(&Config) -> T,
        encode: fn(T) -> Value,
    ) -> Setting {
        let wanted = project(self.wanted);
        Setting {
            table,
            key,
            is_unchanged: wanted == project(self.existing),
            value: (wanted != project(&self.defaults)).then(|| encode(wanted)),
        }
    }
}

fn settings(existing: &Config, wanted: &Config) -> Vec<Setting> {
    let configs = Configs {
        existing,
        wanted,
        defaults: Config::default(),
    };
    top_level_settings(&configs)
        .into_iter()
        .chain(view_table_settings(&configs))
        .chain(notify_settings(&configs))
        .chain(action_settings(&configs))
        .collect()
}

fn top_level_settings(configs: &Configs) -> Vec<Setting> {
    vec![
        configs.top_level("view", |config| config.view, |view| view.name().into()),
        configs.top_level("sort", |config| config.sort, |sort| sort.name().into()),
        configs.top_level("track_unread", |config| config.track_unread, Value::from),
        configs.top_level("track_cost", |config| config.track_cost, Value::from),
        configs.top_level(
            "hide_idle_after_mins",
            |config| config.hide_idle_after_mins,
            integer,
        ),
        configs.top_level("history_days", |config| config.history.days, integer),
        configs.top_level(
            "history_limit",
            |config| config.history.limit as u64,
            integer,
        ),
    ]
}

fn view_table_settings(configs: &Configs) -> Vec<Setting> {
    vec![
        configs.setting((Some("columns"), "show"), columns_turned_on, names),
        configs.setting((Some("columns"), "hide"), columns_turned_off, names),
        configs.setting((Some("panels"), "hide"), hidden_panels, names),
        configs.setting(
            (Some("detail"), "follow"),
            |config| config.follow_detail,
            Value::from,
        ),
    ]
}

fn notify_settings(configs: &Configs) -> Vec<Setting> {
    let table = Some("notify");
    vec![
        configs.setting(
            (table, "enabled"),
            |config| config.notify.enabled,
            Value::from,
        ),
        configs.setting((table, "on"), notified_states, names),
        configs.setting(
            (table, "after_secs"),
            |config| config.notify.after.as_secs(),
            integer,
        ),
        configs.setting((table, "bell"), |config| config.notify.bell, Value::from),
        configs.setting(
            (table, "command"),
            |config| join_command(&config.notify.command),
            Value::from,
        ),
    ]
}

fn action_settings(configs: &Configs) -> Vec<Setting> {
    let table = Some("actions");
    vec![
        configs.setting(
            (table, "allow_from_dashboard"),
            |config| config.allow_from_dashboard,
            Value::from,
        ),
        configs.setting((table, "open_command"), open_command_line, Value::from),
    ]
}

fn integer(number: u64) -> Value {
    i64::try_from(number).unwrap_or(i64::MAX).into()
}

fn names(names: Vec<&'static str>) -> Value {
    Value::Array(names.into_iter().collect::<Array>())
}

fn notified_states(config: &Config) -> Vec<&'static str> {
    config.notify.on.iter().map(|state| state.name()).collect()
}

fn open_command_line(config: &Config) -> String {
    config
        .open_command
        .as_ref()
        .map(|template| template.to_line())
        .unwrap_or_default()
}

/// Mirrors `parse_columns`: `show` lists the opt-in columns that are on.
fn columns_turned_on(config: &Config) -> Vec<&'static str> {
    let defaults = Config::default().columns;
    Column::ALL
        .iter()
        .filter(|&&column| config.columns.contains(column) && !defaults.contains(column))
        .map(|column| column.name())
        .collect()
}

/// Mirrors `parse_columns`: `hide` lists the default columns that are off.
fn columns_turned_off(config: &Config) -> Vec<&'static str> {
    let defaults = Config::default().columns;
    Column::ALL
        .iter()
        .filter(|&&column| !config.columns.contains(column) && defaults.contains(column))
        .map(|column| column.name())
        .collect()
}

fn hidden_panels(config: &Config) -> Vec<&'static str> {
    Panel::ALL
        .iter()
        .filter(|&&panel| !config.panels.is_visible(panel))
        .map(|panel| panel.name())
        .collect()
}

fn apply(document: &mut DocumentMut, setting: Setting) {
    match setting.value {
        None => remove_key(document, setting.table, setting.key),
        Some(_) if setting.is_unchanged => {}
        Some(value) => set_key(document, setting.table, setting.key, value),
    }
}

fn remove_key(document: &mut DocumentMut, table_name: Option<&str>, key: &str) {
    let Some(table_name) = table_name else {
        document.remove(key);
        return;
    };
    let Some(table) = document
        .get_mut(table_name)
        .and_then(Item::as_table_like_mut)
    else {
        return;
    };
    table.remove(key);
    if table.is_empty() {
        document.remove(table_name);
    }
}

fn set_key(document: &mut DocumentMut, table_name: Option<&str>, key: &str, value: Value) {
    let table: &mut dyn TableLike = match table_name {
        None => document.as_table_mut(),
        Some(name) => {
            let item = document.entry(name).or_insert_with(new_table_item);
            if !item.is_table_like() {
                *item = new_table_item();
            }
            match item.as_table_like_mut() {
                Some(table) => table,
                None => return,
            }
        }
    };
    let Some(existing) = table.get_mut(key) else {
        table.insert(key, Item::Value(value));
        return;
    };
    let mut value = value;
    if let Some(old_value) = existing.as_value() {
        *value.decor_mut() = old_value.decor().clone();
    }
    *existing = Item::Value(value);
}

fn new_table_item() -> Item {
    Item::Table(Table::new())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::actions::OpenCommandTemplate;
    use crate::app::{EnabledColumns, PanelVisibility, SortColumn, ViewMode};
    use crate::history::HistoryWindow;
    use crate::notify::{NotifyConfig, NotifyState};

    struct Fixture {
        _directory: tempfile::TempDir,
        path: PathBuf,
    }

    impl Fixture {
        fn with_file(text: Option<&str>) -> Self {
            let directory = tempfile::tempdir().expect("temp dir");
            let path = directory.path().join("lek").join("config.toml");
            if let Some(text) = text {
                fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
                fs::write(&path, text).expect("write config");
            }
            Self {
                _directory: directory,
                path,
            }
        }

        fn text(&self) -> String {
            fs::read_to_string(&self.path).expect("config file")
        }
    }

    fn busy_config() -> Config {
        Config {
            history: HistoryWindow { days: 30, limit: 5 },
            hide_idle_after_mins: 45,
            view: ViewMode::Project,
            sort: SortColumn::Cost,
            columns: EnabledColumns::with_changes(
                &[Column::Repository],
                &[Column::Directory, Column::Host],
            ),
            panels: PanelVisibility::with_hidden(&[Panel::Usage, Panel::Detail]),
            notify: NotifyConfig {
                enabled: true,
                on: vec![NotifyState::Finished, NotifyState::Error],
                after: Duration::from_secs(3),
                bell: true,
                command: vec!["say".to_owned(), "it's {name}".to_owned(), String::new()],
            },
            track_unread: true,
            track_cost: true,
            follow_detail: true,
            allow_from_dashboard: true,
            open_command: Some(
                OpenCommandTemplate::parse("code '--user-data-dir=/a b' {dir}").expect("valid"),
            ),
        }
    }

    fn sample_configs() -> Vec<Config> {
        let quiet_notifications = Config {
            notify: NotifyConfig {
                on: Vec::new(),
                ..NotifyConfig::default()
            },
            ..Config::default()
        };
        let only_repository_column = Config {
            columns: EnabledColumns::with_changes(&[Column::Repository], &[]),
            ..Config::default()
        };
        let everything_hidden = Config {
            columns: EnabledColumns::with_changes(&[], Column::ALL),
            panels: PanelVisibility::with_hidden(Panel::ALL),
            ..Config::default()
        };
        vec![
            Config::default(),
            busy_config(),
            quiet_notifications,
            only_repository_column,
            everything_hidden,
        ]
    }

    #[test]
    fn saving_then_loading_returns_the_same_config() {
        for config in sample_configs() {
            let fixture = Fixture::with_file(None);

            save(&fixture.path, &config).expect("saves");

            assert_eq!(parse(&fixture.text()).expect("parses"), config);
        }
    }

    #[test]
    fn saving_over_an_existing_file_returns_the_same_config() {
        for config in sample_configs() {
            let fixture = Fixture::with_file(Some("view = \"flat\"\n[notify]\nbell = true\n"));

            save(&fixture.path, &config).expect("saves");

            assert_eq!(parse(&fixture.text()).expect("parses"), config);
        }
    }

    #[test]
    fn the_default_config_writes_no_keys() {
        let fixture = Fixture::with_file(None);

        save(&fixture.path, &Config::default()).expect("saves");

        assert_eq!(fixture.text(), "");
    }

    #[test]
    fn a_missing_file_and_its_directory_are_created_without_a_backup() {
        let fixture = Fixture::with_file(None);

        let outcome = save(&fixture.path, &busy_config()).expect("saves");

        assert_eq!(outcome.backup, None);
        assert!(fixture.path.is_file());
    }

    #[test]
    fn saving_keeps_comments_on_untouched_keys() {
        let fixture = Fixture::with_file(Some(
            "# my lek setup\nview = \"flat\" # I like it flat\n\n[notify]\n# loud please\nbell = true\n",
        ));
        let mut config = parse(&fixture.text()).expect("parses");
        config.track_cost = true;

        save(&fixture.path, &config).expect("saves");

        let text = fixture.text();
        assert!(text.contains("# my lek setup\n"), "{text}");
        assert!(
            text.contains("view = \"flat\" # I like it flat\n"),
            "{text}"
        );
        assert!(text.contains("# loud please\nbell = true\n"), "{text}");
        assert!(text.contains("track_cost = true"), "{text}");
    }

    #[test]
    fn a_changed_value_keeps_its_trailing_comment() {
        let fixture = Fixture::with_file(Some("view = \"flat\" # I like it flat\n"));
        let mut config = parse(&fixture.text()).expect("parses");
        config.view = ViewMode::Host;

        save(&fixture.path, &config).expect("saves");

        assert!(
            fixture.text().contains("view = \"host\" # I like it flat"),
            "{}",
            fixture.text()
        );
    }

    #[test]
    fn saving_an_unchanged_config_leaves_the_file_byte_identical() {
        let original = "view   =   'flat'\ntrack_cost = true\n\n[columns]\nhide = [ \"dir\" ,\"host\" ]\n\n[notify]\ncommand = \"say   hi\"\n";
        let fixture = Fixture::with_file(Some(original));
        let config = parse(original).expect("parses");

        save(&fixture.path, &config).expect("saves");

        assert_eq!(fixture.text(), original);
    }

    #[test]
    fn a_value_equal_to_the_default_is_removed() {
        let fixture = Fixture::with_file(Some("sort = \"age\"\nview = \"flat\"\n"));
        let mut config = parse(&fixture.text()).expect("parses");
        config.sort = SortColumn::default();

        save(&fixture.path, &config).expect("saves");

        assert_eq!(fixture.text(), "view = \"flat\"\n");
    }

    #[test]
    fn turning_detail_following_off_removes_it_from_the_file() {
        let fixture = Fixture::with_file(Some("[detail]\nfollow = true\n"));
        let mut config = parse(&fixture.text()).expect("parses");
        config.follow_detail = false;

        save(&fixture.path, &config).expect("saves");

        assert_eq!(fixture.text(), "");
    }

    #[test]
    fn a_table_left_empty_is_removed() {
        let fixture =
            Fixture::with_file(Some("# keep\nview = \"flat\"\n\n[notify]\nbell = true\n"));
        let mut config = parse(&fixture.text()).expect("parses");
        config.notify.bell = false;

        save(&fixture.path, &config).expect("saves");

        let text = fixture.text();
        assert!(!text.contains("notify"), "{text}");
        assert!(text.contains("# keep"), "{text}");
    }

    #[test]
    fn an_invalid_file_is_backed_up_before_being_replaced() {
        let invalid = "view = \"forest\"\n";
        let fixture = Fixture::with_file(Some(invalid));

        let outcome = save(&fixture.path, &busy_config()).expect("saves");

        let backup = outcome.backup.expect("a backup");
        assert_eq!(backup.file_name().expect("name"), "config.toml.bak");
        assert_eq!(fs::read_to_string(backup).expect("backup"), invalid);
        assert_eq!(parse(&fixture.text()).expect("parses"), busy_config());
    }

    #[test]
    fn a_file_that_is_not_toml_is_backed_up_too() {
        let fixture = Fixture::with_file(Some("this is = = not toml\n"));

        let outcome = save(&fixture.path, &Config::default()).expect("saves");

        assert!(outcome.backup.is_some());
    }

    #[test]
    fn a_new_backup_overwrites_an_old_one() {
        let fixture = Fixture::with_file(Some("view = \"forest\"\n"));
        let backup_path = fixture.path.with_file_name("config.toml.bak");
        fs::write(&backup_path, "old backup").expect("write old backup");

        save(&fixture.path, &Config::default()).expect("saves");

        assert_eq!(
            fs::read_to_string(backup_path).expect("backup"),
            "view = \"forest\"\n"
        );
    }

    #[test]
    fn saving_a_valid_file_makes_no_backup() {
        let fixture = Fixture::with_file(Some("view = \"flat\"\n"));

        let outcome = save(&fixture.path, &busy_config()).expect("saves");

        assert_eq!(outcome.backup, None);
        assert!(!fixture.path.with_file_name("config.toml.bak").exists());
    }

    #[test]
    fn saving_leaves_no_temporary_file_behind() {
        let fixture = Fixture::with_file(Some("view = \"flat\"\n"));

        save(&fixture.path, &busy_config()).expect("saves");

        let entries = fs::read_dir(fixture.path.parent().expect("parent"))
            .expect("list")
            .count();
        assert_eq!(entries, 1);
    }

    #[test]
    fn dotted_keys_in_the_existing_file_are_edited_in_place() {
        let fixture = Fixture::with_file(Some("columns.hide = [\"dir\"]\n"));
        let mut config = parse(&fixture.text()).expect("parses");
        config.columns = EnabledColumns::with_changes(&[], &[Column::Host]);

        save(&fixture.path, &config).expect("saves");

        assert_eq!(parse(&fixture.text()).expect("parses"), config);
    }
}
