use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use crossterm::event::KeyCode;
use tempfile::TempDir;

use super::rows::SettingRow;
use crate::app::tests::{app_with, ctrl, press, session, type_text};
use crate::app::{App, Column, Panel, RowView, SettingsView, ValueView, ViewMode};

struct Fixture {
    app: App,
    directory: TempDir,
}

impl Fixture {
    fn without_a_file() -> Self {
        Self::with_file(None)
    }

    fn with_file(text: Option<&str>) -> Self {
        let directory = tempfile::tempdir().expect("temp dir");
        if let Some(text) = text {
            fs::write(directory.path().join("config.toml"), text).expect("write config");
        }
        let mut app = app_with(vec![session("a")]);
        app.open_settings_at(Some(directory.path().join("config.toml")));
        assert!(app.is_settings_open());
        Self { app, directory }
    }

    fn config_path(&self) -> PathBuf {
        self.directory.path().join("config.toml")
    }

    fn key(&mut self, code: KeyCode) {
        self.app.handle_key(press(code));
    }

    fn typed(&mut self, text: &str) {
        type_text(&mut self.app, text);
    }

    fn select(&mut self, row: SettingRow) {
        let target = SettingRow::ALL
            .iter()
            .position(|&candidate| candidate == row)
            .expect("known row");
        for _ in 0..SettingRow::ALL.len() {
            self.key(KeyCode::Char('k'));
        }
        for _ in 0..target {
            self.key(KeyCode::Char('j'));
        }
    }

    fn view(&self) -> SettingsView {
        self.app.settings_view().expect("settings are open")
    }

    fn row(&self, label: &str) -> RowView {
        self.view()
            .rows
            .into_iter()
            .find(|row| row.label == label)
            .unwrap_or_else(|| panic!("no row {label}"))
    }

    fn value(&self, label: &str) -> String {
        match self.row(label).value {
            ValueView::Plain(text) | ValueView::Editing { text, .. } => text,
        }
    }

    fn draft_config(&self) -> crate::config::Config {
        self.app
            .settings()
            .expect("settings are open")
            .draft
            .config()
            .clone()
    }

    fn start_typing_over(&mut self, row: SettingRow) {
        self.select(row);
        self.key(KeyCode::Enter);
        self.app.handle_key(ctrl('u'));
    }

    fn reopen(&mut self) {
        self.app.open_settings_at(Some(self.config_path()));
    }
}

#[test]
fn opening_shows_the_saved_values_rather_than_the_live_state() {
    let mut fixture = Fixture::with_file(Some("view = \"flat\"\nhistory_days = 30\n"));
    fixture.app = fixture.app.with_view(ViewMode::Host);
    fixture.reopen();

    assert_eq!(fixture.value("view"), "flat");
    assert_eq!(fixture.value("history_days"), "30");
}

#[test]
fn settings_do_not_open_while_typing_a_search() {
    let mut app = app_with(vec![session("a")]);
    app.handle_key(press(KeyCode::Char('/')));

    app.open_settings_at(None);

    assert!(!app.is_settings_open());
}

#[test]
fn a_choice_row_cycles_with_h_and_l_and_wraps() {
    let mut fixture = Fixture::without_a_file();
    fixture.select(SettingRow::View);

    fixture.key(KeyCode::Char('h'));
    assert_eq!(fixture.value("view"), "flat");
    fixture.key(KeyCode::Char('h'));
    assert_eq!(fixture.value("view"), "host");
    fixture.key(KeyCode::Right);
    assert_eq!(fixture.value("view"), "flat");
}

#[test]
fn a_switch_row_flips_with_space() {
    let mut fixture = Fixture::without_a_file();
    fixture.select(SettingRow::TrackCost);

    fixture.key(KeyCode::Char(' '));
    assert_eq!(fixture.value("track_cost"), "on");
    fixture.key(KeyCode::Char(' '));
    assert_eq!(fixture.value("track_cost"), "off");
}

#[test]
fn a_number_row_steps_by_one_but_not_below_its_minimum() {
    let mut fixture = Fixture::without_a_file();
    fixture.select(SettingRow::HistoryDays);

    fixture.key(KeyCode::Char('l'));
    assert_eq!(fixture.value("history_days"), "8");
    for _ in 0..10 {
        fixture.key(KeyCode::Char('h'));
    }

    assert_eq!(fixture.value("history_days"), "1");
}

#[test]
fn typing_a_number_sets_it() {
    let mut fixture = Fixture::without_a_file();
    fixture.start_typing_over(SettingRow::HistoryLimit);
    fixture.typed("25");
    fixture.key(KeyCode::Enter);

    assert_eq!(fixture.draft_config().history.limit, 25);
}

