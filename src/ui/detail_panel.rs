use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::charts::{self, GraphLayer};
use super::fields::{
    CHAT_LABEL_WIDTH, LABEL_WIDTH, chat_heading, chat_label, label, labelled, omitted_messages_row,
};
use super::format::{self, COST_PREFIX, MISSING};
use super::{attention, numbered_panel, pending_request_view, theme};
use crate::app::{App, GroupRow, Panel, Repository, TableRow};
use crate::model::{ChatEntry, ChatLog, EpochMillis, Session, Subagent, TokenUsage};

/// From this inner width the chat log sits beside the stats instead of below them.
const SIDE_BY_SIDE_MIN_WIDTH: u16 = 110;
/// The chat title and the latest message.
const CHAT_MIN_ROWS: u16 = 2;
const PANEL_REQUEST_BODY_LINES: usize = 8;
const CONTEXT_METER_WIDTH: usize = 16;
const TURN_SPARKLINE_MAX_WIDTH: usize = 16;

/// Details of the selected row: a session, a subagent, or the members of a group.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &App) {
    if area.is_empty() {
        return;
    }
    if let (Some(subagent), Some(session)) = (app.selected_subagent(), app.selected_session()) {
        render_subagent(frame, area, session, subagent);
    } else if let Some(session) = app.selected_session() {
        render_session(frame, area, app, session);
    } else if let Some(TableRow::Group(group_row)) = app.selected_row() {
        render_group(frame, area, app, group_row);
    }
}

fn render_session(frame: &mut Frame, area: Rect, app: &App, session: &Session) {
    let repository = app.repository_of(session);
    let block = numbered_panel(Panel::Detail, title(session), theme::DETAIL_BORDER);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let stat_count =
        u16::try_from(panel_lines(session, repository, inner.width).len()).unwrap_or(u16::MAX);
    let (stats_area, chat_area) = split_stats_and_chat(inner, stat_count);
    frame.render_widget(
        Paragraph::new(panel_lines(session, repository, stats_area.width)),
        stats_area,
    );
    frame.render_widget(
        Paragraph::new(chat_lines(
            &session.recent_chat,
            chat_area.width,
            chat_area.height,
        )),
        chat_area,
    );
}

fn render_subagent(frame: &mut Frame, area: Rect, session: &Session, subagent: &Subagent) {
    let block = numbered_panel(
        Panel::Detail,
        subagent_title(subagent, session),
        theme::DETAIL_BORDER,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let stat_lines = subagent_lines(subagent, EpochMillis::now());
    let stat_count = u16::try_from(stat_lines.len()).unwrap_or(u16::MAX);
    let (stats_area, chat_area) = split_stats_and_chat(inner, stat_count);
    frame.render_widget(Paragraph::new(stat_lines), stats_area);
    frame.render_widget(
        Paragraph::new(chat_lines(
            &subagent.recent_chat,
            chat_area.width,
            chat_area.height,
        )),
        chat_area,
    );
}

pub(super) fn subagent_title(subagent: &Subagent, session: &Session) -> Line<'static> {
    Line::from(vec![
        format!(" {} ", subagent.agent_type).into(),
        format!("· {} ", session.display_name()).dim(),
    ])
}

pub(super) fn subagent_lines(subagent: &Subagent, now: EpochMillis) -> Vec<Line<'static>> {
    let age_of = |at: Option<EpochMillis>| {
        at.map_or_else(
            || MISSING.to_owned(),
            |at| format!("{} ago", format::age(at, now)),
        )
    };
    let state = if subagent.is_running {
        "running".green().bold()
    } else {
        "done".dim()
    };
    let cost = format::cost_or_missing(subagent.estimated_cost_usd);
    vec![
        labelled("type", subagent.agent_type.clone()),
        labelled(
            "task",
            subagent
                .description
                .clone()
                .unwrap_or_else(|| MISSING.to_owned()),
        ),
        labelled(
            "model",
            subagent.model.clone().unwrap_or_else(|| MISSING.to_owned()),
        ),
        Line::from(vec![label("state"), state]),
        labelled("tokens", token_breakdown(subagent.tokens)),
        Line::from(vec![label("cost"), format!("{COST_PREFIX}{cost}").bold()]),
        labelled(
            "started",
            format!(
                "{}  last active {}",
                age_of(subagent.started_at),
                age_of(subagent.last_activity_at)
            ),
        ),
        Line::from(vec![label("agent"), subagent.agent_id.clone().dim()]),
    ]
}

