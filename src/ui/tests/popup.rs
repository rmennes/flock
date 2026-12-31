use crossterm::event::KeyCode;
use ratatui::layout::Position;
use ratatui::style::{Color, Modifier};

use super::support::*;

#[test]
fn an_open_popup_grays_out_the_screen_behind_it() {
    let mut app = app_with(vec![named("one")]);
    let before = render_to_terminal(&mut app, LARGE);
    press(&mut app, KeyCode::Char('?'));

    let after = render_to_terminal(&mut app, LARGE);

    let corner = Position::new(0, 0);
    assert_ne!(before.backend().buffer()[corner].fg, Color::DarkGray);
    assert_eq!(after.backend().buffer()[corner].fg, Color::DarkGray);
    assert!(
        !cell_of_text(&after, "cycle the view")
            .modifier
            .contains(Modifier::DIM)
    );
    assert_ne!(cell_of_text(&after, "cycle the view").fg, Color::DarkGray);
}

#[test]
fn the_selected_row_stays_marked_behind_a_popup() {
    let mut app = app_with(vec![named("selected-session")]);
    press(&mut app, KeyCode::Char('y'));

    let screen = render_to_terminal(&mut app, LARGE);

    let is_selection_marked = screen
        .backend()
        .buffer()
        .content()
        .iter()
        .any(|cell| cell.modifier.contains(Modifier::REVERSED) && cell.fg == Color::DarkGray);
    assert!(is_selection_marked);
}
