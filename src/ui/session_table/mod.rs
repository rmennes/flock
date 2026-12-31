mod cells;
mod columns;
mod rows;
mod spanning;

use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

use self::cells::aligned_cell;
use self::columns::{column_widths, visible_columns};
use self::rows::RowRenderer;
use self::spanning::{ColumnLayout, draw_spanning_text};
use super::format;
use super::panel;
use super::theme::{self, COLUMN_SPACING, TABLE_HEADER_ROWS};
use crate::app::{App, Column, Viewport};
use crate::model::EpochMillis;

const PANEL_TITLE: &str = " sessions ";
const EMPTY_STATE: &str = "    ᵛ
  ᵛ   ᵛ
ᵛ       ᵛ

no agents in the air";
const EMPTY_STATE_ART_COLOUR: Color = Color::Cyan;

pub(super) fn viewport(area: Rect) -> Viewport {
    let inner = panel(PANEL_TITLE, theme::TABLE_BORDER).inner(area);
    Viewport {
        page_height: inner.height.saturating_sub(TABLE_HEADER_ROWS),
        max_scroll_offset: 0,
    }
}

pub(super) fn render(frame: &mut Frame, area: Rect, app: &App) {
    let inner = panel(PANEL_TITLE, theme::TABLE_BORDER).inner(area);
    let enabled = app.table_columns();
    let columns = visible_columns(&enabled, inner.width);
    let has_visible_rows = app.selected_index().is_some();
    let hidden_count = if has_visible_rows {
        enabled.count() - columns.len()
    } else {
        0
    };
    let title = panel_title(hidden_count, app.hidden_idle_count());
    frame.render_widget(panel(title, theme::TABLE_BORDER), area);
    if app.sessions().is_empty() {
        render_empty_state(frame, inner);
        return;
    }
    if !has_visible_rows {
        let reason = if app.hidden_idle_count() > 0 {
            "Every session has been idle too long to show (hide_idle_after_mins)"
        } else {
            "No sessions match the search"
        };
        frame.render_widget(Paragraph::new(reason).dim(), inner);
        return;
    }
    render_table(frame, inner, app, &columns);
}

/// Says what the table leaves out, so neither a narrow terminal nor idle hiding does it
/// silently.
fn panel_title(hidden_column_count: usize, hidden_idle_count: usize) -> Line<'static> {
    let mut spans = vec![PANEL_TITLE.into()];
    if hidden_column_count > 0 {
        let columns = format::count_noun(hidden_column_count, "col");
        spans.push(format!("· +{columns} hidden ").dim());
    }
    if hidden_idle_count > 0 {
        spans.push(format!("· {hidden_idle_count} idle hidden ").dim());
    }
    Line::from(spans)
}

fn render_table(frame: &mut Frame, inner: Rect, app: &App, columns: &[Column]) {
    let widths = column_widths(columns, inner.width);
    let header = Row::new(columns.iter().map(|&column| header_cell(app, column))).bold();
    let layout = ColumnLayout {
        columns,
        widths: &widths,
        area: inner,
    };
    let renderer = RowRenderer {
        app,
        layout: &layout,
        now: EpochMillis::now(),
    };
    let (rows, spanning_texts): (Vec<Row>, Vec<_>) = app
        .rows()
        .iter()
        .map(|row| renderer.render(row).into_table_row(&layout))
        .unzip();
    let table = Table::new(rows, widths.iter().copied().map(Constraint::Length))
        .header(header)
        .column_spacing(COLUMN_SPACING)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::new().with_selected(app.selected_index());
    frame.render_stateful_widget(table, inner, &mut state);
    draw_spanning_text(frame, &layout, &spanning_texts, state.offset());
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

fn header_cell(app: &App, column: Column) -> Cell<'static> {
    let order = app.sort_order();
    let is_sorted_by = !app.is_filtering() && column.sort_column() == Some(order.column);
    let mut title = column.title().to_owned();
    if is_sorted_by {
        title.push(format::sort_arrow(order.direction));
    }
    aligned_cell(column, Line::from(title))
}
