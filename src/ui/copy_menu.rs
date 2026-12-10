use ratatui::Frame;
use ratatui::layout::Constraint;
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::panel;
use crate::actions::CopyTarget;
use crate::app::App;

const BORDER_COLOUR: Color = Color::Cyan;
const POPUP_PADDING: u16 = 4;

pub(super) fn render(frame: &mut Frame, app: &App) {
    let lines: Vec<Line> = CopyTarget::ALL
        .into_iter()
        .map(|target| entry_line(target, app.can_copy(target)))
        .collect();
    let content_width = lines.iter().map(Line::width).max().unwrap_or(0);
    let width = u16::try_from(content_width).unwrap_or(u16::MAX);
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let popup_area = frame.area().centered(
        Constraint::Length(width.saturating_add(POPUP_PADDING)),
        Constraint::Length(height.saturating_add(2)),
    );
    frame.render_widget(Clear, popup_area);
    frame.render_widget(
        Paragraph::new(lines).block(panel(" Copy ", BORDER_COLOUR)),
        popup_area,
    );
}

fn entry_line(target: CopyTarget, is_available: bool) -> Line<'static> {
    let key = format!("{}  ", target.key());
    if is_available {
        Line::from(vec![Span::raw(" "), key.cyan(), target.label().into()])
    } else {
        Line::from(format!(" {key}{}", target.label()).dim())
    }
}
