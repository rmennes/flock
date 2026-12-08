mod charts;
mod context_panel;
mod detail;
mod detail_view;
mod footer;
mod format;
mod header;
mod help_popup;
mod layout;
mod search_bar;
mod session_table;
mod usage_panel;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType};

use crate::app::{App, DetailViewport};

const HEADER_ROWS: u16 = 1;
const FOOTER_ROWS: u16 = 1;
/// Below this width the context panel leaves the overview band to the usage panel.
const CONTEXT_PANEL_MIN_WIDTH: u16 = 60;

pub fn render(frame: &mut Frame, app: &App) {
    if app.detail_view().is_some() {
        detail_view::render(frame, app);
    } else {
        render_dashboard(frame, app);
    }
    if app.is_help_open() {
        help_popup::render(frame, app);
    }
}

/// What the full detail view shows for `frame_area`, so the app can clamp its scrolling.
pub fn detail_viewport(app: &App, frame_area: Rect) -> DetailViewport {
    detail_view::viewport(app, frame_area)
}

fn render_dashboard(frame: &mut Frame, app: &App) {
    let search_bar_height = u16::from(app.search_query().is_some());
    let [header_area, body_area, search_bar_area, footer_area] = Layout::vertical([
        Constraint::Length(HEADER_ROWS),
        Constraint::Fill(1),
        Constraint::Length(search_bar_height),
        Constraint::Length(FOOTER_ROWS),
    ])
    .areas(frame.area());
    let table_rows = u16::try_from(app.rows().len()).unwrap_or(u16::MAX);
    let heights = layout::dashboard_heights(body_area.height, table_rows);
    let [overview_area, table_area, detail_area] = Layout::vertical([
        Constraint::Length(heights.overview),
        Constraint::Length(heights.table),
        Constraint::Length(heights.detail),
    ])
    .areas(body_area);

    header::render(frame, header_area, app);
    render_overview(frame, overview_area, app);
    session_table::render(frame, table_area, app);
    if let Some(query) = app.search_query() {
        search_bar::render(frame, search_bar_area, app, query);
    }
    detail::render(frame, detail_area, app);
    footer::render(frame, footer_area, app);
}

fn render_overview(frame: &mut Frame, area: Rect, app: &App) {
    if area.is_empty() {
        return;
    }
    if area.width < CONTEXT_PANEL_MIN_WIDTH {
        usage_panel::render(frame, area, app);
        return;
    }
    let [usage_area, context_area] =
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(area);
    usage_panel::render(frame, usage_area, app);
    context_panel::render(frame, context_area, app);
}

fn panel<'a>(title: impl Into<Line<'a>>, border_colour: Color) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border_colour))
        .title(title.into().bold())
}

#[cfg(test)]
mod tests;
