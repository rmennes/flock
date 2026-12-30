use serde_json::{Map, Value};

use super::mcp_arguments::{headline_argument, inline_arguments};
use super::prompt_text::single_line_excerpt;
use super::transcript_line::AssistantBlock;
use crate::pending_request::{is_mcp_tool, tool_label};

const TOOL_ARGUMENT_MAX_CHARS: usize = 60;

/// Tool input keys that best describe what a tool call is doing, most descriptive first.
pub(super) const TOOL_ARGUMENT_KEYS: [&str; 9] = [
    "file_path",
    "notebook_path",
    "path",
    "command",
    "pattern",
    "url",
    "query",
    "skill",
    "description",
];

enum ToolArgument {
    Path(String),
    Text(String),
}

impl ToolArgument {
    fn of_input_key(key: &str, value: String) -> Self {
        if key.ends_with("path") {
            Self::Path(value)
        } else {
            Self::Text(value)
        }
    }
}

/// How a tool call reads in the table and in the chat log.
pub(super) struct ToolCallDescription {
    /// One line, for the table's current task.
    pub(super) short: String,
    /// The arguments, for the chat log; the chat caps the length.
    pub(super) full: String,
}

pub(super) fn describe_tool_call(tool_name: &str, block: &AssistantBlock) -> ToolCallDescription {
    if is_mcp_tool(tool_name) {
        return describe_mcp_call(tool_name, block);
    }
    let Some((key, value)) = block.first_string_input(&TOOL_ARGUMENT_KEYS) else {
        return ToolCallDescription {
            short: tool_name.to_owned(),
            full: tool_name.to_owned(),
        };
    };
    let full = format!("{tool_name} {value}");
    let short_argument = match ToolArgument::of_input_key(key, value) {
        ToolArgument::Path(path) => last_two_path_components(&path),
        ToolArgument::Text(text) => single_line_excerpt(
            text.lines().next().unwrap_or_default(),
            TOOL_ARGUMENT_MAX_CHARS,
        ),
    };
    ToolCallDescription {
        short: format!("{tool_name} {short_argument}"),
        full,
    }
}

fn describe_mcp_call(tool_name: &str, block: &AssistantBlock) -> ToolCallDescription {
    let label = tool_label(tool_name);
    let arguments: Map<String, Value> = block
        .input_json()
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default();
    let short = match headline_argument(&arguments) {
        Some(argument) => format!("{label} {argument}"),
        None => label.clone(),
    };
    let full = if arguments.is_empty() {
        label
    } else {
        format!("{label} {}", inline_arguments(&arguments))
    };
    ToolCallDescription { short, full }
}

fn last_two_path_components(path: &str) -> String {
    let components: Vec<&str> = path.rsplit('/').take(2).collect();
    components.into_iter().rev().collect::<Vec<_>>().join("/")
}
