use ratatui::Frame;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::popup;
use crate::app::{App, HelpEntry, HelpSection};

const KEY_COLUMN_GAP: usize = 2;

pub(super) fn render(frame: &mut Frame, app: &App) {
    popup::render(frame, " Keys ", help_lines(&app.help_sections()));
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
