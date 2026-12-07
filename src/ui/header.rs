use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};

use super::format::{self, COST_PREFIX, MISSING};
use crate::app::{App, known_total_tokens};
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
    frame.render_widget(Line::from(spans), area);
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
    let lower_bound_marker = if has_unpriced_usage { "+" } else { "" };
    let total: f64 = known_costs.iter().sum();
    format!("{COST_PREFIX}{total:.2}{lower_bound_marker}")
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
}
