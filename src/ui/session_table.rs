use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

use super::format::{self, MISSING};
use super::{charts, panel};
use crate::app::{App, SortColumn, known_total_tokens};
use crate::model::{Attention, AttentionSource, EpochMillis, Session};
use crate::search::{self, Field, SessionMatch};

const COLUMN_SPACING: u16 = 1;
const BORDER_COLOUR: Color = Color::Blue;

/// Declared in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Column {
    State,
    Name,
    Directory,
    Branch,
    Host,
    Context,
    Tokens,
    Cost,
    Age,
    Task,
}

/// As the table narrows, columns drop from the end of this list first.
const COLUMNS_BY_PRIORITY: [Column; 10] = [
    Column::State,
    Column::Name,
    Column::Task,
    Column::Context,
    Column::Cost,
    Column::Directory,
    Column::Age,
    Column::Tokens,
    Column::Branch,
    Column::Host,
];

impl Column {
    fn title(self) -> &'static str {
        match self {
            Column::State => "STATE",
            Column::Name => "NAME",
            Column::Directory => "DIR",
            Column::Branch => "BRANCH",
            Column::Host => "HOST",
            Column::Context => "CTX%",
            Column::Tokens => "TOKENS",
            Column::Cost => format::COST_PREFIX,
            Column::Age => "AGE",
            Column::Task => "TASK",
        }
    }

    /// Fixed columns fit their widest value and the header with its sort arrow.
    fn min_width(self) -> u16 {
        match self {
            Column::State => 11,
            Column::Name => 14,
            Column::Directory => 10,
            Column::Branch => 10,
            Column::Host => 4,
            Column::Context => 5,
            Column::Tokens => 7,
            Column::Cost => 5,
            Column::Age => 4,
            Column::Task => 16,
        }
    }

    /// Share of the width left over once every column has its minimum.
    fn fill_weight(self) -> u16 {
        match self {
            Column::Name => 4,
            Column::Task => 3,
            Column::Directory | Column::Branch => 2,
            _ => 0,
        }
    }

    fn sort_column(self) -> Option<SortColumn> {
        match self {
            Column::State => Some(SortColumn::Attention),
            Column::Name => Some(SortColumn::Name),
            Column::Context => Some(SortColumn::Context),
            Column::Tokens => Some(SortColumn::Tokens),
            Column::Cost => Some(SortColumn::Cost),
            Column::Age => Some(SortColumn::Age),
            Column::Directory | Column::Branch | Column::Host | Column::Task => None,
        }
    }

    fn is_numeric(self) -> bool {
        matches!(
            self,
            Column::Context | Column::Tokens | Column::Cost | Column::Age
        )
    }

    fn is_always_shown(self) -> bool {
        matches!(self, Column::State | Column::Name)
    }
}

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let block = panel(" sessions ", BORDER_COLOUR);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if app.sessions().is_empty() {
        frame.render_widget(Paragraph::new("No running agent sessions").dim(), inner);
        return;
    }
    if app.selected_index().is_none() {
        frame.render_widget(Paragraph::new("No sessions match the search").dim(), inner);
        return;
    }
    let columns = visible_columns(inner.width);
    let widths = column_widths(&columns, inner.width);
    let header = Row::new(columns.iter().map(|&column| header_cell(app, column))).bold();
    let now = format::now();
    let rows = app.visible_sessions().map(|(session, session_match)| {
        let cell_context = CellContext {
            app,
            session,
            session_match,
            now,
        };
        let cells: Vec<Cell> = columns
            .iter()
            .zip(&widths)
            .map(|(&column, &width)| cell_context.cell(column, width))
            .collect();
        let row = Row::new(cells);
        if session.attention.is_inbox() {
            return row.bold();
        }
        row
    });
    let table = Table::new(rows, widths.iter().copied().map(Constraint::Length))
        .header(header)
        .column_spacing(COLUMN_SPACING)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::new().with_selected(app.selected_index());
    frame.render_stateful_widget(table, inner, &mut state);
}

