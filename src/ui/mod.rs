mod detail;
mod footer;
mod format;
mod header;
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
    let [header_area, table_area, detail_area, footer_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(detail_height),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    header::render(frame, header_area, app);
    session_table::render(frame, table_area, app);
    if let Some(session) = app.selected_session() {
        detail::render(frame, detail_area, session);
    }
    footer::render(frame, footer_area, app);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::model::{Attention, AttentionSource, Session};
    use crate::provider::FixedProvider;

    const WIDTH: u16 = 80;

    fn render_to_text(app: &App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, 24)).expect("test terminal");
        terminal
            .draw(|frame| render(frame, app))
            .expect("draw succeeds");
        terminal
            .backend()
            .buffer()
            .content()
            .chunks(WIDTH.into())
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
            .collect()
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
}
