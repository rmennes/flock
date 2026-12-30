use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::Availability::{
    ChatHistoryCollapsed, ChatHistoryExpanded, HistoryFiltered, HistoryUnfiltered, SelectedRowCan,
    ViewFollowing, ViewNotFollowing,
};
use super::RowCapability::{ExpandEarlierSubagents, Jump, Kill, KillViaSubagent};
use super::{Action, Binding, Key, KeyContext, action_for, bindings};
use crate::app::mode::{Mode, Overlay};
use crate::app::plan_approval::PlanApprovalPrompt;
use crate::app::tests::{app_with, session, subagent};
use crate::app::{App, ChatHistory, KillRequest, Panel, ViewMode, Viewport};
use crate::approval::DisplayedRequest;
use crate::demo;
use crate::model::{Agent, Attention, ChatEntry, ChatLog, ChatRole, Session, SessionProcess};

const ALL_CONTEXTS: [KeyContext; 14] = [
    KeyContext::Browse,
    KeyContext::Search,
    KeyContext::Rename,
    KeyContext::Detail,
    KeyContext::History,
    KeyContext::HistoryQuery,
    KeyContext::Help,
    KeyContext::CopyMenu,
    KeyContext::KillConfirmation,
    KeyContext::PlanApproval,
    KeyContext::SettingsRows,
    KeyContext::SettingsText,
    KeyContext::SettingsChecklist,
    KeyContext::SettingsConfirmation,
];

fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn event_for(key: Key) -> KeyEvent {
    let modifiers = if key.needs_control {
        KeyModifiers::CONTROL
    } else {
        KeyModifiers::NONE
    };
    KeyEvent::new(key.code, modifiers)
}

fn live_session(id: &str) -> Session {
    Session {
        pr_url: Some("https://example.com/pull/1".into()),
        ..session(id)
    }
}

fn browse_app() -> App {
    let sessions = vec![
        Session {
            subagents: vec![subagent("a1", true)],
            ..live_session("s1")
        },
        Session {
            attention: Attention::NeedsAnswer,
            ..live_session("s2")
        },
        live_session("s3"),
    ];
    let mut app = app_with(sessions)
        .with_view(ViewMode::Tree)
        .allow_answering_prompts();
    app.refresh();
    press(&mut app, KeyCode::Char('j'));
    app
}

fn history_app(is_filtered: bool) -> App {
    let mut app = App::new(Vec::new()).with_fixed_history(demo::history_rows());
    press(&mut app, KeyCode::Char('H'));
    press(&mut app, KeyCode::Char('j'));
    if is_filtered {
        press(&mut app, KeyCode::Char('/'));
        press(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Enter);
    }
    app
}

fn kill_request() -> KillRequest {
    KillRequest {
        session_name: "s2".into(),
        agent: Agent::Claude,
        process: SessionProcess {
            pid: 2,
            start_time: "t".into(),
        },
        subagent_type: None,
    }
}

/// An app in `context` with every row and key the bindings act on within reach.
fn app_in(context: KeyContext, is_filtered: bool) -> App {
    let mut app = browse_app();
    match context {
        KeyContext::Browse => {}
        KeyContext::Search => {
            press(&mut app, KeyCode::Char('/'));
            press(&mut app, KeyCode::Down);
        }
        KeyContext::Rename => press(&mut app, KeyCode::Char('r')),
        KeyContext::Detail => {
            app.set_viewport(Viewport {
                page_height: 4,
                max_scroll_offset: 20,
            });
            press(&mut app, KeyCode::Tab);
            for _ in 0..6 {
                press(&mut app, KeyCode::Char('j'));
            }
        }
        KeyContext::History => return history_app(is_filtered),
        KeyContext::HistoryQuery => {
            let mut app = history_app(false);
            press(&mut app, KeyCode::Char('/'));
            return app;
        }
        KeyContext::Help => {
            press(&mut app, KeyCode::Char('?'));
            app.set_help_viewport(Viewport {
                page_height: 4,
                max_scroll_offset: 20,
            });
            for _ in 0..6 {
                press(&mut app, KeyCode::Down);
            }
        }
        KeyContext::CopyMenu => press(&mut app, KeyCode::Char('y')),
        KeyContext::KillConfirmation => {
            app.open_overlay(Overlay::KillConfirmation(kill_request()));
        }
        KeyContext::SettingsRows
        | KeyContext::SettingsText
        | KeyContext::SettingsChecklist
        | KeyContext::SettingsConfirmation => open_settings_in(&mut app, context),
        KeyContext::PlanApproval => {
            app.open_overlay(Overlay::PlanApproval(PlanApprovalPrompt::new(
                DisplayedRequest {
                    session_id: "s2".into(),
                    tool_use_id: "t".into(),
                    attention: Attention::NeedsPlan,
                },
            )));
        }
    }
    app
}

