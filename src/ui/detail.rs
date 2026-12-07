use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::format::{self, COST_PREFIX, MISSING};
use super::{charts, panel};
use crate::app::{display_name, known_total_tokens};
use crate::model::Session;

pub const LABEL_WIDTH: usize = 8;
/// From this inner width the conversation sits beside the stats instead of below them.
const SIDE_BY_SIDE_MIN_WIDTH: u16 = 110;
const QUESTION_AND_ANSWER_ROWS: u16 = 2;
const CONTEXT_METER_WIDTH: usize = 16;
const TURN_SPARKLINE_MAX_WIDTH: usize = 16;
const BORDER_COLOUR: Color = Color::Gray;

pub fn render(frame: &mut Frame, area: Rect, session: &Session) {
    if area.is_empty() {
        return;
    }
    let block = panel(title(session), BORDER_COLOUR);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let (stats_area, conversation_area) = split_stats_and_conversation(inner, session);
    frame.render_widget(
        Paragraph::new(stat_lines(session, stats_area.width)),
        stats_area,
    );
    frame.render_widget(
        Paragraph::new(conversation_lines(
            session,
            conversation_area.width,
            conversation_area.height,
        )),
        conversation_area,
    );
}

pub fn title(session: &Session) -> Line<'static> {
    let shown_name = display_name(session);
    if session.title.is_none() {
        return Line::from(format!(" {shown_name} "));
    }
    Line::from(vec![
        format!(" {shown_name} ").into(),
        format!("· {} ", session.name).dim(),
    ])
}

fn split_stats_and_conversation(inner: Rect, session: &Session) -> (Rect, Rect) {
    if inner.width >= SIDE_BY_SIDE_MIN_WIDTH {
        let [stats_area, conversation_area] =
            Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
                .spacing(2)
                .areas(inner);
        return (stats_area, conversation_area);
    }
    let stat_count = u16::try_from(stat_lines(session, inner.width).len()).unwrap_or(u16::MAX);
    let stats_height = stat_count.min(inner.height.saturating_sub(QUESTION_AND_ANSWER_ROWS));
    let [stats_area, conversation_area] =
        Layout::vertical([Constraint::Length(stats_height), Constraint::Fill(1)]).areas(inner);
    (stats_area, conversation_area)
}

pub fn stat_lines(session: &Session, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![
        directory_line(session),
        labelled("where", format::location_description(&session.location)),
        process_line(session),
        context_line(session),
        tokens_line(session, width),
        cost_line(session),
    ];
    if !session.collect_errors.is_empty() {
        lines.push(Line::from(vec![
            label("error"),
            session.collect_errors.join("; ").light_red(),
        ]));
    }
    lines
}

pub fn label(name: &str) -> Span<'static> {
    format!("{name:<LABEL_WIDTH$}").dim()
}

fn labelled(name: &str, text: String) -> Line<'static> {
    Line::from(vec![label(name), text.into()])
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
    labelled(
        "model",
        format!("{model} · {} · pid {}", launcher.trim_start(), session.pid),
    )
}

fn context_line(session: &Session) -> Line<'static> {
    let mut spans = vec![label("context")];
    match session.context {
        Some(context) => {
            let percent = context.percent();
            let colour = charts::context_colour(percent);
            spans.extend(charts::meter(percent, CONTEXT_METER_WIDTH, colour));
            spans.push(format!(" {}", format::percent(percent)).fg(colour).bold());
            spans.push(
                format!(
                    "  {}/{}",
                    format::compact_count(context.used_tokens),
                    format::compact_count(context.window_tokens)
                )
                .dim(),
            );
        }
        None => spans.push(MISSING.into()),
    }
    if session.compactions > 0 {
        spans.push(format!("  compacted {}×", session.compactions).into());
    }
    Line::from(spans)
}

fn tokens_line(session: &Session, width: u16) -> Line<'static> {
    let Some(total) = known_total_tokens(session) else {
        return labelled("tokens", MISSING.to_owned());
    };
    let tokens = session.tokens;
    let breakdown = format!(
        "{}  in {}  out {}  cache r {} w {}",
        format::compact_count(total),
        format::compact_count(tokens.input),
        format::compact_count(tokens.output),
        format::compact_count(tokens.cache_read),
        format::compact_count(tokens.cache_write),
    );
    let used_width = LABEL_WIDTH + breakdown.chars().count() + 2;
    let mut spans = vec![label("tokens"), breakdown.into()];
    let sparkline_width = usize::from(width)
        .saturating_sub(used_width)
        .min(TURN_SPARKLINE_MAX_WIDTH);
    if !session.recent_turn_tokens.is_empty() && sparkline_width > 0 {
        let sparkline = charts::braille_graph(&session.recent_turn_tokens, sparkline_width, 1);
        spans.push("  ".into());
        spans.extend(sparkline.into_iter().map(|row| row.magenta()));
    }
    Line::from(spans)
}

