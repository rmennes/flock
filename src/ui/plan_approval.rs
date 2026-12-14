use ratatui::Frame;
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::{Line, Span};

use super::popup;
use crate::app::PlanOption;

const SELECTION_MARKER: &str = "› ";
const NO_MARKER: &str = "  ";

pub(super) fn render(frame: &mut Frame, selected: PlanOption) {
    let mut lines: Vec<Line<'static>> = PlanOption::ALL
        .into_iter()
        .enumerate()
        .map(|(index, option)| option_line(index + 1, option, option == selected))
        .collect();
    lines.push(Line::from(
        " ↑/↓ move · enter pick · esc closes, nothing is sent".dim(),
    ));
    popup::render(frame, " Approve plan ", lines);
}

fn option_line(number: usize, option: PlanOption, is_selected: bool) -> Line<'static> {
    let marker = if is_selected {
        SELECTION_MARKER
    } else {
        NO_MARKER
    };
    let line = Line::from(vec![
        Span::raw(format!(" {marker}")),
        format!("{number}  ").cyan(),
        option.label().into(),
    ]);
    if is_selected {
        line.style(Style::new().add_modifier(Modifier::REVERSED))
    } else {
        line
    }
}
