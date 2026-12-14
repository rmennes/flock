use ratatui::Frame;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::popup;
use crate::jump::PlanChoice;

pub(super) fn render(frame: &mut Frame) {
    let lines = vec![
        choice_line("1", PlanChoice::ManuallyApproveEdits),
        choice_line("2", PlanChoice::UseAutoMode),
        Line::from(" esc  close, nothing is sent".dim()),
    ];
    popup::render(frame, " Approve plan ", lines);
}

fn choice_line(key: &'static str, choice: PlanChoice) -> Line<'static> {
    Line::from(vec![
        Span::raw(" "),
        format!("{key}  ").cyan(),
        format!("approve, {}", choice.label()).into(),
    ])
}
