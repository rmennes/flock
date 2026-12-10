use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

use super::format::{self, MISSING};
use super::{charts, header, panel};
use crate::app::{
    App, Column, EnabledColumns, Fold, GroupRow, SessionRow, SortColumn, SubagentRow, TableRow,
    ViewMode, Viewport,
};
use crate::model::{Attention, AttentionSource, EpochMillis, Session, Subagent};
use crate::search::{self, Field, SessionMatch, SubagentMatch};

const COLUMN_SPACING: u16 = 1;
const TABLE_HEADER_ROWS: u16 = 1;
const BORDER_COLOUR: Color = Color::Blue;
const PANEL_TITLE: &str = " sessions ";
const EMPTY_STATE: &str = "    ᵛ
  ᵛ   ᵛ
ᵛ       ᵛ

no agents in the air";
const EMPTY_STATE_ART_COLOUR: Color = Color::Cyan;
const FOLDED_MARKER: &str = "▸ ";
const EXPANDED_MARKER: &str = "▾ ";
/// Keeps leaf names aligned with the names after a fold marker.
const NO_MARKER: &str = "  ";
const PINNED_MARKER: &str = "★ ";
const RUNNING_ICON: &str = "● ";
const DONE_ICON: &str = "✓ ";
const SUMMARY_SEPARATOR: &str = " · ";
const SAME_MODEL_AS_SESSION: &str = "″";
const WORKTREE_MARKER: &str = " [WT]";

/// As the table narrows, columns drop from the end of this list first.
const COLUMNS_BY_PRIORITY: [Column; 13] = [
    Column::State,
    Column::Name,
    Column::Task,
    Column::Compaction,
    Column::Cost,
    Column::Repository,
    Column::Directory,
    Column::Age,
    Column::Model,
    Column::Tokens,
    Column::Context,
    Column::Branch,
    Column::Host,
];

impl Column {
    fn title(self) -> &'static str {
        match self {
            Column::State => "STATE",
            Column::Name => "NAME",
            Column::Repository => "REPO",
            Column::Directory => "DIR",
            Column::Branch => "BRANCH",
            Column::Host => "HOST",
            Column::Model => "MODEL",
            Column::Compaction => "CMP%",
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
            Column::Repository => 10,
            Column::Directory => 10,
            Column::Branch => 10,
            Column::Host => 8,
            Column::Model => 13,
            Column::Compaction => 5,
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
            Column::Repository | Column::Directory | Column::Branch => 2,
            _ => 0,
        }
    }

    fn sort_column(self) -> Option<SortColumn> {
        match self {
            Column::State => Some(SortColumn::Attention),
            Column::Name => Some(SortColumn::Name),
            Column::Compaction => Some(SortColumn::Compaction),
            Column::Context => Some(SortColumn::Context),
            Column::Tokens => Some(SortColumn::Tokens),
            Column::Cost => Some(SortColumn::Cost),
            Column::Age => Some(SortColumn::Age),
            Column::Repository
            | Column::Directory
            | Column::Branch
            | Column::Host
            | Column::Model
            | Column::Task => None,
        }
    }

    fn is_numeric(self) -> bool {
        matches!(
            self,
            Column::Compaction | Column::Context | Column::Tokens | Column::Cost | Column::Age
        )
    }

    /// Group, subagent and `+N earlier` rows draw their one line over these columns.
    fn is_under_spanning_text(self) -> bool {
        matches!(
            self,
            Column::State
                | Column::Name
                | Column::Repository
                | Column::Directory
                | Column::Branch
                | Column::Host
        )
    }
}

pub(super) fn viewport(area: Rect) -> Viewport {
    let inner = panel(PANEL_TITLE, BORDER_COLOUR).inner(area);
    Viewport {
        page_height: inner.height.saturating_sub(TABLE_HEADER_ROWS),
        max_scroll_offset: 0,
    }
}

pub(super) fn render(frame: &mut Frame, area: Rect, app: &App) {
    let inner = panel(PANEL_TITLE, BORDER_COLOUR).inner(area);
    let columns = visible_columns(app.enabled_columns(), inner.width);
    let has_table = app.selected_index().is_some();
    let dropped_count = if has_table {
        app.enabled_columns().count() - columns.len()
    } else {
        0
    };
    frame.render_widget(panel(panel_title(dropped_count), BORDER_COLOUR), area);
    if app.sessions().is_empty() {
        render_empty_state(frame, inner);
        return;
    }
    if !has_table {
        frame.render_widget(Paragraph::new("No sessions match the search").dim(), inner);
        return;
    }
    render_table(frame, inner, app, &columns);
}

