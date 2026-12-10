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

pub(super) fn describe_tool_call(tool_name: &str, argument: Option<(&str, String)>) -> String {
    match argument.map(|(key, value)| ToolArgument::of_input_key(key, value)) {
        Some(ToolArgument::Path(path)) => {
            format!("{tool_name} {}", last_two_path_components(&path))
        }
        Some(ToolArgument::Text(text)) => format!(
            "{tool_name} {}",
            single_line_excerpt(
                text.lines().next().unwrap_or_default(),
                TOOL_ARGUMENT_MAX_CHARS
            )
        ),
        None => tool_name.to_owned(),
    }
}

fn last_two_path_components(path: &str) -> String {
    let components: Vec<&str> = path.rsplit('/').take(2).collect();
    components.into_iter().rev().collect::<Vec<_>>().join("/")
}
