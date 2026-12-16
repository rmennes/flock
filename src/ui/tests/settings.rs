use crossterm::event::KeyCode;
use ratatui::style::Modifier;

use super::support::*;
use crate::app::App;

fn app_with_settings_over(config_text: Option<&str>) -> (App, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("config.toml");
    if let Some(text) = config_text {
        std::fs::write(&path, text).expect("write config");
    }
    let mut app = app_with(vec![named("one")]);
    app.open_settings_at(Some(path));
    (app, directory)
}

fn modifier_of_text(
    terminal: &ratatui::Terminal<ratatui::backend::TestBackend>,
    text: &str,
) -> Modifier {
    let screen = screen_text(terminal);
    let (row, line) = screen
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(text))
        .unwrap_or_else(|| panic!("missing {text:?} in\n{screen}"));
    let column = line.find(text).expect("text on its line");
    let column = line[..column].chars().count();
    terminal.backend().buffer()[(
        u16::try_from(column).expect("column"),
        u16::try_from(row).expect("row"),
    )]
        .modifier
}

#[test]
fn the_settings_popup_lists_every_group_and_key() {
    let (mut app, _directory) = app_with_settings_over(None);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(
        &screen,
        &[
            "Settings",
            "General",
            "Columns",
            "Panels",
            "Notifications",
            "Actions",
            "track_unread",
            "history_limit",
            "after_secs",
            "allow_from_dashboard",
            "open_command",
        ],
    );
}

#[test]
fn the_popup_footer_hints_come_from_the_key_table() {
    let (mut app, _directory) = app_with_settings_over(None);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["s save", "esc discard", "c copy current"]);
}

#[test]
fn default_rows_are_dimmed_and_changed_rows_are_not() {
    let (mut app, _directory) = app_with_settings_over(Some("sort = \"cost\"\n"));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));

    let terminal = render_to_terminal(&mut app, LARGE);

    assert!(modifier_of_text(&terminal, "track_unread").contains(Modifier::DIM));
    assert!(!modifier_of_text(&terminal, "cost").contains(Modifier::DIM));
}

#[test]
fn an_invalid_text_shows_its_error_beside_the_row() {
    let (mut app, _directory) = app_with_settings_over(None);
    for _ in 0..5 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Enter);
    app.handle_key(crossterm::event::KeyEvent::new(
        KeyCode::Char('u'),
        crossterm::event::KeyModifiers::CONTROL,
    ));
    press(&mut app, KeyCode::Char('0'));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["history_limit", "must be at least 1"]);
}

#[test]
fn an_invalid_file_shows_the_banner() {
    let (mut app, _directory) = app_with_settings_over(Some("view = \"forest\"\n"));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["The config file is invalid", "config.toml.bak"]);
}

#[test]
fn the_checklist_popup_shows_checked_and_locked_entries() {
    let (mut app, _directory) = app_with_settings_over(None);
    for _ in 0..6 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Enter);

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["Columns shown", "[x] state", "[ ] repo"]);
}

#[test]
fn the_confirmation_popup_explains_what_allow_from_dashboard_does() {
    let (mut app, _directory) = app_with_settings_over(None);
    for _ in 0..13 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Char(' '));

    let screen = render_to_text(&mut app, LARGE);

    assert_shows(&screen, &["permission prompts", "y enable"]);
}

#[test]
fn the_selected_row_stays_visible_on_a_short_terminal() {
    let (mut app, _directory) = app_with_settings_over(None);
    for _ in 0..14 {
        press(&mut app, KeyCode::Char('j'));
    }

    let screen = render_to_text(&mut app, ratatui::layout::Size::new(80, 14));

    assert_shows(&screen, &["open_command"]);
}
