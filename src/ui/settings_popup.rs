use ratatui::Frame;
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::{Line, Span};

use super::{popup, theme};
use crate::app::{ChecklistView, RowView, SettingsView, ValueView};

const SELECTION_MARKER: &str = "› ";
const NO_MARKER: &str = "  ";
const LABEL_WIDTH: usize = 22;
const NOTICE_WIDTH: usize = 70;

pub(super) fn render(frame: &mut Frame, view: &SettingsView) {
    let top: Vec<Line<'static>> = view
        .notices
        .iter()
        .flat_map(|notice| notice_lines(notice))
        .collect();
    let (body, selected_line) = body_lines(&view.rows);
    let bottom = bottom_lines(view);
    let all_lines: Vec<_> = top.iter().chain(&body).chain(&bottom).cloned().collect();
    let visible_rows = usize::from(popup::visible_rows(frame.area(), &all_lines));
    let body_capacity = visible_rows.saturating_sub(top.len() + bottom.len()).max(1);
    let window = scroll_window(selected_line, body_capacity, body.len());
    let lines = pad_to_equal_width(
        top.into_iter()
            .chain(body[window].iter().cloned())
            .chain(bottom)
            .collect(),
        &all_lines,
    );
    popup::render(frame, " Settings ", lines);
    if let Some(checklist) = &view.checklist {
        render_checklist(frame, checklist);
    }
    if let Some(question) = view.confirmation {
        render_confirmation(frame, question);
    }
}

fn notice_lines(notice: &str) -> Vec<Line<'static>> {
    let mut lines: Vec<String> = Vec::new();
    for word in notice.split_whitespace() {
        match lines.last_mut() {
            Some(last) if last.chars().count() + 1 + word.chars().count() <= NOTICE_WIDTH => {
                last.push(' ');
                last.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
        .into_iter()
        .map(|text| Line::from(format!(" {text}")).style(theme::error()))
        .collect()
}

fn body_lines(rows: &[RowView]) -> (Vec<Line<'static>>, usize) {
    let mut lines = Vec::new();
    let mut selected_line = 0;
    for row in rows {
        if let Some(heading) = row.heading {
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.push(Line::from(format!(" {heading}").bold()));
        }
        if row.is_selected {
            selected_line = lines.len();
        }
        lines.push(row_line(row));
    }
    (lines, selected_line)
}

fn row_line(row: &RowView) -> Line<'static> {
    let marker = if row.is_selected {
        SELECTION_MARKER
    } else {
        NO_MARKER
    };
    let mut spans = vec![
        Span::raw(format!(" {marker}")),
        Span::raw(format!("{:<LABEL_WIDTH$}", row.label)),
    ];
    spans.extend(value_spans(&row.value));
    let mut line = Line::from(spans);
    line = if row.is_default {
        line.style(Style::new().add_modifier(Modifier::DIM))
    } else {
        line
    };
    if let Some(note) = row.note {
        line.push_span(Span::styled(format!("  ({note})"), Style::new().yellow()));
    }
    if let Some(error) = &row.error {
        line.push_span(Span::styled(format!("  {error}"), theme::error()));
    }
    if row.is_selected {
        line = line.patch_style(Style::new().add_modifier(Modifier::REVERSED));
    }
    line
}

fn value_spans(value: &ValueView) -> Vec<Span<'static>> {
    match value {
        ValueView::Plain(text) => vec![Span::raw(text.clone())],
        ValueView::Editing { text, cursor } => {
            let before: String = text.chars().take(*cursor).collect();
            let mut rest = text.chars().skip(*cursor);
            let under_cursor = rest.next().map_or(" ".to_owned(), String::from);
            vec![
                Span::raw(before),
                Span::styled(
                    under_cursor,
                    Style::new().add_modifier(Modifier::UNDERLINED | Modifier::BOLD),
                ),
                Span::raw(rest.collect::<String>()),
            ]
        }
    }
}

fn bottom_lines(view: &SettingsView) -> Vec<Line<'static>> {
    let mut lines = vec![Line::default()];
    if let Some(status) = &view.status {
        let text = format!(" {}", status.text);
        lines.push(if status.is_error {
            Line::from(text).style(theme::error())
        } else {
            Line::from(text.green())
        });
    }
    lines.push(Line::from(format!(" {}", view.key_hints.join("  ")).dim()));
    lines
}

fn scroll_window(
    selected_line: usize,
    capacity: usize,
    line_count: usize,
) -> std::ops::Range<usize> {
    let start = selected_line
        .saturating_sub(capacity / 2)
        .min(line_count.saturating_sub(capacity));
    start..(start + capacity).min(line_count)
}

fn pad_to_equal_width(
    lines: Vec<Line<'static>>,
    all_lines: &[Line<'static>],
) -> Vec<Line<'static>> {
    let width = all_lines.iter().map(Line::width).max().unwrap_or(0);
    lines
        .into_iter()
        .map(|mut line| {
            let missing = width.saturating_sub(line.width());
            line.push_span(Span::raw(" ".repeat(missing)));
            line
        })
        .collect()
}

fn render_checklist(frame: &mut Frame, checklist: &ChecklistView) {
    let lines = checklist
        .items
        .iter()
        .map(|item| {
            let marker = if item.is_cursor {
                SELECTION_MARKER
            } else {
                NO_MARKER
            };
            let checkbox = if item.is_checked { "[x]" } else { "[ ]" };
            let line = Line::from(format!(" {marker}{checkbox} {}", item.label));
            let line = if item.is_locked {
                line.style(Style::new().add_modifier(Modifier::DIM))
            } else {
                line
            };
            if item.is_cursor {
                line.patch_style(Style::new().add_modifier(Modifier::REVERSED))
            } else {
                line
            }
        })
        .collect();
    popup::render(frame, checklist.title, lines);
}

fn render_confirmation(frame: &mut Frame, question: &str) {
    let lines = vec![
        Line::from(format!(" {question}")),
        Line::from(" y enable  n cancel".dim()),
    ];
    popup::render(frame, " allow_from_dashboard ", lines);
}
