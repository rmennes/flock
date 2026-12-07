use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::format::{self, MISSING};
use super::{charts, panel};
use crate::app::App;
use crate::model::Session;

const NAME_WIDTH: usize = 14;
const PERCENT_WIDTH: usize = 5;
const BORDER_COLOUR: Color = Color::Magenta;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let block = panel(" context ", BORDER_COLOUR);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let row_count = usize::from(inner.height);
    let sessions: Vec<&Session> = app.visible_sessions().map(|(session, _)| session).collect();
    let bar_width = usize::from(inner.width).saturating_sub(NAME_WIDTH + PERCENT_WIDTH + 1);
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
    let name: String = session.name.chars().take(NAME_WIDTH - 1).collect();
    let mut spans = vec![Span::raw(format!("{name:<NAME_WIDTH$}"))];
    let Some(context) = session.context else {
        spans.push(MISSING.dim());
        return Line::from(spans);
    };
    let percent = context.percent();
    let colour = charts::context_colour(percent);
    spans.extend(charts::meter(percent, bar_width, colour));
    spans.push(Span::raw(format!("{:>PERCENT_WIDTH$}", format::percent(percent))).fg(colour));
    Line::from(spans)
}
