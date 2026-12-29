use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::{format, theme};
use crate::model::{Agent, ChatLog, ChatRole};

pub(super) const LABEL_WIDTH: usize = 8;
pub(super) const CHAT_LABEL_WIDTH: usize = 2;

pub(super) fn label(name: &str) -> Span<'static> {
    format!("{name:<LABEL_WIDTH$}").dim()
}

pub(super) fn labelled(name: &str, text: String) -> Line<'static> {
    Line::from(vec![label(name), text.into()])
}

pub(super) fn single_line_field(name: &str, value: Option<&str>) -> Line<'static> {
    labelled(name, value.unwrap_or(format::MISSING).to_owned())
}

pub(super) fn chat_label(role: ChatRole) -> Span<'static> {
    match role {
        ChatRole::User => "U ".cyan().bold(),
        ChatRole::Assistant => "A ".green().bold(),
        ChatRole::Tool => "⚙ ".magenta(),
    }
}

pub(super) fn chat_heading(chat: &ChatLog) -> Line<'static> {
    Line::from(format!("chat ({})", chat.total()).bold().fg(theme::ACCENT))
}

pub(super) fn omitted_messages_row(omitted: usize) -> Line<'static> {
    let noun = if omitted == 1 { "message" } else { "messages" };
    Line::from(format!("+{omitted} {noun}").dim())
}

pub(super) fn older_messages_not_shown_row(omitted: usize) -> Line<'static> {
    Line::from(format!("{omitted} older messages not shown").dim())
}

pub(super) fn loading_history_row() -> Line<'static> {
    Line::from("loading the full history…".dim())
}

pub(super) fn history_failed_row(error: &str) -> Line<'static> {
    Line::from(format!("could not load the full history: {error}").red())
}

pub(super) fn unavailable_chat_rows(agent: Agent) -> [Line<'static>; 2] {
    [
        Line::from("chat".bold()),
        Line::from(format!("chat is not available for {}", agent.name()).dim()),
    ]
}
