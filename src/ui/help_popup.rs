use ratatui::Frame;
use ratatui::layout::Constraint;
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::panel;
use crate::app::App;

const BORDER_COLOUR: Color = Color::Cyan;
const KEY_COLUMN_GAP: usize = 2;
const POPUP_PADDING: u16 = 4;

struct KeyBinding {
    keys: &'static str,
    action: &'static str,
    needs_unread_tracking: bool,
    needs_prompt_answers: bool,
}

struct KeyGroup {
    title: &'static str,
    bindings: &'static [KeyBinding],
}

const fn binding(keys: &'static str, action: &'static str) -> KeyBinding {
    KeyBinding {
        keys,
        action,
        needs_unread_tracking: false,
        needs_prompt_answers: false,
    }
}

const fn prompt_answer_binding(keys: &'static str, action: &'static str) -> KeyBinding {
    KeyBinding {
        needs_prompt_answers: true,
        ..binding(keys, action)
    }
}

const BROWSE_KEY_GROUPS: &[KeyGroup] = &[
    KeyGroup {
        title: "Navigate",
        bindings: &[
            binding("j/k  ↑/↓", "move the selection"),
            binding("pgup/pgdn", "move the selection a page"),
            binding("n/N", "next / previous session waiting for you"),
            binding("/", "search"),
        ],
    },
    KeyGroup {
        title: "Sessions",
        bindings: &[
            binding("enter", "jump to the selected agent"),
            binding("tab  i", "open the full detail view"),
            KeyBinding {
                keys: "d",
                action: "dismiss an unread session without jumping",
                needs_unread_tracking: true,
                needs_prompt_answers: false,
            },
            prompt_answer_binding("a", "allow a permission prompt once"),
            prompt_answer_binding("D", "deny a permission prompt"),
            binding("x", "kill the selected session"),
            binding("p", "pin or unpin a top-level row (this view only)"),
            binding("r", "set a nickname for the session; empty clears it"),
            binding("o", "open its directory with [actions] open_command"),
            binding("O", "open its pull request in the browser"),
            binding("y", "copy its path, branch, PR URL or cd command"),
            binding("H", "browse sessions that have ended"),
        ],
    },
    KeyGroup {
        title: "View",
        bindings: &[
            binding("v", "cycle the view"),
            binding("space", "fold or unfold a group or subagent tree"),
            binding("h/l  ←/→", "collapse / expand, or move to the parent"),
            binding("+/-", "expand / collapse everything"),
            binding("s/S", "cycle the sort column / reverse it"),
            binding("1 2 3", "toggle the usage, context and detail panels"),
        ],
    },
    KeyGroup {
        title: "Other",
        bindings: &[binding("?", "close this help"), binding("q", "quit")],
    },
];

const DETAIL_KEY_GROUPS: &[KeyGroup] = &[
    KeyGroup {
        title: "Navigate",
        bindings: &[
            binding("j/k  ↑/↓", "scroll"),
            binding("pgup/pgdn", "scroll a page"),
            binding("g/G", "jump to the top / bottom"),
        ],
    },
    KeyGroup {
        title: "Sessions",
        bindings: &[
            binding("enter", "jump to the agent"),
            prompt_answer_binding("a", "allow a permission prompt once"),
            prompt_answer_binding("D", "deny a permission prompt"),
            binding("x", "kill the session"),
            binding("o", "open its directory with [actions] open_command"),
            binding("O", "open its pull request in the browser"),
            binding("y", "copy its path, branch, PR URL or cd command"),
        ],
    },
    KeyGroup {
        title: "Other",
        bindings: &[
            binding("esc  tab  q", "back to the dashboard"),
            binding("?", "close this help"),
        ],
    },
];

const HISTORY_KEY_GROUPS: &[KeyGroup] = &[
    KeyGroup {
        title: "Navigate",
        bindings: &[
            binding("j/k  ↑/↓", "move the selection"),
            binding("pgup/pgdn", "move the selection a page"),
            binding("g/G", "jump to the first / last session"),
            binding(
                "/",
                "filter by title, project, branch or id; enter keeps it",
            ),
        ],
    },
    KeyGroup {
        title: "Sessions",
        bindings: &[binding("y", "copy the command that resumes the session")],
    },
    KeyGroup {
        title: "Other",
        bindings: &[
            binding("esc  q  H", "back to the dashboard"),
            binding("?", "close this help"),
        ],
    },
];

pub(super) fn render(frame: &mut Frame, app: &App) {
    let lines = help_lines(app);
    let content_width = lines.iter().map(Line::width).max().unwrap_or(0);
    let width = u16::try_from(content_width).unwrap_or(u16::MAX);
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let popup_area = frame.area().centered(
        Constraint::Length(width.saturating_add(POPUP_PADDING)),
        Constraint::Length(height.saturating_add(2)),
    );
    frame.render_widget(Clear, popup_area);
    frame.render_widget(
        Paragraph::new(lines).block(panel(" Keys ", BORDER_COLOUR)),
        popup_area,
    );
}

fn help_lines(app: &App) -> Vec<Line<'static>> {
    let groups = if app.history().is_some() {
        HISTORY_KEY_GROUPS
    } else if app.detail_view().is_some() {
        DETAIL_KEY_GROUPS
    } else {
        BROWSE_KEY_GROUPS
    };
    let key_column_width = groups
        .iter()
        .flat_map(|group| group.bindings)
        .map(|binding| binding.keys.chars().count())
        .max()
        .unwrap_or(0);
    let mut lines = Vec::new();
    for group in groups {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::from(group.title.bold()));
        lines.extend(
            group
                .bindings
                .iter()
                .filter(|binding| !binding.needs_unread_tracking || app.is_tracking_unread())
                .filter(|binding| !binding.needs_prompt_answers || app.can_answer_prompts())
                .map(|binding| binding_line(binding, key_column_width)),
        );
    }
    lines
}

fn binding_line(binding: &KeyBinding, key_column_width: usize) -> Line<'static> {
    let padded_keys = format!(
        "{:<width$}",
        binding.keys,
        width = key_column_width + KEY_COLUMN_GAP
    );
    Line::from(vec![
        Span::raw("  "),
        padded_keys.cyan(),
        binding.action.into(),
    ])
}