#[test]
fn escaping_a_text_edit_restores_the_previous_text() {
    let mut fixture = Fixture::without_a_file();
    fixture.start_typing_over(SettingRow::HistoryDays);
    fixture.typed("99");

    fixture.key(KeyCode::Esc);

    assert_eq!(fixture.value("history_days"), "7");
    assert!(fixture.app.is_settings_open());
}

#[test]
fn a_zero_history_window_shows_an_error_next_to_the_row() {
    let mut fixture = Fixture::without_a_file();
    fixture.start_typing_over(SettingRow::HistoryDays);
    fixture.typed("0");

    assert_eq!(
        fixture.row("history_days").error.as_deref(),
        Some("must be at least 1")
    );
}

#[test]
fn an_open_command_without_the_directory_placeholder_is_an_error() {
    let mut fixture = Fixture::without_a_file();
    fixture.start_typing_over(SettingRow::OpenCommand);
    fixture.typed("goland .");

    let error = fixture.row("open_command").error.expect("invalid command");

    assert!(error.contains("{dir}"), "{error}");
}

#[test]
fn a_notify_command_with_an_unterminated_quote_is_an_error() {
    let mut fixture = Fixture::without_a_file();
    fixture.start_typing_over(SettingRow::NotifyCommand);
    fixture.typed("say 'oops");

    assert!(fixture.row("command").error.is_some());
}

#[test]
fn a_valid_open_command_is_stored_in_the_draft() {
    let mut fixture = Fixture::without_a_file();
    fixture.start_typing_over(SettingRow::OpenCommand);
    fixture.typed("code {dir}");
    fixture.key(KeyCode::Enter);

    let line = fixture
        .draft_config()
        .open_command
        .map(|template| template.to_line());
    assert_eq!(line.as_deref(), Some("code {dir}"));
}

#[test]
fn saving_is_refused_while_a_row_is_invalid_and_selects_that_row() {
    let mut fixture = Fixture::without_a_file();
    fixture.start_typing_over(SettingRow::HistoryLimit);
    fixture.typed("0");
    fixture.key(KeyCode::Enter);
    fixture.select(SettingRow::View);

    fixture.key(KeyCode::Char('s'));

    assert!(fixture.app.is_settings_open());
    assert!(!fixture.config_path().exists());
    assert!(fixture.view().status.expect("an error").is_error);
    assert!(fixture.row("history_limit").is_selected);
}

#[test]
fn the_columns_checklist_toggles_a_column_but_not_the_always_shown_ones() {
    let mut fixture = Fixture::without_a_file();
    fixture.select(SettingRow::Columns);
    fixture.key(KeyCode::Enter);
    fixture.key(KeyCode::Char(' '));
    assert!(fixture.draft_config().columns.contains(Column::State));

    fixture.key(KeyCode::Char('j'));
    fixture.key(KeyCode::Char('j'));
    fixture.key(KeyCode::Char('j'));
    fixture.key(KeyCode::Char(' '));

    assert!(fixture.draft_config().columns.contains(Column::Repository));
}

#[test]
fn the_panels_checklist_hides_a_panel() {
    let mut fixture = Fixture::without_a_file();
    fixture.select(SettingRow::HiddenPanels);
    fixture.key(KeyCode::Enter);
    fixture.key(KeyCode::Char(' '));
    fixture.key(KeyCode::Enter);

    assert_eq!(fixture.value("hidden"), "usage");
    assert!(!fixture.draft_config().panels.is_visible(Panel::Usage));
}

#[test]
fn the_notify_on_row_warns_that_finished_needs_unread_tracking() {
    let mut fixture = Fixture::without_a_file();
    assert_eq!(fixture.row("on").note, None);
    fixture.select(SettingRow::NotifyOn);
    fixture.key(KeyCode::Enter);
    for _ in 0..4 {
        fixture.key(KeyCode::Char('j'));
    }
    fixture.key(KeyCode::Char(' '));
    fixture.key(KeyCode::Enter);

    let note = fixture.row("on").note.expect("a warning");
    assert!(note.contains("finished"), "{note}");
}

#[test]
fn only_rows_that_differ_from_the_defaults_are_not_dimmed() {
    let mut fixture = Fixture::without_a_file();
    assert!(fixture.view().rows.iter().all(|row| row.is_default));
    fixture.select(SettingRow::Sort);

    fixture.key(KeyCode::Char('l'));

    let changed: Vec<&str> = fixture
        .view()
        .rows
        .iter()
        .filter(|row| !row.is_default)
        .map(|row| row.label)
        .collect();
    assert_eq!(changed, ["sort"]);
}