/// Says how many enabled columns did not fit, so a narrow terminal does not hide them silently.
fn panel_title(dropped_count: usize) -> Line<'static> {
    if dropped_count == 0 {
        return Line::from(PANEL_TITLE);
    }
    let noun = if dropped_count == 1 { "col" } else { "cols" };
    Line::from(vec![
        PANEL_TITLE.into(),
        format!("· +{dropped_count} {noun} hidden ").dim(),
    ])
}

fn render_table(frame: &mut Frame, inner: Rect, app: &App, columns: &[Column]) {
    let widths = column_widths(columns, inner.width);
    let header = Row::new(columns.iter().map(|&column| header_cell(app, column))).bold();
    let layout = ColumnLayout {
        columns,
        widths: &widths,
        area: inner,
    };
    let now = EpochMillis::now();
    let rows = app.rows().iter().map(|row| match row {
        TableRow::Session(session_row) => session_table_row(app, session_row, &layout, now),
        TableRow::Group(group_row) => group_table_row(app, group_row, columns),
        TableRow::Subagent(subagent_row) => subagent_table_row(app, subagent_row, columns, now),
        TableRow::EarlierSubagents(_) => Row::new(columns.iter().map(|_| empty_cell())),
    });
    let table = Table::new(rows, widths.iter().copied().map(Constraint::Length))
        .header(header)
        .column_spacing(COLUMN_SPACING)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::new().with_selected(app.selected_index());
    frame.render_stateful_widget(table, inner, &mut state);
    draw_spanning_text(frame, app, &layout, state.offset());
}

struct ColumnLayout<'a> {
    columns: &'a [Column],
    widths: &'a [u16],
    area: Rect,
}

impl ColumnLayout<'_> {
    /// Offset of `column` from the table's left edge, or the table width when it is hidden.
    fn x_of(&self, column: Column) -> u16 {
        let mut x = 0;
        for (&shown, &width) in self.columns.iter().zip(self.widths) {
            if shown == column {
                return x;
            }
            x += width + COLUMN_SPACING;
        }
        x.saturating_sub(COLUMN_SPACING)
    }

    /// Where the spanning text ends: before the first column it must not cover, or at the
    /// table's right edge.
    fn text_end(&self) -> u16 {
        let first_uncovered = self
            .columns
            .iter()
            .find(|column| !column.is_under_spanning_text());
        first_uncovered.map_or_else(
            || self.width(),
            |&column| self.x_of(column).saturating_sub(COLUMN_SPACING),
        )
    }

    fn width(&self) -> u16 {
        let spacing = COLUMN_SPACING * (self.widths.len() as u16).saturating_sub(1);
        self.widths.iter().sum::<u16>() + spacing
    }
}

/// Group, subagent and `+N earlier` rows describe themselves in one line that runs across the
/// text columns. A table cell cannot span columns, so the line is drawn over the table.
fn draw_spanning_text(frame: &mut Frame, app: &App, layout: &ColumnLayout, first_shown_row: usize) {
    let inner = layout.area;
    let body_top = inner.y + TABLE_HEADER_ROWS;
    let body_height = usize::from(inner.height.saturating_sub(TABLE_HEADER_ROWS));
    let text_end = layout.text_end();
    let shown_rows = app
        .rows()
        .iter()
        .enumerate()
        .skip(first_shown_row)
        .take(body_height);
    for (row_index, row) in shown_rows {
        let Some((start_column, line)) = spanning_line(app, row) else {
            continue;
        };
        let start = layout.x_of(start_column);
        let y = body_top + u16::try_from(row_index - first_shown_row).unwrap_or(u16::MAX);
        frame
            .buffer_mut()
            .set_line(inner.x + start, y, &line, text_end.saturating_sub(start));
    }
}

