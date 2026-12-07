use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

use super::format;
use crate::app::App;
use crate::model::{Attention, AttentionSource, EpochMillis, Session};
use crate::search::{self, Field, SessionMatch};

const COLUMN_SPACING: u16 = 1;
const DIRECTORY_COLUMN: usize = 2;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    if app.sessions().is_empty() {
        frame.render_widget(Paragraph::new("No running agent sessions").dim(), area);
        return;
    }
    if app.selected_index().is_none() {
        frame.render_widget(Paragraph::new("No sessions match the search").dim(), area);
        return;
    }
    let widths = column_widths(area.width);
    let header = Row::new([
        "STATE",
        "NAME",
        "DIRECTORY",
        "BRANCH",
        "HOST",
        "AGE",
        "TASK / REASON",
    ])
    .bold();
    let now = format::now();
    let rows = app.visible_sessions().map(|(session, session_match)| {
        let directory = directory_cell(app, session, session_match, widths[DIRECTORY_COLUMN]);
        session_row(session, session_match, directory, now)
    });
    let table = Table::new(rows, widths.map(Constraint::Length))
        .header(header)
        .column_spacing(COLUMN_SPACING)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::new().with_selected(app.selected_index());
    frame.render_stateful_widget(table, area, &mut state);
}

/// Resolved up front so the directory cell knows how many chars it can show.
fn column_widths(table_width: u16) -> [u16; 7] {
    let constraints = [
        Constraint::Length(11),
        Constraint::Fill(3),
        Constraint::Fill(3),
        Constraint::Fill(2),
        Constraint::Length(4),
        Constraint::Length(4),
        Constraint::Fill(4),
    ];
    let columns = Layout::horizontal(constraints)
        .spacing(COLUMN_SPACING)
        .split(Rect::new(0, 0, table_width, 1));
    std::array::from_fn(|index| columns[index].width)
}

fn session_row<'a>(
    session: &'a Session,
    session_match: &SessionMatch,
    directory: Line<'a>,
    now: EpochMillis,
) -> Row<'a> {
    let (task_field, task_or_reason) = if session.attention.is_inbox() {
        (Field::WaitingReason, session.waiting_reason.as_deref())
    } else {
        (Field::CurrentTask, session.current_task.as_deref())
    };
    let row = Row::new([
        state_cell(session),
        Cell::from(name_line(session, session_match)),
        Cell::from(directory),
        Cell::from(highlighted(
            session.git_branch.as_deref().unwrap_or_default(),
            session_match.highlights(Field::GitBranch),
        )),
        Cell::from(format::location_tag(&session.location)),
        Cell::from(
            session
                .status_updated_at
                .map(|since| format::age(since, now))
                .unwrap_or_default(),
        ),
        Cell::from(highlighted(
            task_or_reason.unwrap_or_default(),
            session_match.highlights(task_field),
        )),
    ]);
    if session.attention.is_inbox() {
        return row.bold();
    }
    row
}

fn name_line<'a>(session: &'a Session, session_match: &SessionMatch) -> Line<'a> {
    let name = highlighted(&session.name, session_match.highlights(Field::Name));
    if session.collect_errors.is_empty() {
        return name;
    }
    let mut spans = vec![Span::styled("! ", Style::new().fg(Color::LightRed).bold())];
    spans.extend(name.spans);
    Line::from(spans)
}

/// While a query is active, the directory is shown as the search matched it, `~/…`, cut
/// from the left so the project name stays visible. Otherwise parents are abbreviated.
fn directory_cell(
    app: &App,
    session: &Session,
    session_match: &SessionMatch,
    column_width: u16,
) -> Line<'static> {
    if !app.is_filtering() {
        return Line::from(format::abbreviated_directory(&session.cwd));
    }
    let directory = search::display_cwd(&session.cwd, app.home());
    let (shown, highlights) = format::tail_truncate(
        &directory,
        session_match.highlights(Field::Cwd),
        column_width.into(),
    );
    let spans: Vec<Span> = highlighted(&shown, &highlights)
        .spans
        .into_iter()
        .map(|span| Span::styled(span.content.into_owned(), span.style))
        .collect();
    Line::from(spans)
}

fn highlighted<'a>(text: &'a str, char_indices: &[u32]) -> Line<'a> {
    let spans: Vec<Span> = search::highlight_spans(text, char_indices)
        .into_iter()
        .map(|span| {
            if span.is_match {
                Span::styled(span.text, match_style())
            } else {
                Span::raw(span.text)
            }
        })
        .collect();
    Line::from(spans)
}

fn match_style() -> Style {
    Style::new()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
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

    #[test]
    fn matched_chars_are_styled_as_matches() {
        let line = highlighted("flock", &[0, 1]);

        assert_eq!(
            line,
            Line::from(vec![Span::styled("fl", match_style()), Span::raw("ock")])
        );
    }

    #[test]
    fn column_widths_fill_an_80_column_table() {
        let widths = column_widths(80);

        let spacing = COLUMN_SPACING * (widths.len() as u16 - 1);
        assert_eq!(widths.iter().sum::<u16>() + spacing, 80);
        assert!(widths[DIRECTORY_COLUMN] >= 10, "{widths:?}");
    }
}