fn render_group(frame: &mut Frame, area: Rect, app: &App, group_row: &GroupRow) {
    let block = numbered_panel(
        Panel::Detail,
        format!(" {} ", group_row.group.label),
        theme::DETAIL_BORDER,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let lines: Vec<Line> = group_row
        .session_indices
        .iter()
        .map(|&session_index| member_line(&app.sessions()[session_index]))
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

fn member_line(session: &Session) -> Line<'static> {
    let colour = attention::attention_colour(session.attention);
    let cost = format::cost_or_missing(session.estimated_cost_usd);
    Line::from(vec![
        format!("{:<11}", attention::state_label(session)).fg(colour),
        format!("{COST_PREFIX}{cost:<6} ").dim(),
        session.display_name().to_owned().into(),
    ])
}

pub(super) fn title(session: &Session) -> Line<'static> {
    let shown_name = session.display_name();
    if shown_name == session.name {
        return Line::from(format!(" {shown_name} "));
    }
    Line::from(vec![
        format!(" {shown_name} ").into(),
        format!("· {} ", session.name).dim(),
    ])
}

fn split_stats_and_chat(inner: Rect, stat_count: u16) -> (Rect, Rect) {
    if inner.width >= SIDE_BY_SIDE_MIN_WIDTH {
        let [stats_area, chat_area] =
            Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
                .spacing(2)
                .areas(inner);
        return (stats_area, chat_area);
    }
    let stats_height = stat_count.min(inner.height.saturating_sub(CHAT_MIN_ROWS));
    let [stats_area, chat_area] =
        Layout::vertical([Constraint::Length(stats_height), Constraint::Fill(1)]).areas(inner);
    (stats_area, chat_area)
}

fn panel_lines(
    session: &Session,
    repository: Option<&Repository>,
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = pending_request_view::block_lines(
        session,
        EpochMillis::now(),
        width,
        PANEL_REQUEST_BODY_LINES,
    );
    lines.extend(stat_lines(session, repository, width));
    lines
}

pub(super) fn stat_lines(
    session: &Session,
    repository: Option<&Repository>,
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = vec![
        repository_line(repository),
        directory_line(session),
        labelled("where", format::location_description(&session.location)),
        process_line(session),
        compaction_line(session),
        context_line(session),
        tokens_line(session, width),
        cost_line(session),
    ];
    if !session.problems.is_empty() {
        lines.push(Line::from(vec![
            label("error"),
            Span::styled(session.problems.join("; "), theme::error()),
        ]));
    }
    lines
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
    let mut details = format!("{model} · {}", launcher.trim_start());
    if let Some(process) = &session.process {
        details.push_str(&format!(" · pid {}", process.pid));
    }
    labelled("model", details)
}

/// `compact  ████░░ 57%  229k/~400k`, with `~` when lek assumed Claude Code's default.
fn compaction_line(session: &Session) -> Line<'static> {
    let mut spans = vec![label("compact")];
    let Some(context) = session.context else {
        spans.push(MISSING.into());
        return Line::from(spans);
    };
    let window = context.auto_compact_window;
    let estimate_marker = format::estimate_marker(window.source.is_estimate());
    spans.extend(gauge_spans(
        context.auto_compact_percent(),
        context.used_tokens,
        format!("{estimate_marker}{}", format::compact_count(window.tokens)),
    ));
    Line::from(spans)
}