#[test]
fn c_copies_the_live_arrangement_into_the_draft() {
    let mut fixture = Fixture::without_a_file();
    fixture.app = fixture.app.with_view(ViewMode::Project);
    fixture.reopen();
    assert_eq!(fixture.value("view"), "tree");

    fixture.key(KeyCode::Char('c'));

    assert_eq!(fixture.value("view"), "project");
    assert!(fixture.view().status.is_some_and(|status| !status.is_error));
}

#[test]
fn saving_writes_the_file_applies_it_and_closes_the_popup() {
    let mut fixture = Fixture::without_a_file();
    fixture.select(SettingRow::View);
    fixture.key(KeyCode::Char('h'));

    fixture.key(KeyCode::Char('s'));

    assert!(!fixture.app.is_settings_open());
    assert_eq!(
        fs::read_to_string(fixture.config_path()).expect("saved file"),
        "view = \"flat\"\n"
    );
    assert_eq!(fixture.app.view, ViewMode::Flat);
    let status = fixture.app.action_status(Instant::now()).expect("a status");
    assert_eq!(status.message, "settings saved");
}

#[test]
fn saving_keeps_the_comments_of_the_existing_file() {
    let mut fixture = Fixture::with_file(Some("# my layout\nview = \"flat\"\n"));
    fixture.select(SettingRow::Sort);
    fixture.key(KeyCode::Char('l'));

    fixture.key(KeyCode::Char('s'));

    let saved = fs::read_to_string(fixture.config_path()).expect("saved file");
    assert!(saved.contains("# my layout"), "{saved}");
    assert!(saved.contains("sort = \"name\""), "{saved}");
}

#[test]
fn escaping_discards_the_draft_without_writing() {
    let mut fixture = Fixture::without_a_file();
    fixture.select(SettingRow::View);
    fixture.key(KeyCode::Char('h'));

    fixture.key(KeyCode::Esc);

    assert!(!fixture.app.is_settings_open());
    assert!(!fixture.config_path().exists());
    assert_eq!(fixture.app.view, ViewMode::Tree);
}

#[test]
fn turning_on_allow_from_dashboard_asks_for_confirmation() {
    let mut fixture = Fixture::without_a_file();
    fixture.select(SettingRow::AllowFromDashboard);

    fixture.key(KeyCode::Char(' '));
    assert!(fixture.view().confirmation.is_some());
    assert_eq!(fixture.value("allow_from_dashboard"), "off");
    fixture.key(KeyCode::Char('n'));
    assert!(fixture.view().confirmation.is_none());
    assert_eq!(fixture.value("allow_from_dashboard"), "off");

    fixture.key(KeyCode::Char(' '));
    fixture.key(KeyCode::Char('y'));
    assert_eq!(fixture.value("allow_from_dashboard"), "on");
}

#[test]
fn turning_off_allow_from_dashboard_needs_no_confirmation() {
    let mut fixture = Fixture::with_file(Some("[actions]\nallow_from_dashboard = true\n"));
    fixture.select(SettingRow::AllowFromDashboard);

    fixture.key(KeyCode::Char(' '));

    assert!(fixture.view().confirmation.is_none());
    assert_eq!(fixture.value("allow_from_dashboard"), "off");
}

#[test]
fn an_invalid_file_shows_a_banner_and_saving_keeps_a_backup() {
    let mut fixture = Fixture::with_file(Some("view = \"forest\"\n"));
    assert!(
        fixture
            .view()
            .notices
            .iter()
            .any(|notice| notice.contains("invalid"))
    );
    fixture.select(SettingRow::Sort);
    fixture.key(KeyCode::Char('l'));

    fixture.key(KeyCode::Char('s'));

    let backup = fixture.directory.path().join("config.toml.bak");
    assert_eq!(
        fs::read_to_string(backup).expect("backup"),
        "view = \"forest\"\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.config_path()).expect("saved file"),
        "sort = \"name\"\n"
    );
    let status = fixture.app.action_status(Instant::now()).expect("a status");
    assert!(
        status.message.contains("config.toml.bak"),
        "{}",
        status.message
    );
}

#[test]
fn without_a_config_path_saving_is_impossible_and_says_so() {
    let mut app = app_with(vec![session("a")]);
    app.open_settings_at(None);

    app.handle_key(press(KeyCode::Char('s')));

    assert!(app.is_settings_open());
    let view = app.settings_view().expect("settings are open");
    assert!(view.notices.iter().any(|notice| notice.contains("HOME")));
    assert!(!view.key_hints.iter().any(|hint| hint.contains("save")));
}
