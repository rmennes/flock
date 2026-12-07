use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use super::format;
use crate::model::Session;

/// Border lines plus directory, process facts and two lines of the last prompt.
pub const HEIGHT: u16 = 6;

pub fn render(frame: &mut Frame, area: Rect, session: &Session) {
    let version = session.version.as_deref().unwrap_or("?");
    let lines = vec![
        labelled("dir     ", format::home_relative(&session.cwd)),
        labelled(
            "via     ",
            format!(
                "{}  version {version}  pid {}",
                session.entrypoint, session.pid
            ),
        ),
        labelled("prompt  ", session.last_prompt.clone().unwrap_or_default()),
    ];
    let block = Block::bordered().title(Span::from(format!(" {} ", session.name)).bold());
    let detail = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    frame.render_widget(detail, area);
}

fn labelled(label: &'static str, text: String) -> Line<'static> {
    Line::from(vec![label.dim(), text.into()])
}