fn spanning_line(app: &App, row: &TableRow) -> Option<(Column, Line<'static>)> {
    match row {
        TableRow::Session(_) => None,
        TableRow::Group(group_row) => {
            let members: Vec<&Session> = group_row
                .session_indices
                .iter()
                .map(|&session_index| &app.sessions()[session_index])
                .collect();
            let is_pinned = app.is_group_row_pinned(group_row);
            Some((
                Column::State,
                group_name_line(group_row, &members, is_pinned),
            ))
        }
        TableRow::Subagent(subagent_row) => {
            let subagent =
                &app.sessions()[subagent_row.session_index].subagents[subagent_row.subagent_index];
            Some((Column::Name, subagent_name_line(subagent_row, subagent)))
        }
        TableRow::EarlierSubagents(earlier_row) => Some((
            Column::Name,
            Line::from(vec![
                earlier_row.tree_prefix.clone().dim(),
                format!("+{} earlier", earlier_row.hidden_count).dim(),
            ]),
        )),
    }
}

/// The mark's birds centre line by line, so the V keeps its shape at any width.
fn render_empty_state(frame: &mut Frame, area: Rect) {
    let mut lines: Vec<Line> = EMPTY_STATE
        .lines()
        .map(|line| Line::from(line.trim_start().fg(EMPTY_STATE_ART_COLOUR)))
        .collect();
    if let Some(text_line) = lines.last_mut() {
        *text_line = text_line
            .clone()
            .style(Style::new().add_modifier(Modifier::DIM));
    }
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let [centred_area] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(area);
    frame.render_widget(Paragraph::new(lines).centered(), centred_area);
}

fn session_table_row(
    app: &App,
    session_row: &SessionRow,
    layout: &ColumnLayout,
    now: EpochMillis,
) -> Row<'static> {
    let session = &app.sessions()[session_row.session_index];
    let cell_context = CellContext {
        app,
        session,
        session_row,
        session_match: &session_row.session_match,
        now,
    };
    let cells: Vec<Cell> = layout
        .columns
        .iter()
        .zip(layout.widths)
        .map(|(&column, &width)| cell_context.cell(column, width))
        .collect();
    let row = Row::new(cells);
    if session.attention.is_inbox() {
        return row.bold();
    }
    row
}

fn group_table_row(app: &App, group_row: &GroupRow, columns: &[Column]) -> Row<'static> {
    let members: Vec<&Session> = group_row
        .session_indices
        .iter()
        .map(|&session_index| &app.sessions()[session_index])
        .collect();
    let cells = columns.iter().map(|&column| match column {
        Column::Tokens => aligned_cell(
            column,
            Line::from(format::compact_count(
                members
                    .iter()
                    .filter_map(|session| session.known_total_tokens())
                    .sum(),
            )),
        ),
        Column::Cost => aligned_cell(column, Line::from(cost_sum(&members))),
        _ => empty_cell(),
    });
    Row::new(cells.collect::<Vec<_>>())
}

fn group_name_line(group_row: &GroupRow, members: &[&Session], is_pinned: bool) -> Line<'static> {
    let marker = if group_row.is_expanded {
        EXPANDED_MARKER
    } else {
        FOLDED_MARKER
    };
    let session_count = members.len();
    let session_noun = if session_count == 1 {
        "session"
    } else {
        "sessions"
    };
    let inbox_count = members
        .iter()
        .filter(|session| session.attention.is_inbox())
        .count();
    let mut spans = vec![marker.into()];
    if is_pinned {
        spans.push(Span::styled(PINNED_MARKER, Style::new().fg(Color::Yellow)));
    }
    spans.extend([
        group_row.group.label.clone().bold(),
        format!(
            "  {session_count} {session_noun}{SUMMARY_SEPARATOR}{}{SUMMARY_SEPARATOR}",
            header::total_cost(members)
        )
        .dim(),
    ]);
    let inbox = format!("{inbox_count} need you");
    spans.push(if inbox_count > 0 {
        inbox.red().bold()
    } else {
        inbox.dim()
    });
    Line::from(spans)
}

fn cost_sum(sessions: &[&Session]) -> String {
    let known_costs: Vec<f64> = sessions
        .iter()
        .filter_map(|session| session.estimated_cost_usd)
        .collect();
    if known_costs.is_empty() {
        return MISSING.to_owned();
    }
    format::cost_amount(known_costs.iter().sum())
}

