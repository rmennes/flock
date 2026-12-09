use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};

use unicode_width::UnicodeWidthStr;

use super::format::{self, COST_PREFIX, MISSING};
use crate::app::{App, known_total_tokens};
use crate::cost_ledger::{CostSummary, WINDOW_DAYS};
use crate::model::Session;

const SEPARATOR: &str = " · ";
/// A tiny V formation of birds, flock's mark.
pub const MARK: &str = "ᵛᵥᵛ";
const ACCENT_COLOUR: Color = Color::Cyan;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let inbox_count = app.inbox_count();
    let inbox = format!("{inbox_count} need you");
    let inbox = if inbox_count > 0 {
        inbox.bold().red()
    } else {
        inbox.dim()
    };
    let session_count = app.sessions().len();
    let session_noun = if session_count == 1 {
        "session"
    } else {
        "sessions"
    };
    let all_sessions: Vec<&Session> = app.sessions().iter().collect();
    let spans = vec![
        MARK.fg(ACCENT_COLOUR).bold(),
        " ".into(),
        "flock".bold(),
        SEPARATOR.dim(),
        format!("{session_count} {session_noun}").into(),
        SEPARATOR.dim(),
        inbox,
        SEPARATOR.dim(),
        total_cost(&all_sessions).into(),
        SEPARATOR.dim(),
        format!("view: {}", app.view().name()).dim(),
        SEPARATOR.dim(),
        sort_hint(app).dim(),
    ];
    let left = Line::from(spans);
    let observed_cost = app.observed_cost().map(observed_cost_line);
    frame.render_widget(left.clone(), area);
    if let Some(right) = observed_cost.filter(|right| fits_beside(&left, right, area)) {
        let right_width = u16::try_from(right.width()).unwrap_or(area.width);
        let right_area = Rect {
            x: area.right() - right_width,
            width: right_width,
            ..area
        };
        frame.render_widget(right, right_area);
    }
}

fn fits_beside(left: &Line, right: &Line, area: Rect) -> bool {
    left.width() + SEPARATOR.width() + right.width() <= usize::from(area.width)
}

/// For example `30d ≈$412.80+ · since Dec 9`.
fn observed_cost_line(summary: CostSummary) -> Line<'static> {
    let mut spans = vec![
        format!("{WINDOW_DAYS}d ").dim(),
        format_cost(summary.total_usd, summary.has_unpriced_usage).into(),
    ];
    if let Some(since) = summary.tracking_since {
        spans.push(SEPARATOR.dim());
        spans.push(format!("since {}", since.short_label()).dim());
    }
    Line::from(spans)
}

fn format_cost(total_usd: f64, is_lower_bound: bool) -> String {
    let lower_bound_marker = if is_lower_bound { "+" } else { "" };
    format!("{COST_PREFIX}{total_usd:.2}{lower_bound_marker}")
}

/// Sums the costs that are known. A `+` marks the sum as a lower bound when a session has
/// used tokens at a price flock does not know.
pub fn total_cost(sessions: &[&Session]) -> String {
    let known_costs: Vec<f64> = sessions
        .iter()
        .filter_map(|session| session.estimated_cost_usd)
        .collect();
    if known_costs.is_empty() {
        return format!("{COST_PREFIX}{MISSING}");
    }
    let has_unpriced_usage = sessions.iter().any(|session| {
        session.estimated_cost_usd.is_none() && known_total_tokens(session).is_some()
    });
    format_cost(known_costs.iter().sum(), has_unpriced_usage)
}

fn sort_hint(app: &App) -> Span<'static> {
    if app.is_filtering() {
        return Span::raw("sort: relevance");
    }
    let order = app.sort_order();
    Span::raw(format!(
        "sort: {} {}",
        order.column.name(),
        format::sort_arrow(order.direction)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost_ledger::Day;
    use crate::model::TokenUsage;

    fn priced(cost: Option<f64>, output_tokens: u64) -> Session {
        Session {
            estimated_cost_usd: cost,
            tokens: TokenUsage {
                output: output_tokens,
                ..TokenUsage::default()
            },
            ..Session::default()
        }
    }

    #[test]
    fn total_cost_sums_known_costs() {
        let sessions = [
            priced(Some(1.25), 10),
            priced(Some(2.5), 10),
            priced(None, 0),
        ];

        assert_eq!(total_cost(&sessions.each_ref()), "≈$3.75");
    }

    #[test]
    fn total_cost_is_a_lower_bound_when_some_usage_has_no_price() {
        let sessions = [priced(Some(1.25), 10), priced(None, 10)];

        assert_eq!(total_cost(&sessions.each_ref()), "≈$1.25+");
    }

    #[test]
    fn total_cost_is_missing_when_nothing_is_priced() {
        let sessions = [priced(None, 10)];

        assert_eq!(total_cost(&sessions.each_ref()), "≈$-");
    }

    fn line_text(line: &Line) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn the_observed_cost_line_shows_the_window_and_total() {
        let summary = CostSummary {
            total_usd: 412.8,
            has_unpriced_usage: false,
            tracking_since: None,
        };

        assert_eq!(line_text(&observed_cost_line(summary)), "30d ≈$412.80");
    }

    #[test]
    fn the_observed_cost_line_marks_a_lower_bound_and_the_tracking_start() {
        let summary = CostSummary {
            total_usd: 412.8,
            has_unpriced_usage: true,
            tracking_since: Some(Day::from_ymd(2026, 12, 9)),
        };

        assert_eq!(
            line_text(&observed_cost_line(summary)),
            "30d ≈$412.80+ · since Dec 9"
        );
    }
}
