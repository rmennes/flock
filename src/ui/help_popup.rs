use ratatui::Frame;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use ratatui::layout::Rect;

use super::{format, glossary, popup};
use crate::app::{App, HelpEntry, HelpSection, HelpTab, Viewport};

const KEY_COLUMN_GAP: usize = 2;
const DEFINITION_WIDTH: usize = 60;
/// The borders and padding the popup adds around its lines.
const POPUP_MARGIN: usize = 4;

pub(super) fn render(frame: &mut Frame, app: &App) {
    let title = match app.help_tab() {
        HelpTab::Keys => " Keys · tab: glossary ",
        HelpTab::Glossary => " Glossary · tab: keys ",
    };
    popup::render_scrollable(
        frame,
        title,
        tab_lines(app, frame.area()),
        app.help_scroll_offset(),
    );
}

pub(super) fn viewport(app: &App, frame_area: Rect) -> Viewport {
    if !app.is_help_open() {
        return Viewport::default();
    }
    let lines = tab_lines(app, frame_area);
    let page_height = popup::visible_rows(frame_area, &lines);
    Viewport {
        page_height,
        max_scroll_offset: popup::max_scroll_offset(page_height, lines.len()),
    }
}

fn tab_lines(app: &App, frame_area: Rect) -> Vec<Line<'static>> {
    match app.help_tab() {
        HelpTab::Keys => key_lines(&app.help_sections()),
        HelpTab::Glossary => glossary_lines(usize::from(frame_area.width)),
    }
}

fn glossary_lines(frame_width: usize) -> Vec<Line<'static>> {
    let name_column_width = glossary::terms()
        .map(|term| term.name.chars().count())
        .max()
        .unwrap_or(0)
        + KEY_COLUMN_GAP;
    let definition_width = frame_width
        .saturating_sub(name_column_width + POPUP_MARGIN)
        .min(DEFINITION_WIDTH);
    glossary::terms()
        .flat_map(|term| {
            let name = format!("{:<name_column_width$}", term.name);
            format::hanging_indent_lines(name.cyan(), term.definition, definition_width)
        })
        .collect()
}

fn key_lines(sections: &[HelpSection]) -> Vec<Line<'static>> {
    let key_column_width = sections
        .iter()
        .flat_map(|section| &section.entries)
        .map(|entry| entry.keys.chars().count())
        .max()
        .unwrap_or(0);
    let mut lines = Vec::new();
    for section in sections {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::from(section.title.bold()));
        lines.extend(
            section
                .entries
                .iter()
                .map(|entry| entry_line(entry, key_column_width)),
        );
    }
    lines
}

fn entry_line(entry: &HelpEntry, key_column_width: usize) -> Line<'static> {
    let padded_keys = format!(
        "{:<width$}",
        entry.keys,
        width = key_column_width + KEY_COLUMN_GAP
    );
    Line::from(vec![Span::raw("  "), padded_keys.cyan(), entry.text.into()])
}