fn open_settings_in(app: &mut App, context: KeyContext) {
    match context {
        KeyContext::SettingsText => open_settings_after(app, 4, &[KeyCode::Enter]),
        KeyContext::SettingsChecklist => open_settings_after(
            app,
            6,
            &[KeyCode::Enter, KeyCode::Char('j'), KeyCode::Char('j')],
        ),
        KeyContext::SettingsConfirmation => open_settings_after(app, 14, &[KeyCode::Char(' ')]),
        _ => open_settings_after(app, 3, &[]),
    }
}

/// Opens the settings over a config path that cannot be read or written, then moves down
/// `rows` rows and presses `keys`.
fn open_settings_after(app: &mut App, rows: usize, keys: &[KeyCode]) {
    app.open_settings_at(Some("/dev/null/config.toml".into()));
    for _ in 0..rows {
        press(app, KeyCode::Char('j'));
    }
    for &key in keys {
        press(app, key);
    }
}

fn app_for(context: KeyContext, binding: &Binding) -> App {
    let mut app = app_in(context, binding.availability == HistoryFiltered);
    match binding.action {
        Action::ExpandSelected | Action::ExpandAll => app.collapse_all_folds(),
        Action::CollapseSelected | Action::CollapseAll => app.expand_all_folds(),
        Action::ToggleChatHistory => {
            show_long_chat_history(&mut app, binding.availability == ChatHistoryExpanded)
        }
        _ => {}
    }
    app
}

fn show_long_chat_history(app: &mut App, is_expanded: bool) {
    let entries = (0..30)
        .map(|index| ChatEntry {
            role: ChatRole::User,
            text: format!("message {index}"),
        })
        .collect();
    let Mode::Detail(view) = &mut app.mode else {
        panic!("the detail view is open");
    };
    view.set_chat_history(ChatHistory::Loaded(ChatLog {
        entries,
        omitted: 0,
    }));
    if is_expanded {
        view.toggle_chat_expanded();
    }
}

fn what_the_user_sees(app: &App) -> String {
    format!(
        "{:?} {:?} {} {:?} {} {:?} {:?} {:?} {} {} {} {} {:?}",
        app.key_context(),
        app.mode,
        app.selected_position,
        app.overlay,
        app.help_scroll_offset(),
        app.sort_order,
        app.view,
        app.panel_visibility,
        app.rows.len(),
        app.should_quit,
        app.requested_jump.is_some()
            || app.requested_kill.is_some()
            || app.requested_action.is_some()
            || app.requested_decision.is_some(),
        app.can_answer_prompts,
        app.action_status(Instant::now())
            .map(|status| &status.message),
    )
}

fn can_share_a_key(first: &Binding, second: &Binding) -> bool {
    let exclusive_pairs = [
        (HistoryFiltered, HistoryUnfiltered),
        (SelectedRowCan(Jump), SelectedRowCan(ExpandEarlierSubagents)),
        (SelectedRowCan(Kill), SelectedRowCan(KillViaSubagent)),
        (ChatHistoryCollapsed, ChatHistoryExpanded),
        (ViewNotFollowing, ViewFollowing),
    ];
    exclusive_pairs.iter().any(|&(left, right)| {
        (first.availability, second.availability) == (left, right)
            || (first.availability, second.availability) == (right, left)
    })
}

#[test]
fn no_two_bindings_in_a_context_share_a_key_unless_they_never_apply_together() {
    for context in ALL_CONTEXTS {
        let table = bindings(context);
        for (index, first) in table.iter().enumerate() {
            for second in &table[index + 1..] {
                let shared_key = first.keys.iter().find(|key| second.keys.contains(key));
                assert!(
                    shared_key.is_none() || can_share_a_key(first, second),
                    "{context:?}: {:?} and {:?} both bind {shared_key:?}",
                    first.display,
                    second.display,
                );
            }
        }
    }
}