fn subagent_table_row(
    app: &App,
    subagent_row: &SubagentRow,
    columns: &[Column],
    now: EpochMillis,
) -> Row<'static> {
    let session = &app.sessions()[subagent_row.session_index];
    let subagent = &session.subagents[subagent_row.subagent_index];
    let cells = columns.iter().map(|&column| match column {
        Column::Model if shows_same_model(subagent, session) => {
            Cell::from(SAME_MODEL_AS_SESSION.dim())
        }
        Column::Model => Cell::from(model_span(subagent.model.as_deref())),
        Column::Tokens => aligned_cell(
            column,
            Line::from(
                Some(subagent.tokens.total())
                    .filter(|&total| total > 0)
                    .map_or_else(|| MISSING.to_owned(), format::compact_count),
            ),
        ),
        Column::Cost => aligned_cell(
            column,
            Line::from(
                subagent
                    .estimated_cost_usd
                    .map_or_else(|| MISSING.to_owned(), format::cost_amount),
            ),
        ),
        Column::Age => aligned_cell(
            column,
            Line::from(
                subagent
                    .last_activity_at
                    .map_or_else(|| MISSING.to_owned(), |since| format::age(since, now)),
            ),
        ),
        _ => empty_cell(),
    });
    Row::new(cells.collect::<Vec<_>>())
}

/// `├─ ● Explore find the auth handlers`, with the description dimmed.
fn subagent_name_line(subagent_row: &SubagentRow, subagent: &Subagent) -> Line<'static> {
    let no_highlights: &[u32] = &[];
    let highlights = |field: Field| {
        subagent_row
            .subagent_match
            .as_ref()
            .map_or(no_highlights, |subagent_match: &SubagentMatch| {
                subagent_match.highlights(field)
            })
            .to_vec()
    };
    let icon = if subagent.is_running {
        RUNNING_ICON.green()
    } else {
        DONE_ICON.dim()
    };
    let mut spans = vec![subagent_row.tree_prefix.clone().dim(), icon];
    spans.extend(
        owned_line(highlighted(
            &subagent.agent_type,
            &highlights(Field::AgentType),
        ))
        .spans,
    );
    if let Some(description) = &subagent.description {
        spans.push(" ".into());
        spans.extend(
            owned_line(highlighted(
                description,
                &highlights(Field::AgentDescription),
            ))
            .spans
            .into_iter()
            .map(|span| span.dim()),
        );
    }
    Line::from(spans)
}

/// ratatui's `Table` skips a `Cell::default()`, shifting the cells after it one column left.
fn empty_cell() -> Cell<'static> {
    Cell::from("")
}

/// The most important enabled columns whose minimum widths fit, in display order. State and
/// name stay even when they do not fit.
fn visible_columns(enabled: &EnabledColumns, table_width: u16) -> Vec<Column> {
    let mut columns = Vec::new();
    let mut used_width = 0;
    let enabled_by_priority = COLUMNS_BY_PRIORITY
        .into_iter()
        .filter(|&column| enabled.contains(column));
    for column in enabled_by_priority {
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
    session_row: &'a SessionRow,
    session_match: &'a SessionMatch,
    now: EpochMillis,
}

impl CellContext<'_> {
    fn cell(&self, column: Column, width: u16) -> Cell<'static> {
        let session = self.session;
        match column {
            Column::State => state_cell(session),
            Column::Name => Cell::from(self.name_line()),
            Column::Repository => Cell::from(self.repository_line()),
            Column::Directory => Cell::from(self.directory_line(width)),
            Column::Branch => Cell::from(owned_line(highlighted(
                session.git_branch.as_deref().unwrap_or_default(),
                self.session_match.highlights(Field::GitBranch),
            ))),
            Column::Host => Cell::from(format::location_tag(&session.location, usize::from(width))),
            Column::Model => Cell::from(self.model_line()),
            Column::Compaction => aligned_cell(column, compaction_line(session)),
            Column::Context => aligned_cell(column, context_line(session)),
            Column::Tokens => aligned_cell(
                column,
                Line::from(
                    session
                        .known_total_tokens()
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
        let name = match (session.nickname.as_deref(), session.title.as_deref()) {
            (Some(nickname), _) => {
                highlighted(nickname, self.session_match.highlights(Field::Nickname))
            }
            (None, Some(title)) => highlighted(title, self.session_match.highlights(Field::Title)),
            (None, None) => highlighted(&session.name, self.session_match.highlights(Field::Name)),
        };
        let mut spans = vec![Span::raw(self.fold_marker())];
        if self.app.is_session_row_pinned(self.session_row) {
            spans.push(Span::styled(PINNED_MARKER, Style::new().fg(Color::Yellow)));
        }
        if !session.collect_errors.is_empty() {
            spans.push(Span::styled("! ", Style::new().fg(Color::LightRed).bold()));
        }
        spans.extend(owned_line(name).spans);
        Line::from(spans)
    }

    fn fold_marker(&self) -> &'static str {
        match self.session_row.fold {
            Fold::Folded => FOLDED_MARKER,
            Fold::Expanded => EXPANDED_MARKER,
            Fold::Leaf if self.app.view() == ViewMode::Tree => NO_MARKER,
            Fold::Leaf if self.session_row.group_row.is_some() => NO_MARKER,
            Fold::Leaf => "",
        }
    }

    fn repository_line(&self) -> Line<'static> {
        let Some(repository) = self.app.repository_of(self.session) else {
            return Line::default();
        };
        let mut spans = vec![Span::raw(repository.name.clone())];
        if repository.is_worktree {
            spans.push(WORKTREE_MARKER.dim());
        }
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

    /// A folded session counts the subagents that run another model, which its tree would
    /// otherwise show.
    fn model_line(&self) -> Line<'static> {
        let session = self.session;
        let model = model_span(session.model.as_deref());
        if self.session_row.fold != Fold::Folded {
            return Line::from(model);
        }
        let other_model_count = session
            .subagents
            .iter()
            .filter(|subagent| subagent.model.is_some() && !shows_same_model(subagent, session))
            .count();
        if other_model_count == 0 {
            return Line::from(model);
        }
        Line::from(vec![model, format!(" +{other_model_count}").dim()])
    }

    fn task_line(&self) -> Line<'static> {
        let session = self.session;
        let (task_field, task_or_reason) = if session.attention.is_inbox() {
            (Field::WaitingReason, session.waiting_reason.as_deref())
        } else {
            (Field::CurrentTask, session.current_task.as_deref())
        };
        let task = owned_line(highlighted(
            task_or_reason.unwrap_or_default(),
            self.session_match.highlights(task_field),
        ));
        if self.session_row.fold != Fold::Folded {
            return task;
        }
        let mut spans = vec![format!("{}  ", subagent_summary(&session.subagents)).dim()];
        spans.extend(task.spans);
        Line::from(spans)
    }
}

