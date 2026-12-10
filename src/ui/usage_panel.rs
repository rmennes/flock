use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::charts::{self, GraphLayer};
use super::format::{self, MISSING};
use super::numbered_panel;
use crate::app::{App, GRAPH_WINDOW, Panel};
use crate::model::TokenUsage;

const TOTALS_WIDTH: u16 = 16;
const ONE_MINUTE: Duration = Duration::from_secs(60);
const LABEL_WIDTH: usize = 9;
const BORDER_COLOUR: Color = Color::Cyan;
const INPUT_COLOUR: Color = Color::Cyan;
const OUTPUT_COLOUR: Color = Color::Green;
const CACHE_READ_COLOUR: Color = Color::Blue;
const CACHE_WRITE_COLOUR: Color = Color::Magenta;

pub(super) fn render(frame: &mut Frame, area: Rect, app: &App) {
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
        .fold(TokenUsage::default(), |sum, session| sum + session.tokens)
}

fn token_kind_lines(tokens: TokenUsage) -> Vec<Line<'static>> {
    [
        ("input", INPUT_COLOUR, tokens.input),
        ("output", OUTPUT_COLOUR, tokens.output),
        ("cache rd", CACHE_READ_COLOUR, tokens.cache_read),
        ("cache wr", CACHE_WRITE_COLOUR, tokens.cache_write),
    ]
    .into_iter()
    .map(|(label, colour, count)| {
        Line::from(vec![
            format!("{label:<LABEL_WIDTH$}").fg(colour),
            format!("{:>6}", format::compact_count(count)).into(),
        ])
    })
    .collect()
}

fn minutes_label(window: Duration) -> String {
    format!("{}m", window.as_secs() / 60)
}

fn render_rate(frame: &mut Frame, area: Rect, app: &App, total_tokens: u64) {
    if area.is_empty() {
        return;
    }
    let token_rates = app.token_rates();
    let rate_over = |window: Option<Duration>| {
        let rate = match window {
            Some(window) => token_rates.average_total(window),
            None => token_rates.latest_total(),
        };
        rate.map_or_else(|| MISSING.to_owned(), format::compact_count)
    };
    let mut lines = vec![Line::from(vec![
        "Σ ".dim(),
        rate_over(None).bold(),
        "/".dim(),
        rate_over(Some(ONE_MINUTE)).bold(),
        "/".dim(),
        rate_over(Some(GRAPH_WINDOW)).bold(),
        " tok/min".dim(),
        "  total ".dim(),
        format::compact_count(total_tokens).bold(),
        format!("  graph {}", minutes_label(GRAPH_WINDOW)).dim(),
    ])];
    let rates = token_rates.graph_rates(usize::from(area.width) * 2);
    let rate_history =
        |kind: fn(&TokenUsage) -> u64| -> Vec<u64> { rates.iter().map(kind).collect() };
    let cache_read = rate_history(|rate| rate.cache_read);
    let cache_write = rate_history(|rate| rate.cache_write);
    let input = rate_history(|rate| rate.input);
    let output = rate_history(|rate| rate.output);
    let layers = [
        GraphLayer {
            values: &cache_read,
            colour: CACHE_READ_COLOUR,
        },
        GraphLayer {
            values: &cache_write,
            colour: CACHE_WRITE_COLOUR,
        },
        GraphLayer {
            values: &input,
            colour: INPUT_COLOUR,
        },
        GraphLayer {
            values: &output,
            colour: OUTPUT_COLOUR,
        },
    ];
    lines.extend(charts::stacked_braille_graph(
        &layers,
        area.width.into(),
        area.height.saturating_sub(1).into(),
    ));
    frame.render_widget(Paragraph::new(lines), area);
}
