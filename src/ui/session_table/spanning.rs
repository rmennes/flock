use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::super::theme::{self, COLUMN_SPACING, TABLE_HEADER_ROWS};
use super::super::{format, header};
use super::cells::{EXPANDED_MARKER, FOLDED_MARKER, PINNED_MARKER, SUMMARY_SEPARATOR, highlighted};
use crate::app::{App, Column, GroupRow, SubagentRow, TableRow};
use crate::model::{Session, Subagent};
use crate::search::{Field, SubagentMatch};

const RUNNING_ICON: &str = "● ";
const DONE_ICON: &str = "✓ ";

pub(super) struct ColumnLayout<'a> {
    pub(super) columns: &'a [Column],
    pub(super) widths: &'a [u16],
    pub(super) area: Rect,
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
pub(super) fn draw_spanning_text(
    frame: &mut Frame,
    app: &App,
    layout: &ColumnLayout,
    first_shown_row: usize,
) {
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

pub(super) fn group_name_line(
    group_row: &GroupRow,
    members: &[&Session],
    is_pinned: bool,
) -> Line<'static> {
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
pub(super) fn subagent_name_line(subagent_row: &SubagentRow, subagent: &Subagent) -> Line<'static> {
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
