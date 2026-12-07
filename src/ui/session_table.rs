use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::Span;
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

use super::format;
use crate::app::App;
use crate::model::{Attention, AttentionSource, EpochMillis, Session};

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    if app.sessions().is_empty() {
        frame.render_widget(Paragraph::new("No running agent sessions").dim(), area);
        return;
    }
    let now = format::now();
    let header = Row::new([
        "STATE",
        "NAME",
        "DIRECTORY",
        "BRANCH",
        "AGE",
        "TASK / REASON",
    ])
    .bold();
    let rows = app
        .sessions()
        .iter()
        .map(|session| session_row(session, now));
    let table = Table::new(rows, column_widths())
        .header(header)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::new().with_selected(app.selected_index());
    frame.render_stateful_widget(table, area, &mut state);
}

fn column_widths() -> [Constraint; 6] {
    [
        Constraint::Length(11),
        Constraint::Fill(3),
        Constraint::Fill(2),
        Constraint::Fill(2),
        Constraint::Length(4),
        Constraint::Fill(3),
    ]
}

fn session_row(session: &Session, now: EpochMillis) -> Row<'_> {
    let task_or_reason = if session.attention.is_inbox() {
        session.waiting_reason.as_deref()
    } else {
        session.current_task.as_deref()
    };
    let row = Row::new([
        state_cell(session),
        Cell::from(session.name.as_str()),
        Cell::from(format::abbreviated_directory(&session.cwd)),
        Cell::from(session.git_branch.as_deref().unwrap_or_default()),
        Cell::from(
            session
                .status_updated_at
                .map(|since| format::age(since, now))
                .unwrap_or_default(),
        ),
        Cell::from(task_or_reason.unwrap_or_default()),
    ]);
    if session.attention.is_inbox() {
        return row.bold();
    }
    row
}

fn state_cell(session: &Session) -> Cell<'static> {
    let mut label = attention_label(session.attention).to_owned();
    if session.attention_source == AttentionSource::Inferred {
        label.push('?');
    }
    let colour = attention_colour(session.attention);
    let style = if session.attention.is_inbox() {
        Style::new().fg(Color::Black).bg(colour)
    } else {
        Style::new().fg(colour)
    };
    Cell::from(Span::styled(label, style))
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

fn attention_colour(attention: Attention) -> Color {
    match attention {
        Attention::NeedsPermission => Color::Red,
        Attention::NeedsAnswer => Color::Yellow,
        Attention::Idle => Color::Blue,
        Attention::Working => Color::Green,
        Attention::Errored => Color::LightRed,
        Attention::Ended => Color::DarkGray,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inferred_state_is_marked_with_a_question_mark() {
        let session = Session {
            attention: Attention::Idle,
            attention_source: AttentionSource::Inferred,
            ..Session::default()
        };

        let cell = state_cell(&session);

        assert_eq!(
            cell,
            Cell::from(Span::styled("idle?", Style::new().fg(Color::Blue)))
        );
    }

    #[test]
    fn inbox_state_is_drawn_on_a_coloured_background() {
        let session = Session {
            attention: Attention::NeedsPermission,
            attention_source: AttentionSource::Reported,
            ..Session::default()
        };

        let cell = state_cell(&session);

        assert_eq!(
            cell,
            Cell::from(Span::styled(
                "permission",
                Style::new().fg(Color::Black).bg(Color::Red)
            ))
        );
    }
}
