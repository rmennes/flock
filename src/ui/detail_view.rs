use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use super::format::{self, MISSING};
use super::{
    FOOTER_ROWS, HEADER_ROWS, detail, footer, header, panel, pending_request_view, session_table,
};
use crate::app::{App, Viewport};
use crate::model::{ChatEntry, EpochMillis, Session};

const BORDER_COLOUR: Color = Color::Gray;

pub(super) fn render(frame: &mut Frame, app: &App) {
    let [header_area, body_area, footer_area] = split_screen(frame.area());
    header::render(frame, header_area, app);
    footer::render(frame, footer_area, app);
    let (Some(session), Some(view)) = (app.selected_session(), app.detail_view()) else {
        return;
    };
    let block = panel(detail::title(session), BORDER_COLOUR);
    let inner = block.inner(body_area);
    let lines = content_lines(app, session, inner.width);
    let block = block.title_bottom(scroll_position(
        view.scroll_offset(),
        inner.height,
        lines.len(),
    ));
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
    let mut lines =
        pending_request_view::block_lines(session, EpochMillis::now(), width, usize::MAX);
    lines.extend(detail::stat_lines(
        session,
        app.repository_of(session),
        width,
    ));
    lines.extend(state_lines(session, EpochMillis::now()));
    lines.extend(chat_section(session, width));
    lines
}

fn state_lines(session: &Session, now: EpochMillis) -> Vec<Line<'static>> {
    let state_colour = session_table::attention_colour(session.attention);
    let mut state = vec![
        detail::label("state"),
        session_table::state_label(session).fg(state_colour).bold(),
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
            detail::label("task"),
            session
                .current_task
                .clone()
                .unwrap_or_else(|| MISSING.to_owned())
                .into(),
        ]),
        Line::from(vec![detail::label("started"), started.into()]),
        Line::from(vec![
            detail::label("session"),
            session.session_id.clone().dim(),
        ]),
    ]
}

/// The whole chat tail, each message wrapped under its label and set apart by a blank line.
fn chat_section(session: &Session, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![Line::default(), detail::chat_heading(session)];
    if session.recent_chat.is_empty() {
        lines.push(Line::from(MISSING));
        return lines;
    }
    let text_width = usize::from(width).saturating_sub(detail::CHAT_LABEL_WIDTH);
    for (position, entry) in session.recent_chat.iter().enumerate() {
        if position > 0 {
            lines.push(Line::default());
        }
        lines.extend(message_lines(entry, text_width));
    }
    lines
}

fn message_lines(entry: &ChatEntry, text_width: usize) -> Vec<Line<'static>> {
    let hanging_indent = " ".repeat(detail::CHAT_LABEL_WIDTH);
    format::wrap(&entry.text, text_width)
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            let prefix = if index == 0 {
                detail::chat_label(entry.role)
            } else {
                Span::raw(hanging_indent.clone())
            };
            Line::from(vec![prefix, text.into()])
        })
        .collect()
}

fn scroll_position(scroll_offset: u16, page_height: u16, line_count: usize) -> Line<'static> {
    if line_count <= usize::from(page_height) {
        return Line::default();
    }
    let first = usize::from(scroll_offset) + 1;
    let last = (usize::from(scroll_offset) + usize::from(page_height)).min(line_count);
    Line::from(format!(" {first}-{last}/{line_count} ").dim()).right_aligned()
}