fn context_line(session: &Session) -> Line<'static> {
    let mut spans = vec![label("context")];
    match session.context {
        Some(context) => spans.extend(gauge_spans(
            context.percent(),
            context.used_tokens,
            format::compact_count(context.window_tokens),
        )),
        None => spans.push(MISSING.into()),
    }
    if session.compactions > 0 {
        spans.push(format!("  compacted {}×", session.compactions).into());
    }
    Line::from(spans)
}

fn gauge_spans(percent: f64, used_tokens: u64, window: String) -> Vec<Span<'static>> {
    let colour = charts::context_colour(percent);
    let mut spans = charts::meter(percent, CONTEXT_METER_WIDTH, colour);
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

fn token_breakdown(tokens: TokenUsage) -> String {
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
    if let Some(pr_url) = &session.pr_url {
        spans.push("  PR ".dim());
        spans.push(Span::styled(
            pr_url.clone(),
            Style::new().fg(Color::Blue).underlined(),
        ));
    }
    Line::from(spans)
}

/// The first prompt, a `+N messages` row and the newest messages that fit `height` rows under
/// the heading, one line each, newest at the bottom. The prompt and the row appear only when
/// at least one newer message still fits beside them.
fn chat_lines(chat: &ChatLog, width: u16, height: u16) -> Vec<Line<'static>> {
    let mut lines = vec![chat_heading(chat)];
    let Some((first, tail)) = chat.entries.split_first() else {
        lines.push(Line::from(MISSING.dim()));
        return lines;
    };
    let message_rows = usize::from(height).saturating_sub(lines.len());
    let text_width = usize::from(width).saturating_sub(CHAT_LABEL_WIDTH);
    let tail_cut_by_height = tail.len() > message_rows.saturating_sub(1);
    let prompt_rows = 1 + usize::from(chat.omitted > 0 || tail_cut_by_height);
    if message_rows <= prompt_rows {
        let newest = chat.entries.len().min(message_rows);
        lines.extend(
            chat.entries[chat.entries.len() - newest..]
                .iter()
                .map(|entry| chat_line(entry, text_width)),
        );
        return lines;
    }
    let tail_shown = tail.len().min(message_rows - prompt_rows);
    let omitted = chat.total() - 1 - tail_shown;
    lines.push(chat_line(first, text_width));
    if omitted > 0 {
        lines.push(omitted_messages_row(omitted));
    }
    lines.extend(
        tail[tail.len() - tail_shown..]
            .iter()
            .map(|entry| chat_line(entry, text_width)),
    );
    lines
}

