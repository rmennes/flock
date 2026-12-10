use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::super::theme::{COLUMN_SPACING, TABLE_HEADER_ROWS};
use crate::app::Column;

pub(super) struct ColumnLayout<'a> {
    pub(super) columns: &'a [Column],
    pub(super) widths: &'a [u16],
    pub(super) area: Rect,
}

pub(super) struct SpanningText {
    pub(super) start: Column,
    pub(super) line: Line<'static>,
}

impl ColumnLayout<'_> {
    /// How many leading columns the spanning text of group, subagent and `+N earlier` rows runs
    /// over; the columns after them keep their own cells.
    pub(super) fn spanned_column_count(&self) -> usize {
        self.columns
            .iter()
            .take_while(|column| column.is_under_spanning_text())
            .count()
    }

    pub(super) fn trailing_columns(&self) -> &[Column] {
        &self.columns[self.spanned_column_count()..]
    }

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

    /// Where the spanning text ends: before the first trailing column, or at the table's right
    /// edge.
    fn text_end(&self) -> u16 {
        match self.trailing_columns().first() {
            Some(&column) => self.x_of(column).saturating_sub(COLUMN_SPACING),
            None => self.width(),
        }
    }

    fn width(&self) -> u16 {
        let spacing = COLUMN_SPACING * (self.widths.len() as u16).saturating_sub(1);
        self.widths.iter().sum::<u16>() + spacing
    }
}

/// A table cell cannot span columns, so each spanning line is drawn over the table. `rows`
/// holds one entry per table row, in order.
pub(super) fn draw_spanning_text(
    frame: &mut Frame,
    layout: &ColumnLayout,
    rows: &[Option<SpanningText>],
    first_shown_row: usize,
) {
    let inner = layout.area;
    let body_top = inner.y + TABLE_HEADER_ROWS;
    let body_height = usize::from(inner.height.saturating_sub(TABLE_HEADER_ROWS));
    let text_end = layout.text_end();
    let shown_rows = rows
        .iter()
        .enumerate()
        .skip(first_shown_row)
        .take(body_height);
    for (row_index, row) in shown_rows {
        let Some(spanning) = row else {
            continue;
        };
        let start = layout.x_of(spanning.start);
        let y = body_top + u16::try_from(row_index - first_shown_row).unwrap_or(u16::MAX);
        frame.buffer_mut().set_line(
            inner.x + start,
            y,
            &spanning.line,
            text_end.saturating_sub(start),
        );
    }
}