#[test]
fn every_key_of_every_binding_looks_up_that_binding_action() {
    for context in ALL_CONTEXTS {
        for binding in bindings(context) {
            let app = app_for(context, binding);
            for &key in binding.keys {
                assert_eq!(
                    action_for(context, event_for(key), &app),
                    Some(binding.action),
                    "{context:?} {:?}",
                    binding.display,
                );
            }
        }
    }
}

#[test]
fn every_bound_key_changes_what_the_user_sees() {
    for context in ALL_CONTEXTS {
        for binding in bindings(context) {
            for &key in binding.keys {
                let mut app = app_for(context, binding);
                let before = what_the_user_sees(&app);

                app.handle_key(event_for(key));

                assert_ne!(
                    what_the_user_sees(&app),
                    before,
                    "{context:?} {key:?} ({:?}) did nothing",
                    binding.action,
                );
            }
        }
    }
}

#[test]
fn a_binding_without_help_continues_the_help_line_before_it() {
    for context in ALL_CONTEXTS {
        let table = bindings(context);
        for (index, binding) in table.iter().enumerate() {
            if binding.help.is_some() {
                continue;
            }
            let has_line_to_continue = table[..index]
                .iter()
                .any(|earlier| earlier.help.is_some() && earlier.display == binding.display);
            let is_footer_variant = binding.footer.is_some();
            assert!(
                has_line_to_continue || is_footer_variant,
                "{context:?}: {:?} has no help line",
                binding.display,
            );
        }
    }
}

#[test]
fn the_help_lists_every_binding_with_help_text_for_each_screen() {
    for context in [KeyContext::Browse, KeyContext::Detail, KeyContext::History] {
        for is_filtered in [false, true] {
            let app = app_in(context, is_filtered);
            let listed: Vec<(&str, &str)> = app
                .help_sections()
                .iter()
                .flat_map(|section| &section.entries)
                .map(|entry| (entry.keys, entry.text))
                .collect();
            for binding in bindings(context) {
                let Some(text) = binding.help else { continue };
                let is_hidden_here = !binding.availability.is_listed_in_help(&app);
                assert_eq!(
                    listed.contains(&(binding.display, text)),
                    !is_hidden_here,
                    "{context:?} {:?}",
                    binding.display,
                );
            }
        }
    }
}

#[test]
fn every_footer_hint_is_a_binding_of_the_screen() {
    for context in [
        KeyContext::Browse,
        KeyContext::Detail,
        KeyContext::History,
        KeyContext::HistoryQuery,
        KeyContext::Search,
        KeyContext::Rename,
    ] {
        let app = app_in(context, false);
        let table_hints: Vec<&str> = bindings(context)
            .iter()
            .filter_map(|binding| binding.footer)
            .collect();
        for hint in app.footer_key_hints() {
            assert!(table_hints.contains(&hint), "{context:?}: {hint}");
        }
    }
}

#[test]
fn the_footer_leaves_out_hints_whose_availability_does_not_hold() {
    let mut app = browse_app();
    press(&mut app, KeyCode::Char('j'));
    let hints = app.footer_key_hints();

    assert!(hints.contains(&"enter jump"));
    assert!(!hints.contains(&"d dismiss"), "{hints:?}");
    assert!(!hints.contains(&"enter show all"), "{hints:?}");
}

#[test]
fn the_panel_toggle_binding_covers_exactly_the_panel_digits() {
    let binding = bindings(KeyContext::Browse)
        .iter()
        .find(|binding| binding.action == Action::TogglePanel)
        .expect("a panel binding");
    let bound_digits: Vec<char> = binding
        .keys
        .iter()
        .filter_map(|key| match key.code {
            KeyCode::Char(digit) => Some(digit),
            _ => None,
        })
        .collect();
    let panel_digits: Vec<char> = ('0'..='9')
        .filter(|&digit| Panel::from_digit(digit).is_some())
        .collect();

    assert_eq!(bound_digits, panel_digits);
}
