use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Row};

use super::super::{format, header, theme};
use super::cells::{
    CellContext, EXPANDED_MARKER, FOLDED_MARKER, PINNED_MARKER, SAME_MODEL_AS_SESSION,
    SUMMARY_SEPARATOR, aligned_cell, empty_cell, highlighted, model_span, shows_same_model,
};
use super::spanning::{ColumnLayout, SpanningText};
use crate::app::{App, Column, GroupRow, SessionRow, SubagentRow, TableRow};
use crate::model::{EpochMillis, Session, Subagent, TokenUsage};
use crate::search::{Field, SubagentMatch};

const RUNNING_ICON: &str = "● ";
const DONE_ICON: &str = "✓ ";

/// What one table row looks like: a cell per column, or one line spanning the leading columns
/// followed by the cells of the trailing columns.
pub(super) enum RowRender {
    Cells {
        cells: Vec<Cell<'static>>,
        is_bold: bool,
    },
    Spanning {
        start: Column,
        line: Line<'static>,
        trailing_cells: Vec<Cell<'static>>,
    },
}

impl RowRender {
    pub(super) fn into_table_row(
        self,
        layout: &ColumnLayout,
    ) -> (Row<'static>, Option<SpanningText>) {
        match self {
            Self::Cells { cells, is_bold } => {
                let row = Row::new(cells);
                (if is_bold { row.bold() } else { row }, None)
            }
            Self::Spanning {
                start,
                line,
                trailing_cells,
            } => {
                let spanned_cells = (0..layout.spanned_column_count()).map(|_| empty_cell());
                let row = Row::new(spanned_cells.chain(trailing_cells));
                (row, Some(SpanningText { start, line }))
            }
        }
    }
}

pub(super) struct RowRenderer<'a> {
    pub(super) app: &'a App,
    pub(super) layout: &'a ColumnLayout<'a>,
    pub(super) now: EpochMillis,
}

