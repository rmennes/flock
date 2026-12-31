//! The facts about one session that the detail panel and the full view both list.

use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};

use super::charts::{self, GraphLayer};
use super::fields::{LABEL_WIDTH, label, labelled};
use super::format::{self, COST_PREFIX, MISSING};
use super::theme;
use crate::app::Repository;
use crate::model::{Session, TokenUsage};
use crate::terminal_palette::TerminalPalette;

const CONTEXT_METER_WIDTH: usize = 16;
const TURN_SPARKLINE_MAX_WIDTH: usize = 16;

/// How the stats are to be drawn where they are shown.
#[derive(Debug, Clone, Copy)]
pub(super) struct StatStyle {
    pub width: u16,
    pub palette: Option<TerminalPalette>,
}

pub(super) fn stat_lines(
    session: &Session,
    repository: Option<&Repository>,
    style: StatStyle,
) -> Vec<Line<'static>> {
    let mut lines = vec![
        repository_line(repository),
        directory_line(session),
        labelled("where", format::location_description(&session.location)),
        process_line(session),
    ];
    lines.extend(usage_lines(session, style));
    if !session.problems.is_empty() {
        lines.push(Line::from(vec![
            label("error"),
            Span::styled(session.problems.join("; "), theme::error()),
        ]));
    }
    lines
}

fn usage_lines(session: &Session, style: StatStyle) -> Vec<Line<'static>> {
    if session.agent.has_transcript() {
        return vec![
            compaction_line(session, style.palette),
            context_line(session, style.palette),
            tokens_line(session, style.width),
            cost_line(session),
        ];
    }
    let note = format!("no tokens, cost or context from {}", session.agent.name());
    let mut spans = vec![label("usage"), note.dim()];
    spans.extend(pull_request_spans(session));
    vec![Line::from(spans)]
}

fn repository_line(repository: Option<&Repository>) -> Line<'static> {
    let Some(repository) = repository else {
        return labelled("repo", MISSING.to_owned());
    };
    let mut spans = vec![label("repo"), repository.name.clone().into()];
    if repository.is_worktree {
        spans.push(format!("  worktree of {}", format::home_relative(&repository.root)).dim());
    }
    Line::from(spans)
}

fn directory_line(session: &Session) -> Line<'static> {
    let mut spans = vec![label("dir"), format::home_relative(&session.cwd).into()];
    if let Some(branch) = &session.git_branch {
        spans.push("  on ".dim());
        spans.push(branch.clone().into());
    }
    Line::from(spans)
}

fn process_line(session: &Session) -> Line<'static> {
    let model = session.model.as_deref().unwrap_or(MISSING);
    let mut launcher = session.entrypoint.clone();
    if let Some(version) = &session.version {
        launcher.push(' ');
        launcher.push_str(version);
    }
    let mut details = format!("{model} · {}", session.agent.name());
    let launcher = launcher.trim();
    if !launcher.is_empty() {
        details.push_str(&format!(" · {launcher}"));
    }
    if let Some(process) = &session.process {
        details.push_str(&format!(" · pid {}", process.pid));
    }
    labelled("model", details)
}

/// `compact  ████░░ 57%  229k/~400k`, with `~` when lek assumed Claude Code's default.
fn compaction_line(session: &Session, palette: Option<TerminalPalette>) -> Line<'static> {
    let mut spans = vec![label("compact")];
    let Some(context) = session.context else {
        spans.push(MISSING.into());
        return Line::from(spans);
    };
    let window = context.auto_compact_window;
    let estimate_marker = format::estimate_marker(window.source.is_estimate());
    let gauge = Gauge {
        percent: context.auto_compact_percent(),
        used_tokens: context.used_tokens,
        window: format!("{estimate_marker}{}", format::compact_count(window.tokens)),
    };
    spans.extend(gauge_spans(gauge, palette));
    Line::from(spans)
}

