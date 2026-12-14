use ratatui::Frame;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use ratatui::layout::Rect;

use super::popup;
use crate::app::{App, HelpEntry, HelpSection, Viewport};

const KEY_COLUMN_GAP: usize = 2;

pub(super) fn render(frame: &mut Frame, app: &App) {
    popup::render_scrollable(
        frame,
        " Keys ",
        help_lines(&app.help_sections()),
        app.help_scroll_offset(),
    );
}

pub(super) fn viewport(app: &App, frame_area: Rect) -> Viewport {
    if !app.is_help_open() {
        return Viewport::default();
    }
    let lines = help_lines(&app.help_sections());
    let page_height = popup::visible_rows(frame_area, &lines);
    Viewport {
        page_height,
        max_scroll_offset: popup::max_scroll_offset(page_height, lines.len()),
    }
}

fn help_lines(sections: &[HelpSection]) -> Vec<Line<'static>> {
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
