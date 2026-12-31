mod attention;
mod charts;
mod context_panel;
mod copy_menu;
mod detail_panel;
mod detail_screen;
mod fields;
mod footer;
mod format;
mod glossary;
mod header;
mod help_popup;
mod history_view;
mod layout;
mod pending_request_view;
mod plan_approval;
mod popup;
mod search_bar;
mod session_stats;
mod session_table;
mod settings_popup;
mod theme;
mod usage_panel;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType};

use crate::app::{App, Panel, PanelVisibility, Viewport};

const HEADER_ROWS: u16 = 1;
const FOOTER_ROWS: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Dashboard,
    Detail,
    History,
}

fn active_screen(app: &App) -> Screen {
    if app.history().is_some() {
        Screen::History
    } else if app.detail_view().is_some() {
        Screen::Detail
    } else {
        Screen::Dashboard
    }
}

pub(crate) fn render(frame: &mut Frame, app: &App) {
    match active_screen(app) {
        Screen::History => history_view::render(frame, app),
        Screen::Detail => detail_screen::render(frame, app),
        Screen::Dashboard => render_dashboard(frame, app),
    }
    if app.is_copy_menu_open() {
        copy_menu::render(frame, app);
    }
    if let Some(selected) = app.plan_option_selected() {
        plan_approval::render(frame, selected);
    }
    if let Some(settings) = app.settings_view() {
        settings_popup::render(frame, &settings);
    }
    if app.is_help_open() {
        help_popup::render(frame, app);
    }
}

/// What the screen's scrollable content looks like at `frame_area`, so the app can page by
/// the visible rows and clamp the detail view's scrolling.
pub(crate) fn viewport(app: &App, frame_area: Rect) -> Viewport {
    match active_screen(app) {
        Screen::History => history_view::viewport(frame_area),
        Screen::Detail => detail_screen::viewport(app, frame_area),
        Screen::Dashboard => session_table::viewport(dashboard_areas(app, frame_area).table),
    }
}

/// What the help popup's scrollable content looks like at `frame_area`.
pub(crate) fn help_viewport(app: &App, frame_area: Rect) -> Viewport {
    help_popup::viewport(app, frame_area)
}

struct DashboardAreas {
    header: Rect,
    overview: Rect,
    table: Rect,
    search_bar: Rect,
    detail: Rect,
    footer: Rect,
    drawn_panels: PanelVisibility,
}

fn dashboard_areas(app: &App, area: Rect) -> DashboardAreas {
    let search_bar_height = u16::from(app.search_query().is_some() || app.rename_input().is_some());
    let [header, body_area, search_bar, footer] = Layout::vertical([
        Constraint::Length(HEADER_ROWS),
        Constraint::Fill(1),
        Constraint::Length(search_bar_height),
        Constraint::Length(FOOTER_ROWS),
    ])
    .areas(area);
    let table_rows = u16::try_from(app.rows().len()).unwrap_or(u16::MAX);
    let drawn_panels = layout::drawn_panels(app.panel_visibility(), body_area.width);
    let heights = layout::dashboard_heights(body_area.height, table_rows, drawn_panels);
    let [overview, table, detail] = Layout::vertical([
        Constraint::Length(heights.overview),
        Constraint::Length(heights.table),
        Constraint::Length(heights.detail),
    ])
    .areas(body_area);
    DashboardAreas {
        header,
        overview,
        table,
        search_bar,
        detail,
        footer,
        drawn_panels,
    }
}

fn render_dashboard(frame: &mut Frame, app: &App) {
    let areas = dashboard_areas(app, frame.area());
    header::render(frame, areas.header, app);
    render_overview(frame, areas.overview, app, areas.drawn_panels);
    session_table::render(frame, areas.table, app);
    if let Some(nickname) = app.rename_input() {
        search_bar::render_rename(frame, areas.search_bar, nickname);
    } else if let Some(query) = app.search_query() {
        let match_count = (app.visible_sessions().count(), app.sessions().len());
        search_bar::render(frame, areas.search_bar, query, match_count);
    }
    detail_panel::render(frame, areas.detail, app);
    footer::render(frame, areas.footer, app);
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

fn numbered_panel<'a>(
    toggled_panel: Panel,
    title: impl Into<Line<'a>>,
    border_colour: Color,
) -> Block<'a> {
    let mut title = title.into();
    if let Some(first_span) = title.spans.first_mut() {
        first_span.content = first_span.content.trim_start().to_owned().into();
    }
    let digit = Span::styled(
        toggled_panel.superscript_digit().to_string(),
        theme::panel_digit(),
    );
    title.spans.splice(0..0, [Span::raw(" "), digit]);
    panel(title, border_colour)
}

#[cfg(test)]
mod tests;
