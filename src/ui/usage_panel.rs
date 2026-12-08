use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::format::{self, MISSING};
use super::{charts, numbered_panel};
use crate::app::{App, Panel};
use crate::model::TokenUsage;

const TOTALS_WIDTH: u16 = 16;
const LABEL_WIDTH: usize = 9;
const BORDER_COLOUR: Color = Color::Cyan;
const GRAPH_COLOUR: Color = Color::Cyan;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let block = numbered_panel(Panel::Usage, " usage ", BORDER_COLOUR);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let tokens = summed_tokens(app);
    let [totals_area, rate_area] =
        Layout::horizontal([Constraint::Length(TOTALS_WIDTH), Constraint::Fill(1)])
            .spacing(1)
            .areas(inner);
    frame.render_widget(Paragraph::new(token_kind_lines(tokens)), totals_area);
    render_rate(frame, rate_area, app, tokens.total());
}

fn summed_tokens(app: &App) -> TokenUsage {
    app.sessions()
        .iter()
        .fold(TokenUsage::default(), |sum, session| TokenUsage {
            input: sum.input + session.tokens.input,
            output: sum.output + session.tokens.output,
            cache_read: sum.cache_read + session.tokens.cache_read,
            cache_write: sum.cache_write + session.tokens.cache_write,
        })
}

fn token_kind_lines(tokens: TokenUsage) -> Vec<Line<'static>> {
    [
        ("input", tokens.input),
        ("output", tokens.output),
        ("cache rd", tokens.cache_read),
        ("cache wr", tokens.cache_write),
    ]
    .into_iter()
    .map(|(label, count)| {
        Line::from(vec![
            format!("{label:<LABEL_WIDTH$}").dim(),
            format!("{:>6}", format::compact_count(count)).into(),
        ])
    })
    .collect()
}

fn render_rate(frame: &mut Frame, area: Rect, app: &App, total_tokens: u64) {
    if area.is_empty() {
        return;
    }
    let token_rates = app.token_rates();
    let rate = token_rates
        .latest()
        .map_or_else(|| MISSING.to_owned(), format::compact_count);
    let mut lines = vec![Line::from(vec![
        rate.bold(),
        " tok/min".dim(),
        "  total ".dim(),
        format::compact_count(total_tokens).bold(),
    ])];
    let history: Vec<u64> = token_rates.tokens_per_minute().iter().copied().collect();
    let graph_rows = charts::braille_graph(
        &history,
        area.width.into(),
        area.height.saturating_sub(1).into(),
    );
    lines.extend(
        graph_rows
            .into_iter()
            .map(|row| Line::from(row.fg(GRAPH_COLOUR))),
    );
    frame.render_widget(Paragraph::new(lines), area);
}
