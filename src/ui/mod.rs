mod footer;
mod header;
mod session_table;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};

use crate::app::App;

pub fn render(frame: &mut Frame, app: &App) {
    let [header_area, table_area, footer_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    header::render(frame, header_area, app);
    session_table::render(frame, table_area, app);
    footer::render(frame, footer_area, app);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::model::{Attention, Session};
    use crate::provider::FixedProvider;

    fn render_to_text(app: &App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(80, 6)).expect("test terminal");
        terminal
            .draw(|frame| render(frame, app))
            .expect("draw succeeds");
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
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
