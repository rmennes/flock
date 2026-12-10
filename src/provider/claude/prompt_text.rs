use super::capped_text::TRUNCATION_MARKER;
use super::transcript_line::{BlockKind, UserContent};

/// Prefixes of user-role text that Claude Code or another harness wrote: local commands,
/// shell escapes, interruptions, reminders and messages from other agents. None of it is text
/// the user typed to the model.
const HARNESS_TEXT_PREFIXES: [&str; 16] = [
    "<local-command-stdout>",
    "<local-command-stderr>",
    "<local-command-caveat>",
    "<command-name>",
    "<command-message>",
    "<bash-input>",
    "<bash-stdout>",
    "<bash-stderr>",
    "<task-notification>",
    "<teammate-message",
    "<system-reminder>",
    "<new-diagnostics>",
    "<tools-used-before-summary>",
    "<fork-boilerplate>",
    "<total_tokens>",
    "[Request interrupted",
];

/// The text the user typed, or `None` for tool results and text a harness wrote.
pub(crate) fn typed_text(content: &UserContent) -> Option<String> {
    let typed_text = match content {
        UserContent::Text(text) if is_harness_text(text) => return None,
        UserContent::Text(text) => text.clone(),
        UserContent::Blocks(blocks) => blocks
            .iter()
            .filter(|block| block.kind == BlockKind::Text)
            .filter_map(|block| block.text.as_deref())
            .filter(|text| !is_harness_text(text))
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let trimmed = typed_text.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_owned())
}

fn is_harness_text(text: &str) -> bool {
    let trimmed = text.trim_start();
    HARNESS_TEXT_PREFIXES
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
}

/// Collapses whitespace, drops terminal control characters and truncates to `max_chars`.
pub(crate) fn single_line_excerpt(text: &str, max_chars: usize) -> String {
    let flattened: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    if flattened.chars().count() <= max_chars {
        return flattened;
    }
    let mut truncated: String = flattened.chars().take(max_chars - 1).collect();
    truncated.push(TRUNCATION_MARKER);
    truncated
}