impl RowRenderer<'_> {
    pub(super) fn render(&self, row: &TableRow) -> RowRender {
        match row {
            TableRow::Session(session_row) => self.session(session_row),
            TableRow::Group(group_row) => self.group(group_row),
            TableRow::Subagent(subagent_row) => self.subagent(subagent_row),
            TableRow::EarlierSubagents(earlier_row) => {
                self.earlier_subagents(&earlier_row.tree_prefix, earlier_row.hidden_count)
            }
        }
    }

    fn session(&self, session_row: &SessionRow) -> RowRender {
        let session = &self.app.sessions()[session_row.session_index];
        let cell_context = CellContext {
            app: self.app,
            session,
            session_row,
            session_match: &session_row.session_match,
            now: self.now,
        };
        let cells = self
            .layout
            .columns
            .iter()
            .zip(self.layout.widths)
            .map(|(&column, &width)| cell_context.cell(column, width))
            .collect();
        RowRender::Cells {
            cells,
            is_bold: session.attention.is_inbox(),
        }
    }

    fn group(&self, group_row: &GroupRow) -> RowRender {
        let members: Vec<&Session> = group_row
            .session_indices
            .iter()
            .map(|&session_index| &self.app.sessions()[session_index])
            .collect();
        let is_pinned = self.app.is_group_row_pinned(group_row);
        let trailing_cells = self
            .layout
            .trailing_columns()
            .iter()
            .map(|&column| match column {
                Column::Tokens => aligned_cell(
                    column,
                    Line::from(format::tokens_or_missing(format::total_known_tokens(
                        &members,
                    ))),
                ),
                Column::CacheHit => aligned_cell(
                    column,
                    Line::from(format::percent_or_missing(
                        members
                            .iter()
                            .map(|session| session.tokens)
                            .fold(TokenUsage::default(), std::ops::Add::add)
                            .cache_hit_percent(),
                    )),
                ),
                Column::Cost => aligned_cell(
                    column,
                    Line::from(format::cost_or_missing(format::total_known_cost(&members))),
                ),
                _ => empty_cell(),
            })
            .collect();
        RowRender::Spanning {
            start: Column::State,
            line: group_name_line(group_row, &members, is_pinned),
            trailing_cells,
        }
    }

    fn subagent(&self, subagent_row: &SubagentRow) -> RowRender {
        let session = &self.app.sessions()[subagent_row.session_index];
        let subagent = &session.subagents[subagent_row.subagent_index];
        let trailing_cells = self
            .layout
            .trailing_columns()
            .iter()
            .map(|&column| match column {
                Column::Model if shows_same_model(subagent, session) => {
                    Cell::from(SAME_MODEL_AS_SESSION.dim())
                }
                Column::Model => Cell::from(model_span(subagent.model.as_deref())),
                Column::Tokens => aligned_cell(
                    column,
                    Line::from(format::tokens_or_missing(
                        Some(subagent.tokens.total()).filter(|&total| total > 0),
                    )),
                ),
                Column::CacheHit => aligned_cell(
                    column,
                    Line::from(format::percent_or_missing(
                        subagent.tokens.cache_hit_percent(),
                    )),
                ),
                Column::Cost => aligned_cell(
                    column,
                    Line::from(format::cost_or_missing(subagent.estimated_cost_usd)),
                ),
                Column::Age => aligned_cell(
                    column,
                    Line::from(format::age_or_missing(subagent.last_activity_at, self.now)),
                ),
                _ => empty_cell(),
            })
            .collect();
        RowRender::Spanning {
            start: Column::Name,
            line: subagent_name_line(subagent_row, subagent),
            trailing_cells,
        }
    }

    fn earlier_subagents(&self, tree_prefix: &str, hidden_count: usize) -> RowRender {
        RowRender::Spanning {
            start: Column::Name,
            line: Line::from(vec![
                tree_prefix.to_owned().dim(),
                format!("+{hidden_count} earlier").dim(),
            ]),
            trailing_cells: self
                .layout
                .trailing_columns()
                .iter()
                .map(|_| empty_cell())
                .collect(),
        }
    }
}

fn group_name_line(group_row: &GroupRow, members: &[&Session], is_pinned: bool) -> Line<'static> {
    let marker = if group_row.is_expanded {
        EXPANDED_MARKER
    } else {
        FOLDED_MARKER
    };
    let inbox_count = members
        .iter()
        .filter(|session| session.attention.is_inbox())
        .count();
    let mut spans = vec![marker.into()];
    if is_pinned {
        spans.push(Span::styled(PINNED_MARKER, theme::pin_marker()));
    }
    spans.extend([
        group_row.group.label.clone().bold(),
        format!(
            "  {}{SUMMARY_SEPARATOR}{}{SUMMARY_SEPARATOR}",
            format::count_noun(members.len(), "session"),
            header::total_cost(members)
        )
        .dim(),
        format::need_you_span(inbox_count),
    ]);
    Line::from(spans)
}

/// `├─ ● Explore find the auth handlers`, with the description dimmed.
fn subagent_name_line(subagent_row: &SubagentRow, subagent: &Subagent) -> Line<'static> {
    let highlights = |field: Field| {
        subagent_row
            .subagent_match
            .as_ref()
            .map_or(&[][..], |subagent_match: &SubagentMatch| {
                subagent_match.highlights(field)
            })
    };
    let icon = if subagent.is_running {
        RUNNING_ICON.green()
    } else {
        DONE_ICON.dim()
    };
    let mut spans = vec![subagent_row.tree_prefix.clone().dim(), icon];
    spans.extend(highlighted(&subagent.agent_type, highlights(Field::AgentType)).spans);
    if let Some(description) = &subagent.description {
        spans.push(" ".into());
        spans.extend(
            highlighted(description, highlights(Field::AgentDescription))
                .spans
                .into_iter()
                .map(|span| span.dim()),
        );
    }
    Line::from(spans)
}
