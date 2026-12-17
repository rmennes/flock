use super::prompt_text::single_line_excerpt;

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
    /// The whole argument, for the chat log; the chat caps its length.
    pub(super) full: String,
}

pub(super) fn describe_tool_call(
    tool_name: &str,
    argument: Option<(&str, String)>,
) -> ToolCallDescription {
    let Some((key, value)) = argument else {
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

fn last_two_path_components(path: &str) -> String {
    let components: Vec<&str> = path.rsplit('/').take(2).collect();
    components.into_iter().rev().collect::<Vec<_>>().join("/")
}
