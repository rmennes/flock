use crossterm::event::KeyCode;
use ratatui::layout::Size;

use super::support::*;
use crate::app::{App, KeyContext, bindings};
use crate::demo;

const WIDE: Size = Size::new(200, 70);

fn app_on(context: KeyContext) -> App {
    let mut app = App::new(Vec::new()).with_fixed_history(demo::history_rows());
    match context {
        KeyContext::Detail => {
            let mut app = app_with(vec![named("one")]);
            press(&mut app, KeyCode::Tab);
            return app;
        }
        KeyContext::History => press(&mut app, KeyCode::Char('H')),
        _ => return app_with(vec![named("one")]),
    }
    app
}

#[test]
fn the_help_popup_shows_every_line_of_the_screens_help_sections() {
    for context in [KeyContext::Browse, KeyContext::Detail, KeyContext::History] {
        let mut app = app_on(context);
        press(&mut app, KeyCode::Char('?'));
        let sections = app.help_sections();

        let screen = render_to_text(&mut app, WIDE);

        for entry in sections.iter().flat_map(|section| &section.entries) {
            assert_shows(&screen, &[entry.keys, entry.text]);
        }
        assert!(sections.len() > 1, "{context:?}");
    }
}

#[test]
fn the_help_popup_lists_the_prompt_answer_keys_only_when_they_work() {
    let mut app = app_with(vec![named("one")]);
    press(&mut app, KeyCode::Char('?'));

    let screen = render_to_text(&mut app, WIDE);

    assert!(
        !screen.contains("allow a permission prompt once"),
        "{screen}"
    );
}

#[test]
fn every_footer_hint_on_screen_is_a_binding_of_that_screen() {
    for context in [KeyContext::Browse, KeyContext::Detail, KeyContext::History] {
        let mut app = app_on(context);
        let table_hints: Vec<&str> = bindings(context)
            .iter()
            .filter_map(|binding| binding.footer)
            .collect();

        for hint in key_hints(&mut app, WIDE) {
            let hint = hint.trim();
            assert!(
                hint.is_empty() || table_hints.contains(&hint),
                "{context:?}: {hint:?}"
            );
        }
    }
}

#[test]
fn the_footer_names_the_same_keys_in_every_screen_for_the_same_action() {
    let mut browse = app_with(vec![named("one")]);
    let mut detail = app_on(KeyContext::Detail);
    let mut history = app_on(KeyContext::History);

    let browse_hints = key_hints(&mut browse, WIDE);
    let detail_hints = key_hints(&mut detail, WIDE);
    let history_hints = key_hints(&mut history, WIDE);

    for hints in [&browse_hints, &detail_hints, &history_hints] {
        assert!(
            hints.iter().any(|hint| hint.trim() == "? help"),
            "{hints:?}"
        );
    }
    assert!(detail_hints.iter().any(|hint| hint.trim() == "esc back"));
    assert!(history_hints.iter().any(|hint| hint.trim() == "esc back"));
    assert!(browse_hints.iter().any(|hint| hint.trim() == "H history"));
}
