use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::widgets::{Paragraph, Row, Table, TableState};

use crate::app::App;
use crate::model::{Attention, Session};

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    if app.sessions().is_empty() {
        frame.render_widget(Paragraph::new("No running agent sessions").dim(), area);
        return;
    }
    let header = Row::new(["STATE", "NAME", "DIRECTORY", "BRANCH"]).bold();
    let table = Table::new(app.sessions().iter().map(session_row), column_widths())
        .header(header)
        .row_highlight_style(Style::new().reversed());
    let mut state = TableState::new().with_selected(app.selected_index());
    frame.render_stateful_widget(table, area, &mut state);
}

fn column_widths() -> [Constraint; 4] {
    [
        Constraint::Length(12),
        Constraint::Fill(1),
        Constraint::Fill(2),
        Constraint::Fill(1),
    ]
}

fn session_row(session: &Session) -> Row<'_> {
    Row::new([
        attention_label(session.attention).to_owned(),
        session.name.clone(),
        session.cwd.display().to_string(),
        session.git_branch.clone().unwrap_or_default(),
    ])
}

fn attention_label(attention: Attention) -> &'static str {
    match attention {
        Attention::Working => "working",
        Attention::NeedsPermission => "permission",
        Attention::NeedsAnswer => "question",
        Attention::Idle => "idle",
        Attention::Errored => "error",
        Attention::Ended => "ended",
    }
}