/// `27 subagents · 2 running`.
fn subagent_summary(subagents: &[Subagent]) -> String {
    let running_count = subagents
        .iter()
        .filter(|subagent| subagent.is_running)
        .count();
    let noun = if subagents.len() == 1 {
        "subagent"
    } else {
        "subagents"
    };
    let mut summary = format!("{} {noun}", subagents.len());
    if running_count > 0 {
        summary.push_str(&format!("{SUMMARY_SEPARATOR}{running_count} running"));
    }
    summary
}

/// Snapshot dates and the `[1m]` marker are not shown, so they do not count as a difference.
fn shows_same_model(subagent: &Subagent, session: &Session) -> bool {
    let label = |model: &Option<String>| model.as_deref().map(format::model_label);
    label(&subagent.model) == label(&session.model)
}

fn model_span(model: Option<&str>) -> Span<'static> {
    let Some(model) = model else {
        return Span::raw(MISSING);
    };
    let label = format::model_label(model);
    let style = model_style(&label);
    Span::styled(label, style)
}

/// Dimmed, so the family colours stay apart from the state colours.
fn model_style(label: &str) -> Style {
    let family = label.split_once(' ').map(|(family, _)| family);
    let colour = match family {
        Some("opus") => Color::Magenta,
        Some("sonnet") => Color::Cyan,
        Some("haiku") => Color::Green,
        _ => return Style::new(),
    };
    Style::new().fg(colour).add_modifier(Modifier::DIM)
}

fn context_line(session: &Session) -> Line<'static> {
    let Some(context) = session.context else {
        return Line::from(MISSING);
    };
    let percent = context.percent();
    Line::from(format::percent(percent).fg(charts::context_colour(percent)))
}

fn compaction_line(session: &Session) -> Line<'static> {
    let Some(context) = session.context else {
        return Line::from(MISSING);
    };
    let percent = context.auto_compact_percent();
    let mut spans = Vec::new();
    if context.auto_compact_window.source.is_estimate() {
        spans.push(format::ESTIMATE_MARKER.dim());
    }
    spans.push(format::percent(percent).fg(charts::context_colour(percent)));
    Line::from(spans)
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