fn chat_line(entry: &ChatEntry, text_width: usize) -> Line<'static> {
    let first_line = entry
        .text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .replace('\t', " ");
    Line::from(vec![
        chat_label(entry.role),
        format::truncate_to_width(&first_line, text_width).into(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ChatRole;

    fn text_of(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    fn chatting(entries: &[(ChatRole, &str)]) -> Session {
        chatting_with_omitted(entries, 0)
    }

    fn chatting_with_omitted(entries: &[(ChatRole, &str)], omitted: usize) -> Session {
        Session {
            recent_chat: ChatLog {
                entries: entries
                    .iter()
                    .map(|&(role, text)| ChatEntry {
                        role,
                        text: text.into(),
                    })
                    .collect(),
                omitted,
            },
            ..Session::default()
        }
    }

    #[test]
    fn chat_shows_the_newest_messages_that_fit_with_the_newest_last() {
        let session = chatting(&[
            (ChatRole::User, "first"),
            (ChatRole::Assistant, "second"),
            (ChatRole::Tool, "Bash cargo test"),
            (ChatRole::Assistant, "fourth"),
        ]);

        let lines = chat_lines(&session.recent_chat, 40, 3);

        assert_eq!(
            text_of(&lines),
            ["chat (4)", "⚙ Bash cargo test", "A fourth"]
        );
    }

    #[test]
    fn chat_shows_the_prompt_then_the_omitted_count_then_the_tail() {
        let session = chatting_with_omitted(
            &[
                (ChatRole::User, "first prompt"),
                (ChatRole::Assistant, "latest"),
            ],
            5,
        );

        let lines = chat_lines(&session.recent_chat, 40, 6);

        assert_eq!(
            text_of(&lines),
            ["chat (7)", "U first prompt", "+5 messages", "A latest"]
        );
    }

    #[test]
    fn chat_hides_the_omitted_row_when_nothing_was_omitted() {
        let session = chatting(&[
            (ChatRole::User, "first prompt"),
            (ChatRole::Assistant, "latest"),
        ]);

        let lines = chat_lines(&session.recent_chat, 40, 6);

        assert_eq!(text_of(&lines), ["chat (2)", "U first prompt", "A latest"]);
    }

    #[test]
    fn chat_counts_messages_the_height_hides_in_the_omitted_row() {
        let session = chatting(&[
            (ChatRole::User, "first prompt"),
            (ChatRole::Assistant, "two"),
            (ChatRole::Assistant, "three"),
            (ChatRole::Assistant, "four"),
        ]);

        let lines = chat_lines(&session.recent_chat, 40, 4);

        assert_eq!(
            text_of(&lines),
            ["chat (4)", "U first prompt", "+2 messages", "A four"]
        );
    }

    #[test]
    fn chat_drops_the_prompt_and_row_when_no_newer_message_fits_beside_them() {
        let session = chatting_with_omitted(
            &[
                (ChatRole::User, "first prompt"),
                (ChatRole::Assistant, "latest"),
            ],
            5,
        );

        let lines = chat_lines(&session.recent_chat, 40, 3);

        assert_eq!(text_of(&lines), ["chat (7)", "U first prompt", "A latest"]);
    }

    #[test]
    fn a_chat_message_shows_its_first_non_blank_line_cut_with_an_ellipsis() {
        let session = chatting(&[(
            ChatRole::Assistant,
            "\n  I added an email validator next to the password check.\nMore detail.",
        )]);

        let lines = chat_lines(&session.recent_chat, 20, 2);

        assert_eq!(text_of(&lines), ["chat (1)", "A I added an email…"]);
    }

    #[test]
    fn a_multi_line_tool_call_shows_only_its_first_line_in_the_panel() {
        let session = chatting(&[(
            ChatRole::Tool,
            "Bash cd /Users/someone/git/project\ncargo build && cargo test",
        )]);

        let lines = chat_lines(&session.recent_chat, 30, 2);

        assert_eq!(
            text_of(&lines),
            ["chat (1)", "⚙ Bash cd /Users/someone/git/…"]
        );
    }

    #[test]
    fn each_role_has_its_own_label_and_colour() {
        let labels = [ChatRole::User, ChatRole::Assistant, ChatRole::Tool].map(chat_label);

        assert_eq!(
            labels.each_ref().map(|label| label.content.as_ref()),
            ["U ", "A ", "⚙ "]
        );
        assert_eq!(
            labels.each_ref().map(|label| label.style.fg),
            [Some(Color::Cyan), Some(Color::Green), Some(Color::Magenta)]
        );
    }

    #[test]
    fn an_empty_chat_shows_a_placeholder() {
        let lines = chat_lines(&ChatLog::default(), 40, 4);

        assert_eq!(text_of(&lines), ["chat (0)", "-"]);
    }

    #[test]
    fn the_repository_line_names_the_main_repository_of_a_worktree() {
        let repository = Repository {
            root: "/work/acme/webapp".into(),
            name: "webapp".into(),
            is_worktree: true,
        };

        let lines = stat_lines(&Session::default(), Some(&repository), 80);

        assert_eq!(
            text_of(&lines)[0],
            "repo    webapp  worktree of /work/acme/webapp"
        );
    }

    #[test]
    fn missing_usage_renders_as_placeholders() {
        let lines = stat_lines(&Session::default(), None, 80);

        let text = text_of(&lines).join("\n");
        assert!(text.contains("context -"), "{text}");
        assert!(text.contains("tokens  -"), "{text}");
        assert!(text.contains("cost    ≈$-"), "{text}");
        assert!(text.contains("model   - · "), "{text}");
    }
}
