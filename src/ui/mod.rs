mod detail;
mod footer;
mod format;
mod header;
mod search_bar;
mod session_table;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};

use crate::app::App;

pub fn render(frame: &mut Frame, app: &App) {
    let detail_height = if app.selected_session().is_some() {
        detail::HEIGHT
    } else {
        0
    };
    let search_bar_height = u16::from(app.search_query().is_some());
    let [
        header_area,
        table_area,
        search_bar_area,
        detail_area,
        footer_area,
    ] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(search_bar_height),
        Constraint::Length(detail_height),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    header::render(frame, header_area, app);
    session_table::render(frame, table_area, app);
    if let Some(query) = app.search_query() {
        search_bar::render(frame, search_bar_area, app, query);
    }
    if let Some(session) = app.selected_session() {
        detail::render(frame, detail_area, session);
    }
    footer::render(frame, footer_area, app);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::layout::Position;
    use ratatui::style::Modifier;

    use super::*;
    use crate::jump::JumpOutcome;
    use crate::model::{Attention, AttentionSource, Location, Session};
    use crate::provider::FixedProvider;

    const WIDTH: u16 = 80;
    const HEIGHT: u16 = 24;

    fn render_to_terminal(app: &App) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).expect("test terminal");
        terminal
            .draw(|frame| render(frame, app))
            .expect("draw succeeds");
        terminal
    }

    fn screen_text(terminal: &Terminal<TestBackend>) -> String {
        terminal
            .backend()
            .buffer()
            .content()
            .chunks(WIDTH.into())
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
            .collect()
    }

    fn render_to_text(app: &App) -> String {
        screen_text(&render_to_terminal(app))
    }

    fn app_with(sessions: Vec<Session>) -> App {
        let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
        app.refresh();
        app
    }

    fn search_for(app: &mut App, query: &str) {
        app.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
        for typed in query.chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(typed), KeyModifiers::NONE));
        }
    }

    fn named(name: &str) -> Session {
        Session {
            session_id: name.into(),
            name: name.into(),
            ..Session::default()
        }
    }

    fn position_of(screen: &str, needle: &str) -> Position {
        let (row, line) = screen
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle:?} in\n{screen}"));
        let column = line[..line.find(needle).expect("needle in line")]
            .chars()
            .count();
        Position::new(column as u16, row as u16)
    }

    #[test]
    fn dashboard_fits_table_and_detail_pane_in_80_by_24() {
        let sessions = vec![
            Session {
                pid: 41001,
                session_id: "s-1".into(),
                name: "webapp-d0".into(),
                cwd: "/srv/webapp".into(),
                git_branch: Some("fix/login".into()),
                entrypoint: "cli".into(),
                version: Some("2.1.337".into()),
                attention: Attention::NeedsPermission,
                attention_source: AttentionSource::Reported,
                waiting_reason: Some("permission prompt".into()),
                last_prompt: Some("Also validate the email field".into()),
                ..Session::default()
            },
            Session {
                session_id: "s-2".into(),
                name: "connector-w3".into(),
                attention: Attention::Working,
                attention_source: AttentionSource::Inferred,
                current_task: Some("Edit src/lib.rs".into()),
                ..Session::default()
            },
        ];
        let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
        app.refresh();

        let screen = render_to_text(&app);

        for expected in [
            "TASK / REASON",
            "permission prompt",
            "working?",
            "Edit src/lib.rs",
            "fix/login",
            "cli  version 2.1.337  pid 41001",
            "Also validate the email field",
            "q quit",
        ] {
            assert!(
                screen.contains(expected),
                "missing {expected:?} in\n{screen}"
            );
        }
    }

    #[test]
    fn empty_dashboard_shows_header_placeholder_and_key_hints() {
        let mut app = App::new(Vec::new());
        app.refresh();

        let screen = render_to_text(&app);

        assert!(screen.contains("flock"), "{screen}");
        assert!(screen.contains("No running agent sessions"), "{screen}");
        assert!(screen.contains("q quit"), "{screen}");
    }

    #[test]
    fn header_counts_sessions_waiting_for_the_user() {
        let sessions = vec![
            Session {
                name: "fix-login".into(),
                attention: Attention::NeedsPermission,
                ..Session::default()
            },
            Session {
                name: "refactor".into(),
                attention: Attention::Working,
                ..Session::default()
            },
        ];
        let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
        app.refresh();

        let screen = render_to_text(&app);

        assert!(screen.contains("2 sessions, 1 need you"), "{screen}");
        assert!(screen.contains("fix-login"), "{screen}");
    }

    #[test]
    fn search_bar_shows_the_query_match_count_and_cursor() {
        let mut app = app_with(vec![named("flock"), named("abtop")]);
        search_for(&mut app, "flo");

        let mut terminal = render_to_terminal(&app);
        let screen = screen_text(&terminal);

        let bar = position_of(&screen, "/flo");
        assert!(screen.contains("1/2"), "{screen}");
        assert!(!screen.contains("abtop"), "{screen}");
        assert_eq!(
            terminal.get_cursor_position().expect("cursor"),
            Position::new(4, bar.y)
        );
    }

    #[test]
    fn matched_name_chars_are_highlighted() {
        let mut app = app_with(vec![named("my-flock")]);
        search_for(&mut app, "flock");

        let terminal = render_to_terminal(&app);
        let screen = screen_text(&terminal);

        let name = position_of(&screen, "my-flock");
        let buffer = terminal.backend().buffer();
        let unmatched = &buffer[(name.x, name.y)];
        let matched = &buffer[(name.x + 3, name.y)];
        assert!(!unmatched.modifier.contains(Modifier::UNDERLINED));
        assert!(matched.modifier.contains(Modifier::UNDERLINED));
    }

    #[test]
    fn directory_shows_the_searched_form_while_filtering() {
        let home = dirs::home_dir().unwrap_or_default();
        let mut app = app_with(vec![Session {
            cwd: home.join("git/rmennes/flock"),
            ..named("one")
        }]);
        let unfiltered = render_to_text(&app);
        search_for(&mut app, "rmennes");

        let filtered = render_to_text(&app);

        assert!(unfiltered.contains("~/g/r/flock"), "{unfiltered}");
        assert!(filtered.contains("…rmennes/flock"), "{filtered}");
    }

    #[test]
    fn location_is_tagged_in_the_table_and_described_in_the_detail_pane() {
        let app = app_with(vec![Session {
            location: Location::Rex {
                block_id: "block:01a2".into(),
            },
            ..named("one")
        }]);

        let screen = render_to_text(&app);

        assert!(screen.contains("HOST"), "{screen}");
        assert!(screen.contains(" rex "), "{screen}");
        assert!(screen.contains("where   Rex block block:01a2"), "{screen}");
    }

    #[test]
    fn footer_hints_follow_the_mode() {
        let mut app = app_with(vec![named("one")]);
        let browsing = render_to_text(&app);
        search_for(&mut app, "o");

        let searching = render_to_text(&app);

        assert!(browsing.contains("/ search"), "{browsing}");
        assert!(searching.contains("esc cancel"), "{searching}");
    }

    #[test]
    fn jump_outcome_replaces_the_key_hints() {
        let mut app = app_with(vec![named("one")]);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.take_jump_request();
        app.finish_jump(Ok(JumpOutcome::FocusedWithHint("enable remote control")));

        let screen = render_to_text(&app);

        assert!(
            screen.contains("jumped to one; enable remote control"),
            "{screen}"
        );
    }

    #[test]
    fn session_with_collect_errors_is_marked_and_explained() {
        let app = app_with(vec![Session {
            collect_errors: vec!["reading transcript: permission denied".into()],
            ..named("one")
        }]);

        let screen = render_to_text(&app);

        assert!(screen.contains("! one"), "{screen}");
        assert!(
            screen.contains("error   reading transcript: permission denied"),
            "{screen}"
        );
    }
}