fn cost_line(session: &Session) -> Line<'static> {
    let cost = session
        .estimated_cost_usd
        .map_or_else(|| MISSING.to_owned(), format::cost_amount);
    let mut spans = vec![label("cost"), format!("{COST_PREFIX}{cost}").bold()];
    if let Some(pr_url) = &session.pr_url {
        spans.push("  PR ".dim());
        spans.push(Span::styled(
            pr_url.clone(),
            Style::new().fg(Color::Blue).underlined(),
        ));
    }
    Line::from(spans)
}

/// The last question and answer, each cut to fit `height` rows. The question gets half the
/// rows, or more when the answer is short, so a long question never crowds out the answer.
fn conversation_lines(session: &Session, width: u16, height: u16) -> Vec<Line<'static>> {
    let height = usize::from(height);
    let text_width = usize::from(width).saturating_sub(LABEL_WIDTH);
    let question = single_paragraph(session.last_prompt.as_deref());
    let answer = single_paragraph(session.last_answer.as_deref());
    let answer_rows_needed = format::wrap(&answer, text_width).len();
    let question_row_budget = height
        .div_ceil(2)
        .max(height.saturating_sub(answer_rows_needed));
    let question_rows = format::wrap(&question, text_width)
        .len()
        .min(question_row_budget)
        .max(1);
    let answer_rows = height.saturating_sub(question_rows);
    let mut lines = labelled_block(
        "asked",
        format::wrap_truncated(&question, text_width, question_rows),
    );
    if answer_rows > 0 {
        lines.extend(labelled_block(
            "answer",
            format::wrap_truncated(&answer, text_width, answer_rows),
        ));
    }
    lines
}

fn single_paragraph(text: Option<&str>) -> String {
    let Some(text) = text else {
        return MISSING.to_owned();
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn labelled_block(name: &str, wrapped: Vec<String>) -> Vec<Line<'static>> {
    wrapped
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            let prefix = if index == 0 {
                label(name)
            } else {
                Span::raw(" ".repeat(LABEL_WIDTH))
            };
            Line::from(vec![prefix, text.into()])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn short_question_and_answer_take_one_line_each() {
        let session = Session {
            last_prompt: Some("Add tests".into()),
            last_answer: Some("Done".into()),
            ..Session::default()
        };

        let lines = conversation_lines(&session, 40, 6);

        assert_eq!(text_of(&lines), ["asked   Add tests", "answer  Done"]);
    }

    #[test]
    fn long_question_is_cut_to_half_the_rows_and_answer_fills_the_rest() {
        let session = Session {
            last_prompt: Some("one two three four five six seven eight".into()),
            last_answer: Some("alpha beta gamma delta epsilon zeta eta theta".into()),
            ..Session::default()
        };

        let lines = conversation_lines(&session, 18, 4);

        assert_eq!(
            text_of(&lines),
            [
                "asked   one two",
                "        three fou…",
                "answer  alpha beta",
                "        gamma…",
            ]
        );
    }

    #[test]
    fn long_question_uses_the_rows_a_short_answer_leaves() {
        let session = Session {
            last_prompt: Some("one two three four five six seven eight".into()),
            last_answer: Some("ok".into()),
            ..Session::default()
        };

        let lines = conversation_lines(&session, 18, 4);

        assert_eq!(
            text_of(&lines),
            [
                "asked   one two",
                "        three four",
                "        five six…",
                "answer  ok",
            ]
        );
    }

    #[test]
    fn missing_conversation_shows_placeholders() {
        let lines = conversation_lines(&Session::default(), 40, 2);

        assert_eq!(text_of(&lines), ["asked   -", "answer  -"]);
    }

    #[test]
    fn missing_usage_renders_as_placeholders() {
        let lines = stat_lines(&Session::default(), 80);

        let text = text_of(&lines).join("\n");
        assert!(text.contains("context -"), "{text}");
        assert!(text.contains("tokens  -"), "{text}");
        assert!(text.contains("cost    ≈$-"), "{text}");
        assert!(text.contains("model   - · "), "{text}");
    }
}
