use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::format::{self, MISSING};
use super::{charts, numbered_panel};
use crate::app::{App, Panel};
use crate::model::Session;

const NAME_WIDTH: usize = 14;
const PERCENT_WIDTH: usize = 5;
const BORDER_COLOUR: Color = Color::Magenta;

pub(super) fn render(frame: &mut Frame, area: Rect, app: &App) {
    let block = numbered_panel(Panel::Context, " context · cmp% ctx% ", BORDER_COLOUR);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let row_count = usize::from(inner.height);
    let sessions: Vec<&Session> = app.visible_sessions().map(|(session, _)| session).collect();
    let bar_width = usize::from(inner.width).saturating_sub(NAME_WIDTH + 2 * PERCENT_WIDTH + 1);
    let shown_count = if sessions.len() <= row_count {
        sessions.len()
    } else {
        row_count.saturating_sub(1)
    };
    let mut lines: Vec<Line> = sessions[..shown_count]
        .iter()
        .map(|session| context_line(session, bar_width))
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

fn context_line(session: &Session, bar_width: usize) -> Line<'static> {
    let name: String = session
        .display_name()
        .chars()
        .take(NAME_WIDTH - 1)
        .collect();
    let mut spans = vec![Span::raw(format!("{name:<NAME_WIDTH$}"))];
    let Some(context) = session.context else {
        spans.push(MISSING.dim());
        return Line::from(spans);
    };
    let compact_percent = context.auto_compact_percent();
    let compact_colour = charts::context_colour(compact_percent);
    spans.extend(charts::meter(compact_percent, bar_width, compact_colour));
    let estimate_marker = if context.auto_compact_window.source.is_estimate() {
        format::ESTIMATE_MARKER
    } else {
        ""
    };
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

    #[test]
    fn a_nicknamed_session_is_listed_by_its_nickname() {
        let session = Session {
            name: "flock".into(),
            nickname: Some("mine".into()),
            ..Session::default()
        };

        let line = context_line(&session, 10).to_string();

        assert!(line.starts_with("mine"), "{line}");
    }
}
