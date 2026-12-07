use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use super::format;
use crate::model::Session;

/// Border lines plus directory, location, process facts and two lines for the last prompt
/// or collect errors.
pub const HEIGHT: u16 = 7;

pub fn render(frame: &mut Frame, area: Rect, session: &Session) {
    let version = session.version.as_deref().unwrap_or("?");
    let mut lines = vec![
        labelled("dir     ", format::home_relative(&session.cwd)),
        labelled("where   ", format::location_description(&session.location)),
        labelled(
            "via     ",
            format!(
                "{}  version {version}  pid {}",
                session.entrypoint, session.pid
            ),
        ),
    ];
    if !session.collect_errors.is_empty() {
        lines.push(Line::from(vec![
            "error   ".dim(),
            session.collect_errors.join("; ").light_red(),
        ]));
    }
    lines.push(labelled(
        "prompt  ",
        session.last_prompt.clone().unwrap_or_default(),
    ));
    let block = Block::bordered().title(Span::from(format!(" {} ", session.name)).bold());
    let detail = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    frame.render_widget(detail, area);
}

fn labelled(label: &'static str, text: String) -> Line<'static> {
    Line::from(vec![label.dim(), text.into()])
}