/// The most important columns whose minimum widths fit, in display order. State and name
/// stay even when they do not fit.
fn visible_columns(table_width: u16) -> Vec<Column> {
    let mut columns = Vec::new();
    let mut used_width = 0;
    for column in COLUMNS_BY_PRIORITY {
        let spacing = if columns.is_empty() {
            0
        } else {
            COLUMN_SPACING
        };
        let needed_width = spacing + column.min_width();
        if used_width + needed_width > table_width && !column.is_always_shown() {
            break;
        }
        columns.push(column);
        used_width += needed_width;
    }
    columns.sort();
    columns
}

/// Every column gets its minimum; the rest is shared by fill weight, with the rounding
/// remainder going to the last fill column. Name absorbs any shortfall.
fn column_widths(columns: &[Column], table_width: u16) -> Vec<u16> {
    let spacing = COLUMN_SPACING * (columns.len() as u16).saturating_sub(1);
    let minimum_total: u16 = columns.iter().map(|column| column.min_width()).sum();
    let mut widths: Vec<u16> = columns.iter().map(|column| column.min_width()).collect();
    if minimum_total + spacing > table_width {
        let overflow = minimum_total + spacing - table_width;
        if let Some(name_position) = columns.iter().position(|&column| column == Column::Name) {
            widths[name_position] = widths[name_position].saturating_sub(overflow);
        }
        return widths;
    }
    let surplus = table_width - minimum_total - spacing;
    let total_weight: u16 = columns.iter().map(|column| column.fill_weight()).sum();
    if total_weight == 0 {
        return widths;
    }
    let mut handed_out = 0;
    for (width, column) in widths.iter_mut().zip(columns) {
        let share = surplus * column.fill_weight() / total_weight;
        *width += share;
        handed_out += share;
    }
    if let Some(last_fill) = columns.iter().rposition(|column| column.fill_weight() > 0) {
        widths[last_fill] += surplus - handed_out;
    }
    widths
}

fn header_cell(app: &App, column: Column) -> Cell<'static> {
    let order = app.sort_order();
    let is_sorted_by = !app.is_filtering() && column.sort_column() == Some(order.column);
    let mut title = column.title().to_owned();
    if is_sorted_by {
        title.push(format::sort_arrow(order.direction));
    }
    aligned_cell(column, Line::from(title))
}

fn aligned_cell(column: Column, line: Line<'static>) -> Cell<'static> {
    if column.is_numeric() {
        return Cell::from(line.right_aligned());
    }
    Cell::from(line)
}

struct CellContext<'a> {
    app: &'a App,
    session: &'a Session,
    session_match: &'a SessionMatch,
    now: EpochMillis,
}

