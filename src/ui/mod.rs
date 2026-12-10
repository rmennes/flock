mod charts;
mod context_panel;
mod copy_menu;
mod detail;
mod detail_view;
mod footer;
mod format;
mod header;
mod help_popup;
mod history_view;
mod layout;
mod pending_request_view;
mod search_bar;
mod session_table;
mod usage_panel;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType};

use crate::app::{App, DetailViewport, Panel, PanelVisibility};

const HEADER_ROWS: u16 = 1;
const FOOTER_ROWS: u16 = 1;

pub fn render(frame: &mut Frame, app: &App) {
    if app.history().is_some() {
        history_view::render(frame, app);
    } else if app.detail_view().is_some() {
        detail_view::render(frame, app);
    } else {
        render_dashboard(frame, app);
    }
    if app.is_copy_menu_open() {
        copy_menu::render(frame, app);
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
    let search_bar_height = u16::from(app.search_query().is_some() || app.rename_input().is_some());
    let [header_area, body_area, search_bar_area, footer_area] = Layout::vertical([
        Constraint::Length(HEADER_ROWS),
        Constraint::Fill(1),
        Constraint::Length(search_bar_height),
        Constraint::Length(FOOTER_ROWS),
    ])
    .areas(frame.area());
    let table_rows = u16::try_from(app.rows().len()).unwrap_or(u16::MAX);
    let drawn_panels = layout::drawn_panels(app.panel_visibility(), body_area.width);
    let heights = layout::dashboard_heights(body_area.height, table_rows, drawn_panels);
    let [overview_area, table_area, detail_area] = Layout::vertical([
        Constraint::Length(heights.overview),
        Constraint::Length(heights.table),
        Constraint::Length(heights.detail),
    ])
    .areas(body_area);

    header::render(frame, header_area, app);
    render_overview(frame, overview_area, app, drawn_panels);
    session_table::render(frame, table_area, app);
    if let Some(nickname) = app.rename_input() {
        search_bar::render_rename(frame, search_bar_area, nickname);
    } else if let Some(query) = app.search_query() {
        search_bar::render(frame, search_bar_area, app, query);
    }
    detail::render(frame, detail_area, app);
    footer::render(frame, footer_area, app);
}

fn render_overview(frame: &mut Frame, area: Rect, app: &App, drawn_panels: PanelVisibility) {
    if area.is_empty() {
        return;
    }
    let has_usage = drawn_panels.is_visible(Panel::Usage);
    let has_context = drawn_panels.is_visible(Panel::Context);
    match (has_usage, has_context) {
        (true, true) => {
            let [usage_area, context_area] =
                Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)])
                    .areas(area);
            usage_panel::render(frame, usage_area, app);
            context_panel::render(frame, context_area, app);
        }
        (true, false) => usage_panel::render(frame, area, app),
        (false, true) => context_panel::render(frame, area, app),
        (false, false) => {}
    }
}

fn panel<'a>(title: impl Into<Line<'a>>, border_colour: Color) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border_colour))
        .title(title.into().bold())
}

/// A [`panel`] whose title leads with the digit that toggles it.
fn numbered_panel<'a>(
    toggled_panel: Panel,
    title: impl Into<Line<'a>>,
    border_colour: Color,
) -> Block<'a> {
    let mut title = title.into();
    if let Some(first_span) = title.spans.first_mut() {
        first_span.content = first_span.content.trim_start().to_owned().into();
    }
    let digit = Span::raw(toggled_panel.superscript_digit().to_string())
        .yellow()
        .not_bold();
    title.spans.splice(0..0, [Span::raw(" "), digit]);
    panel(title, border_colour)
}

#[cfg(test)]
mod tests;
