use ratatui::Frame;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::popup;
use crate::actions::CopyTarget;
use crate::app::App;

pub(super) fn render(frame: &mut Frame, app: &App) {
    let lines = CopyTarget::ALL
        .into_iter()
        .map(|target| entry_line(target, app.can_copy(target)))
        .collect();
    popup::render(frame, " Copy ", lines);
}

fn entry_line(target: CopyTarget, is_available: bool) -> Line<'static> {
    let key = format!("{}  ", target.key());
    if is_available {
        Line::from(vec![Span::raw(" "), key.cyan(), target.label().into()])
    } else {
        Line::from(format!(" {key}{}", target.label()).dim())
    }
}
