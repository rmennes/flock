use crossterm::event::KeyCode;

use super::super::{Screen, active_screen};
use super::support::*;
use crate::app::App;
use crate::demo;

#[test]
fn the_active_screen_follows_the_open_view() {
    let mut app = app_with(vec![named("one")]);
    assert_eq!(active_screen(&app), Screen::Dashboard);

    press(&mut app, KeyCode::Tab);
    assert_eq!(active_screen(&app), Screen::Detail);

    let mut history_app = App::new(Vec::new()).with_fixed_history(demo::history_rows());
    press(&mut history_app, KeyCode::Char('H'));
    assert_eq!(active_screen(&history_app), Screen::History);
}
