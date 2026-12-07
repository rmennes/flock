use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph};

use super::format::{self, MISSING};
use super::{FOOTER_ROWS, HEADER_ROWS, detail, footer, header, panel, session_table};
use crate::app::{App, DetailViewport};
use crate::model::{EpochMillis, Session};

const BORDER_COLOUR: Color = Color::Gray;
const HEADING_COLOUR: Color = Color::Cyan;

pub fn render(frame: &mut Frame, app: &App) {
    let [header_area, body_area, footer_area] = split_screen(frame.area());
    header::render(frame, header_area, app);
    footer::render(frame, footer_area, app);
    let (Some(session), Some(view)) = (app.selected_session(), app.detail_view()) else {
        return;
    };
    let block = panel(detail::title(session), BORDER_COLOUR);
    let inner = block.inner(body_area);
    let lines = content_lines(session, inner.width, format::now());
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

pub fn viewport(app: &App, frame_area: Rect) -> DetailViewport {
    let Some(session) = app.selected_session() else {
        return DetailViewport::default();
    };
    let [_, body_area, _] = split_screen(frame_area);
    let inner = Block::bordered().inner(body_area);
    let line_count = content_lines(session, inner.width, format::now()).len();
    let line_count = u16::try_from(line_count).unwrap_or(u16::MAX);
    DetailViewport {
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

fn content_lines(session: &Session, width: u16, now: EpochMillis) -> Vec<Line<'static>> {
    let mut lines = detail::stat_lines(session, width);
    lines.extend(state_lines(session, now));
    lines.extend(conversation_section(
        "last question",
        session.last_prompt.as_deref(),
        width,
    ));
    lines.extend(conversation_section(
        "last answer",
        session.last_answer.as_deref(),
        width,
    ));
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

fn conversation_section(heading: &str, text: Option<&str>, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::default(),
        Line::from(heading.to_owned().bold().fg(HEADING_COLOUR)),
    ];
    let Some(text) = text else {
        lines.push(Line::from(MISSING));
        return lines;
    };
    lines.extend(format::wrap(text, width.into()).into_iter().map(Line::from));
    lines
}

fn scroll_position(scroll_offset: u16, page_height: u16, line_count: usize) -> Line<'static> {
    if line_count <= usize::from(page_height) {
        return Line::default();
    }
    let first = usize::from(scroll_offset) + 1;
    let last = (usize::from(scroll_offset) + usize::from(page_height)).min(line_count);
    Line::from(format!(" {first}-{last}/{line_count} ").dim()).right_aligned()
}
