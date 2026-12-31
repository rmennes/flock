use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph};

use super::fields;
use super::format::{self, MISSING};
use super::{
    FOOTER_ROWS, HEADER_ROWS, attention, detail_panel, footer, header, panel, pending_request_view,
    session_stats, theme,
};
use crate::app::{App, COLLAPSED_CHAT_TAIL_LEN, ChatHistory, DetailView, Viewport};
use crate::model::{Attention, ChatEntry, ChatLog, EpochMillis, Session, Subagent};

pub(super) fn render(frame: &mut Frame, app: &App) {
    let [header_area, body_area, footer_area] = split_screen(frame.area());
    header::render(frame, header_area, app);
    footer::render(frame, footer_area, app);
    let (Some(session), Some(view)) = (app.selected_session(), app.detail_view()) else {
        return;
    };
    let title = match app.selected_subagent() {
        Some(subagent) => detail_panel::subagent_title(subagent, session),
        None => detail_panel::title(session),
    };
    let block = panel(title, theme::DETAIL_BORDER);
    let inner = block.inner(body_area);
    let lines = content_lines(app, session, inner.width);
    let block = block.title_bottom(bottom_border(view, inner.height, lines.len()));
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .scroll((view.scroll_offset(), 0)),
        body_area,
    );
}

pub(super) fn viewport(app: &App, frame_area: Rect) -> Viewport {
    let Some(session) = app.selected_session() else {
        return Viewport::default();
    };
    let [_, body_area, _] = split_screen(frame_area);
    let inner = Block::bordered().inner(body_area);
    let line_count = content_lines(app, session, inner.width).len();
    let line_count = u16::try_from(line_count).unwrap_or(u16::MAX);
    Viewport {
        page_height: inner.height,
        max_scroll_offset: line_count.saturating_sub(inner.height),
    }
}

fn split_screen(area: Rect) -> [Rect; 3] {
    Layout::vertical([
        Constraint::Length(HEADER_ROWS),
        Constraint::Fill(1),
        Constraint::Length(FOOTER_ROWS),
    ])
    .areas(area)
}

fn content_lines(app: &App, session: &Session, width: u16) -> Vec<Line<'static>> {
    match app.selected_subagent() {
        Some(subagent) => subagent_content_lines(subagent, width),
        None => session_content_lines(app, session, width),
    }
}

fn subagent_content_lines(subagent: &Subagent, width: u16) -> Vec<Line<'static>> {
    let mut lines = detail_panel::subagent_lines(subagent, EpochMillis::now());
    lines.extend(chat_section(
        &subagent.recent_chat,
        width,
        fields::omitted_messages_row(subagent.recent_chat.omitted),
    ));
    lines
}

fn session_content_lines(app: &App, session: &Session, width: u16) -> Vec<Line<'static>> {
    let mut lines =
        pending_request_view::block_lines(session, EpochMillis::now(), width, usize::MAX);
    if session.attention == Attention::NeedsPlan {
        lines.push(Line::from("─".repeat(usize::from(width)).dim()));
        lines.push(Line::default());
    }
    lines.extend(session_stats::stat_lines(
        session,
        app.repository_of(session),
        session_stats::StatStyle {
            width,
            palette: app.terminal_palette(),
        },
    ));
    lines.extend(state_lines(session, EpochMillis::now()));
    lines.extend(session_chat_lines(app, session, width));
    lines
}

fn state_lines(session: &Session, now: EpochMillis) -> Vec<Line<'static>> {
    let state_colour = attention::attention_colour(session.attention);
    let mut state = vec![
        fields::label("state"),
        attention::state_label(session).fg(state_colour).bold(),
    ];
    if let Some(reason) = &session.waiting_reason {
        state.push(format!("  {reason}").into());
    }
    let started = if session.started_at.0 == 0 {
        MISSING.to_owned()
    } else {
        format!("{} ago", format::age(session.started_at, now))
    };
    vec![
        Line::from(state),
        Line::from(vec![
            fields::label("task"),
            session
                .current_task
                .clone()
                .unwrap_or_else(|| MISSING.to_owned())
                .into(),
        ]),
        Line::from(vec![fields::label("started"), started.into()]),
        Line::from(vec![
            fields::label("session"),
            session.session_id.clone().dim(),
        ]),
    ]
}

fn session_chat_lines(app: &App, session: &Session, width: u16) -> Vec<Line<'static>> {
    if !session.agent.has_transcript() {
        let mut lines = vec![Line::default()];
        lines.extend(fields::unavailable_chat_rows(session.agent));
        return lines;
    }
    let tail = &session.recent_chat;
    let Some(view) = app.detail_view() else {
        return chat_section(tail, width, fields::omitted_messages_row(tail.omitted));
    };
    match view.chat_history() {
        ChatHistory::TailOnly => {
            chat_section(tail, width, fields::omitted_messages_row(tail.omitted))
        }
        ChatHistory::Loading => {
            let mut lines = chat_section(tail, width, fields::omitted_messages_row(tail.omitted));
            lines.insert(2, fields::loading_history_row());
            lines
        }
        ChatHistory::Failed(error) => {
            let mut lines = chat_section(tail, width, fields::omitted_messages_row(tail.omitted));
            lines.insert(2, fields::history_failed_row(error));
            lines
        }
        ChatHistory::Loaded(log) if view.is_chat_expanded() => chat_section(
            log,
            width,
            fields::older_messages_not_shown_row(log.omitted),
        ),
        ChatHistory::Loaded(log) => {
            let collapsed = log.collapsed(COLLAPSED_CHAT_TAIL_LEN);
            let omitted_row = fields::omitted_messages_row(collapsed.omitted);
            chat_section(&collapsed, width, omitted_row)
        }
    }
}

/// The first prompt, `omitted_row` where messages are left out and the rest of the chat,
/// each message wrapped under its label and set apart by a blank line.
fn chat_section(chat: &ChatLog, width: u16, omitted_row: Line<'static>) -> Vec<Line<'static>> {
    let mut lines = vec![Line::default(), fields::chat_heading(chat)];
    let Some((first, tail)) = chat.entries.split_first() else {
        lines.push(Line::from(MISSING));
        return lines;
    };
    let text_width = usize::from(width).saturating_sub(fields::CHAT_LABEL_WIDTH);
    lines.extend(message_lines(first, text_width));
    if chat.omitted > 0 {
        lines.push(Line::default());
        lines.push(omitted_row);
    }
    for entry in tail {
        lines.push(Line::default());
        lines.extend(message_lines(entry, text_width));
    }
    lines
}
fn message_lines(entry: &ChatEntry, text_width: usize) -> Vec<Line<'static>> {
    format::hanging_indent_lines(fields::chat_label(entry.role), &entry.text, text_width)
}

fn bottom_border(view: &DetailView, page_height: u16, line_count: usize) -> Line<'static> {
    let position = scroll_position(view.scroll_offset(), page_height, line_count);
    if !view.is_following() {
        return position;
    }
    let mut spans = vec![" following ".dim()];
    spans.extend(position.spans);
    Line::from(spans).right_aligned()
}

pub(super) fn scroll_position(
    scroll_offset: u16,
    page_height: u16,
    line_count: usize,
) -> Line<'static> {
    if line_count <= usize::from(page_height) {
        return Line::default();
    }
    let first = usize::from(scroll_offset) + 1;
    let last = (usize::from(scroll_offset) + usize::from(page_height)).min(line_count);
    Line::from(format!(" {first}-{last}/{line_count} ").dim()).right_aligned()
}