pub(super) fn state_label(session: &Session) -> String {
    let mut label = attention_label(session.attention).to_owned();
    if session.attention_source == AttentionSource::Inferred
        && session.attention != Attention::Background
    {
        label.push('?');
    }
    if session.attention == Attention::Unread && session.ends_with_question() {
        label.push_str(" ?");
    }
    label
}

fn attention_label(attention: Attention) -> &'static str {
    match attention {
        Attention::Working => "working",
        Attention::NeedsPermission => "permission",
        Attention::NeedsAnswer => "question",
        Attention::Unread => "unread",
        Attention::Background => "background",
        Attention::Idle => "idle",
        Attention::Errored => "error",
        Attention::Ended => "ended",
    }
}

pub(super) fn attention_colour(attention: Attention) -> Color {
    match attention {
        Attention::NeedsPermission => Color::Red,
        Attention::NeedsAnswer => Color::Yellow,
        Attention::Unread => Color::Cyan,
        Attention::Background => Color::Magenta,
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
    fn background_state_is_not_marked_as_a_guess() {
        let session = Session {
            attention: Attention::Background,
            attention_source: AttentionSource::Inferred,
            ..Session::default()
        };

        assert_eq!(state_label(&session), "background");
    }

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

    fn unread_session(last_answer: &str) -> Session {
        Session {
            attention: Attention::Unread,
            attention_source: AttentionSource::Reported,
            last_answer: Some(last_answer.into()),
            ..Session::default()
        }
    }

    #[test]
    fn unread_state_is_cyan_without_a_background() {
        let cell = state_cell(&unread_session("Done."));

        assert_eq!(
            cell,
            Cell::from(Span::styled("unread", Style::new().fg(Color::Cyan)))
        );
    }

    #[test]
    fn an_unread_session_ending_in_a_question_shows_a_question_marker() {
        assert_eq!(state_label(&unread_session("Shall I proceed?")), "unread ?");
    }

    #[test]
    fn an_idle_session_ending_in_a_question_shows_no_marker() {
        let session = Session {
            attention: Attention::Idle,
            attention_source: AttentionSource::Reported,
            last_answer: Some("Shall I proceed?".into()),
            ..Session::default()
        };

        assert_eq!(state_label(&session), "idle");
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

    fn visible_default_columns(table_width: u16) -> Vec<Column> {
        visible_columns(&EnabledColumns::default(), table_width)
    }

    #[test]
    fn every_default_column_fits_a_wide_table() {
        let enabled = EnabledColumns::default();

        let columns = visible_columns(&enabled, 160);

        assert_eq!(columns.len(), enabled.count());
    }

    #[test]
    fn a_shown_repository_column_sits_right_after_the_name() {
        let enabled = EnabledColumns::with_changes(&[Column::Repository], &[]);

        let columns = visible_columns(&enabled, 160);

        assert_eq!(
            columns[..3],
            [Column::State, Column::Name, Column::Repository]
        );
    }

    #[test]
    fn a_hidden_column_leaves_its_width_to_the_next_most_important_one() {
        let enabled = EnabledColumns::with_changes(&[], &[Column::Directory]);

        let columns = visible_columns(&enabled, 78);

        assert_eq!(
            columns,
            [
                Column::State,
                Column::Name,
                Column::Model,
                Column::Compaction,
                Column::Cost,
                Column::Age,
                Column::Task,
            ]
        );
    }

    #[test]
    fn an_80_column_terminal_keeps_compaction_but_drops_context_tokens_branch_and_host() {
        let columns = visible_default_columns(78);

        assert_eq!(
            columns,
            [
                Column::State,
                Column::Name,
                Column::Directory,
                Column::Compaction,
                Column::Cost,
                Column::Age,
                Column::Task,
            ]
        );
    }

    #[test]
    fn a_40_column_terminal_keeps_only_state_and_name() {
        let columns = visible_default_columns(38);

        assert_eq!(columns, [Column::State, Column::Name]);
    }

    #[test]
    fn state_and_name_stay_on_the_narrowest_table() {
        let columns = visible_default_columns(12);

        assert_eq!(columns, [Column::State, Column::Name]);
    }

    #[test]
    fn column_widths_fill_the_table_exactly() {
        for table_width in [40, 78, 118, 198] {
            let columns = visible_default_columns(table_width);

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
        let columns = visible_default_columns(78);

        let widths = column_widths(&columns, 78);

        for (column, width) in columns.iter().zip(widths) {
            assert!(width >= column.min_width(), "{column:?} is {width}");
        }
    }
}
