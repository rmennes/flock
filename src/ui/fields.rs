use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::{format, theme};
use crate::model::{ChatLog, ChatRole};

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