fn context_line(session: &Session, palette: Option<TerminalPalette>) -> Line<'static> {
    let mut spans = vec![label("context")];
    match session.context {
        Some(context) => {
            let gauge = Gauge {
                percent: context.percent(),
                used_tokens: context.used_tokens,
                window: format::compact_count(context.window_tokens),
            };
            spans.extend(gauge_spans(gauge, palette));
        }
        None => spans.push(MISSING.into()),
    }
    if session.compactions > 0 {
        spans.push(format!("  compacted {}×", session.compactions).into());
    }
    Line::from(spans)
}

struct Gauge {
    percent: f64,
    used_tokens: u64,
    window: String,
}

fn gauge_spans(gauge: Gauge, palette: Option<TerminalPalette>) -> Vec<Span<'static>> {
    let Gauge {
        percent,
        used_tokens,
        window,
    } = gauge;
    let colour = charts::context_colour(percent);
    let mut spans = charts::meter(percent, CONTEXT_METER_WIDTH, palette);
    spans.push(format!(" {}", format::percent(percent)).fg(colour).bold());
    spans.push(format!("  {}/{window}", format::compact_count(used_tokens)).dim());
    spans
}

fn tokens_line(session: &Session, width: u16) -> Line<'static> {
    if session.known_total_tokens().is_none() {
        return labelled("tokens", MISSING.to_owned());
    }
    let breakdown = token_breakdown(session.tokens);
    let used_width = LABEL_WIDTH + breakdown.chars().count() + 2;
    let mut spans = vec![label("tokens"), breakdown.into()];
    let sparkline_width = usize::from(width)
        .saturating_sub(used_width)
        .min(TURN_SPARKLINE_MAX_WIDTH);
    if !session.recent_turn_tokens.is_empty() && sparkline_width > 0 {
        let turn_layer = GraphLayer {
            values: &session.recent_turn_tokens,
            colour: Color::Magenta,
        };
        let sparkline = charts::stacked_braille_graph(&[turn_layer], sparkline_width, 1);
        spans.push("  ".into());
        spans.extend(sparkline.into_iter().flat_map(|row| row.spans));
    }
    Line::from(spans)
}

pub(super) fn token_breakdown(tokens: TokenUsage) -> String {
    if tokens.total() == 0 {
        return MISSING.to_owned();
    }
    format!(
        "{}  in {}  out {}  cache r {} w {}",
        format::compact_count(tokens.total()),
        format::compact_count(tokens.input),
        format::compact_count(tokens.output),
        format::compact_count(tokens.cache_read),
        format::compact_count(tokens.cache_write),
    )
}

fn cost_line(session: &Session) -> Line<'static> {
    let cost = format::cost_or_missing(session.estimated_cost_usd);
    let mut spans = vec![label("cost"), format!("{COST_PREFIX}{cost}").bold()];
    spans.extend(pull_request_spans(session));
    Line::from(spans)
}

fn pull_request_spans(session: &Session) -> Vec<Span<'static>> {
    let Some(pr_url) = &session.pr_url else {
        return Vec::new();
    };
    let link_style = Style::new().fg(Color::Blue).underlined();
    vec!["  PR ".dim(), Span::styled(pr_url.clone(), link_style)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN_STYLE: StatStyle = StatStyle {
        width: 80,
        palette: None,
    };

    fn text_of(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn the_repository_line_names_the_main_repository_of_a_worktree() {
        let repository = Repository {
            root: "/work/acme/webapp".into(),
            name: "webapp".into(),
            is_worktree: true,
        };

        let lines = stat_lines(&Session::default(), Some(&repository), PLAIN_STYLE);

        assert_eq!(
            text_of(&lines)[0],
            "repo    webapp  worktree of /work/acme/webapp"
        );
    }

    #[test]
    fn missing_usage_renders_as_placeholders() {
        let lines = stat_lines(&Session::default(), None, PLAIN_STYLE);

        let text = text_of(&lines).join("\n");
        assert!(text.contains("context -"), "{text}");
        assert!(text.contains("tokens  -"), "{text}");
        assert!(text.contains("cost    ≈$-"), "{text}");
        assert!(text.contains("model   - · "), "{text}");
    }
}
