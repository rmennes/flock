use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::format::{self, MISSING};
use super::{charts, numbered_panel, theme};
use crate::app::{App, Panel};
use crate::model::Session;
use crate::terminal_palette::TerminalPalette;

const MIN_NAME_WIDTH: usize = 14;
const PERCENT_WIDTH: usize = 5;
const PERCENT_TOTAL_WIDTH: usize = 2 * PERCENT_WIDTH + 1;
const MAX_BAR_WIDTH: usize = 25;

pub(super) fn render(frame: &mut Frame, area: Rect, app: &App) {
    let block = numbered_panel(
        Panel::Context,
        " context · cmp% ctx% ",
        theme::CONTEXT_BORDER,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let row_count = usize::from(inner.height);
    let sessions = app.sessions_by_compaction();
    let shown_count = if sessions.len() <= row_count {
        sessions.len()
    } else {
        row_count.saturating_sub(1)
    };
    let mut lines: Vec<Line> = sessions[..shown_count]
        .iter()
        .map(|session| context_line(session, usize::from(inner.width), app.terminal_palette()))
        .collect();
    if shown_count < sessions.len() {
        let hidden_count = sessions.len() - shown_count;
        lines.push(Line::from(format!("+{hidden_count} more").dim()));
    }
    if sessions.is_empty() {
        lines.push(Line::from("no sessions".dim()));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

struct ColumnWidths {
    name: usize,
    bar: usize,
}

fn column_widths(inner_width: usize) -> ColumnWidths {
    let name_width =
        MIN_NAME_WIDTH.max(inner_width.saturating_sub(MAX_BAR_WIDTH + PERCENT_TOTAL_WIDTH));
    let bar_width = MAX_BAR_WIDTH.min(inner_width.saturating_sub(name_width + PERCENT_TOTAL_WIDTH));

    ColumnWidths {
        name: name_width,
        bar: bar_width,
    }
}

fn context_line(
    session: &Session,
    inner_width: usize,
    palette: Option<TerminalPalette>,
) -> Line<'static> {
    let widths = column_widths(inner_width);
    let name_width = widths.name;
    let name: String = session
        .display_name()
        .chars()
        .take(name_width.saturating_sub(1))
        .collect();
    let mut spans = vec![Span::raw(format!("{name:<name_width$}"))];
    let Some(context) = session.context else {
        spans.push(MISSING.dim());
        return Line::from(spans);
    };
    let compact_percent = context.auto_compact_percent();
    let compact_colour = charts::context_colour(compact_percent);
    spans.extend(charts::meter(compact_percent, widths.bar, palette));
    let estimate_marker = format::estimate_marker(context.auto_compact_window.source.is_estimate());
    let compact_text = format::percent(compact_percent);
    let padding = PERCENT_WIDTH.saturating_sub(estimate_marker.len() + compact_text.len());
    spans.push(Span::raw(" ".repeat(padding)));
    spans.push(estimate_marker.dim());
    spans.push(compact_text.fg(compact_colour));
    spans.push(format!("{:>PERCENT_WIDTH$}", format::percent(context.percent())).dim());
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AutoCompactWindow, AutoCompactWindowSource, ContextUsage};

    const WIDTH_FITTING_FULL_BAR: usize = MIN_NAME_WIDTH + MAX_BAR_WIDTH + PERCENT_TOTAL_WIDTH;

    fn session_using_half_the_window(name: &str) -> Session {
        Session {
            name: name.into(),
            context: Some(ContextUsage {
                used_tokens: 50,
                window_tokens: 100,
                auto_compact_window: AutoCompactWindow {
                    tokens: 100,
                    source: AutoCompactWindowSource::Configured,
                },
            }),
            ..Session::default()
        }
    }

    fn bar_cells(line: &str) -> usize {
        line.matches('■').count()
    }

    #[test]
    fn a_wide_panel_gives_the_name_everything_the_full_bar_leaves() {
        let widths = column_widths(80);

        assert_eq!(widths.name, 80 - MAX_BAR_WIDTH - PERCENT_TOTAL_WIDTH);
        assert_eq!(widths.bar, MAX_BAR_WIDTH);
    }

    #[test]
    fn the_name_keeps_its_minimum_while_the_bar_absorbs_a_tight_panel() {
        let widths = column_widths(MIN_NAME_WIDTH + PERCENT_TOTAL_WIDTH + 6);

        assert_eq!(widths.name, MIN_NAME_WIDTH);
        assert_eq!(widths.bar, 6);
    }

    #[test]
    fn a_panel_narrower_than_its_fixed_columns_has_no_bar() {
        let widths = column_widths(10);

        assert_eq!(widths.name, MIN_NAME_WIDTH);
        assert_eq!(widths.bar, 0);
    }

    #[test]
    fn the_bar_reaches_its_full_width_exactly_when_the_name_has_its_minimum() {
        let widths = column_widths(MIN_NAME_WIDTH + MAX_BAR_WIDTH + PERCENT_TOTAL_WIDTH);

        assert_eq!(widths.name, MIN_NAME_WIDTH);
        assert_eq!(widths.bar, MAX_BAR_WIDTH);
    }

    #[test]
    fn a_nicknamed_session_is_listed_by_its_nickname() {
        let session = Session {
            name: "lek".into(),
            nickname: Some("mine".into()),
            ..Session::default()
        };

        let line = context_line(&session, WIDTH_FITTING_FULL_BAR, None).to_string();

        assert!(line.starts_with("mine"), "{line}");
    }

    #[test]
    fn the_bar_keeps_its_full_width_however_wide_the_panel_is() {
        let session = session_using_half_the_window("lek");

        let snug = context_line(&session, WIDTH_FITTING_FULL_BAR, None).to_string();
        let wide = context_line(&session, WIDTH_FITTING_FULL_BAR + 30, None).to_string();

        assert_eq!(bar_cells(&snug), MAX_BAR_WIDTH);
        assert_eq!(bar_cells(&wide), MAX_BAR_WIDTH);
    }

    #[test]
    fn extra_panel_width_goes_to_the_name() {
        let session = session_using_half_the_window("a-very-long-session-name");
        let name_width = 20;
        let inner_width = MAX_BAR_WIDTH + PERCENT_TOTAL_WIDTH + name_width;

        let line = context_line(&session, inner_width, None).to_string();

        assert!(line.starts_with("a-very-long-session "), "{line}");
    }

    #[test]
    fn a_tight_panel_shrinks_the_bar_before_the_name() {
        let session = session_using_half_the_window("a-very-long-session-name");
        let bar_room = 6;
        let inner_width = MIN_NAME_WIDTH + PERCENT_TOTAL_WIDTH + bar_room;

        let line = context_line(&session, inner_width, None).to_string();

        assert!(line.starts_with("a-very-long-s "), "{line}");
        assert_eq!(bar_cells(&line), bar_room);
    }

    #[test]
    fn a_panel_too_narrow_for_any_bar_still_lists_the_name() {
        let session = session_using_half_the_window("lek");

        let line = context_line(&session, 10, None).to_string();

        assert!(line.starts_with("lek"), "{line}");
        assert_eq!(bar_cells(&line), 0);
    }
}
