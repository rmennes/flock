use crossterm::event::KeyCode;

use super::super::Availability::CanSaveSettings;
use super::super::HelpGroup::{Navigate, Other};
use super::super::{Action, Binding, Key, SettingsAction};
use super::{DOWN, ENTER, ESC, UP, bind, key, typed};

const SETTING_MOVE_KEYS_DOWN: &[Key] = &[DOWN, typed('j')];
const SETTING_MOVE_KEYS_UP: &[Key] = &[UP, typed('k')];

pub(in crate::app::keymap) const SETTINGS_ROWS: &[Binding] = &[
    bind(
        "j/k  ↑/↓",
        SETTING_MOVE_KEYS_DOWN,
        Action::Settings(SettingsAction::MoveSettingDown),
    )
    .described(Navigate, "move between settings")
    .footer("j/k move"),
    bind(
        "j/k  ↑/↓",
        SETTING_MOVE_KEYS_UP,
        Action::Settings(SettingsAction::MoveSettingUp),
    ),
    bind(
        "h/l  ←/→",
        &[typed('l'), key(KeyCode::Right)],
        Action::Settings(SettingsAction::IncreaseSetting),
    )
    .described(Other, "change the value; on a number, add or subtract one")
    .footer("h/l change"),
    bind(
        "h/l  ←/→",
        &[typed('h'), key(KeyCode::Left)],
        Action::Settings(SettingsAction::DecreaseSetting),
    ),
    bind(
        "space",
        &[typed(' ')],
        Action::Settings(SettingsAction::ToggleSetting),
    )
    .described(Other, "turn a switch on or off, or step through a choice")
    .footer("space toggle"),
    bind(
        "enter",
        &[ENTER],
        Action::Settings(SettingsAction::ActivateSetting),
    )
    .described(Other, "edit a text or number, or open a list of choices")
    .footer("enter edit"),
    bind(
        "s",
        &[typed('s')],
        Action::Settings(SettingsAction::SaveSettings),
    )
    .described(Other, "save to the config file and apply")
    .footer("s save")
    .when(CanSaveSettings),
    bind(
        "c",
        &[typed('c')],
        Action::Settings(SettingsAction::CopySessionIntoSettings),
    )
    .described(
        Other,
        "take the view, sort, columns and panels as they are now",
    )
    .footer("c copy current"),
    bind(
        "esc",
        &[ESC],
        Action::Settings(SettingsAction::CloseSettings),
    )
    .described(Other, "discard the changes and close")
    .footer("esc discard"),
];

pub(in crate::app::keymap) const SETTINGS_TEXT: &[Binding] = &[
    bind(
        "enter",
        &[ENTER],
        Action::Settings(SettingsAction::ReturnToSettingRows),
    )
    .described(Other, "keep the text")
    .footer("enter keep"),
    bind(
        "esc",
        &[ESC],
        Action::Settings(SettingsAction::CancelSettingText),
    )
    .described(Other, "restore the previous text")
    .footer("esc cancel"),
];

pub(in crate::app::keymap) const SETTINGS_CHECKLIST: &[Binding] = &[
    bind(
        "j/k  ↑/↓",
        SETTING_MOVE_KEYS_DOWN,
        Action::Settings(SettingsAction::MoveSettingDown),
    )
    .described(Navigate, "move between entries")
    .footer("j/k move"),
    bind(
        "j/k  ↑/↓",
        SETTING_MOVE_KEYS_UP,
        Action::Settings(SettingsAction::MoveSettingUp),
    ),
    bind(
        "space",
        &[typed(' ')],
        Action::Settings(SettingsAction::ToggleSetting),
    )
    .described(Other, "check or uncheck the entry")
    .footer("space toggle"),
    bind(
        "enter  esc",
        &[ENTER, ESC],
        Action::Settings(SettingsAction::ReturnToSettingRows),
    )
    .described(Other, "back to the settings")
    .footer("enter done"),
];

pub(in crate::app::keymap) const SETTINGS_CONFIRMATION: &[Binding] = &[
    bind(
        "y",
        &[typed('y')],
        Action::Settings(SettingsAction::ConfirmAllowFromDashboard),
    )
    .described(Other, "turn it on")
    .footer("y enable"),
    bind(
        "n  esc",
        &[typed('n'), ESC],
        Action::Settings(SettingsAction::ReturnToSettingRows),
    )
    .described(Other, "leave it off")
    .footer("n cancel"),
];