impl CellContext<'_> {
    fn cell(&self, column: Column, width: u16) -> Cell<'static> {
        let session = self.session;
        match column {
            Column::State => state_cell(session),
            Column::Name => Cell::from(self.name_line()),
            Column::Directory => Cell::from(self.directory_line(width)),
            Column::Branch => Cell::from(owned_line(highlighted(
                session.git_branch.as_deref().unwrap_or_default(),
                self.session_match.highlights(Field::GitBranch),
            ))),
            Column::Host => Cell::from(format::location_tag(&session.location)),
            Column::Context => aligned_cell(column, context_line(session)),
            Column::Tokens => aligned_cell(
                column,
                Line::from(
                    known_total_tokens(session)
                        .map_or_else(|| MISSING.to_owned(), format::compact_count),
                ),
            ),
            Column::Cost => aligned_cell(
                column,
                Line::from(
                    session
                        .estimated_cost_usd
                        .map_or_else(|| MISSING.to_owned(), format::cost_amount),
                ),
            ),
            Column::Age => aligned_cell(
                column,
                Line::from(
                    session
                        .status_updated_at
                        .map_or_else(|| MISSING.to_owned(), |since| format::age(since, self.now)),
                ),
            ),
            Column::Task => Cell::from(self.task_line()),
        }
    }

    fn name_line(&self) -> Line<'static> {
        let session = self.session;
        let name = match session.title.as_deref() {
            Some(title) => highlighted(title, self.session_match.highlights(Field::Title)),
            None => highlighted(&session.name, self.session_match.highlights(Field::Name)),
        };
        let name = owned_line(name);
        if session.collect_errors.is_empty() {
            return name;
        }
        let mut spans = vec![Span::styled("! ", Style::new().fg(Color::LightRed).bold())];
        spans.extend(name.spans);
        Line::from(spans)
    }

    /// While a query is active, the directory is shown as the search matched it, `~/…`, cut
    /// from the left so the project name stays visible. Otherwise parents are abbreviated.
    fn directory_line(&self, column_width: u16) -> Line<'static> {
        let cwd = &self.session.cwd;
        if !self.app.is_filtering() {
            return Line::from(format::abbreviated_directory(cwd));
        }
        let directory = search::display_cwd(cwd, self.app.home());
        let (shown, highlights) = format::tail_truncate(
            &directory,
            self.session_match.highlights(Field::Cwd),
            column_width.into(),
        );
        owned_line(highlighted(&shown, &highlights))
    }

    fn task_line(&self) -> Line<'static> {
        let session = self.session;
        let (task_field, task_or_reason) = if session.attention.is_inbox() {
            (Field::WaitingReason, session.waiting_reason.as_deref())
        } else {
            (Field::CurrentTask, session.current_task.as_deref())
        };
        owned_line(highlighted(
            task_or_reason.unwrap_or_default(),
            self.session_match.highlights(task_field),
        ))
    }
}

fn context_line(session: &Session) -> Line<'static> {
    let Some(context) = session.context else {
        return Line::from(MISSING);
    };
    let percent = context.percent();
    Line::from(format::percent(percent).fg(charts::context_colour(percent)))
}

fn owned_line(line: Line<'_>) -> Line<'static> {
    Line::from(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.content.into_owned(), span.style))
            .collect::<Vec<_>>(),
    )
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
    let colour = attention_colour(session.attention);
    let style = if session.attention.is_inbox() {
        Style::new().fg(Color::Black).bg(colour)
    } else {
        Style::new().fg(colour)
    };
    Cell::from(Span::styled(state_label(session), style))
}

pub fn state_label(session: &Session) -> String {
    let mut label = attention_label(session.attention).to_owned();
    if session.attention_source == AttentionSource::Inferred {
        label.push('?');
    }
    label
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

pub fn attention_colour(attention: Attention) -> Color {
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
    fn every_column_fits_a_wide_table() {
        let columns = visible_columns(160);

        assert_eq!(columns.len(), COLUMNS_BY_PRIORITY.len());
    }

    #[test]
    fn an_80_column_terminal_drops_tokens_branch_and_host() {
        let columns = visible_columns(78);

        assert_eq!(
            columns,
            [
                Column::State,
                Column::Name,
                Column::Directory,
                Column::Context,
                Column::Cost,
                Column::Age,
                Column::Task,
            ]
        );
    }

    #[test]
    fn a_40_column_terminal_keeps_only_state_and_name() {
        let columns = visible_columns(38);

        assert_eq!(columns, [Column::State, Column::Name]);
    }

    #[test]
    fn state_and_name_stay_on_the_narrowest_table() {
        let columns = visible_columns(12);

        assert_eq!(columns, [Column::State, Column::Name]);
    }

    #[test]
    fn column_widths_fill_the_table_exactly() {
        for table_width in [40, 78, 118, 198] {
            let columns = visible_columns(table_width);

            let widths = column_widths(&columns, table_width);

            let spacing = COLUMN_SPACING * (widths.len() as u16 - 1);
            assert_eq!(
                widths.iter().sum::<u16>() + spacing,
                table_width,
                "{columns:?}"
            );
        }
    }

    #[test]
    fn columns_never_shrink_below_their_minimum_when_they_fit() {
        let columns = visible_columns(78);

        let widths = column_widths(&columns, 78);

        for (column, width) in columns.iter().zip(widths) {
            assert!(width >= column.min_width(), "{column:?} is {width}");
        }
    }
}
