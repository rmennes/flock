use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::{format, theme};
use crate::model::{ChatRole, Session};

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

pub(super) fn chat_heading(session: &Session) -> Line<'static> {
    Line::from(
        format!("chat ({})", session.recent_chat.len())
            .bold()
            .fg(theme::ACCENT),
    )
}
