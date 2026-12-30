use serde_json::{Map, Value};

use super::mcp_arguments::{headline_argument, inline_arguments};
use super::prompt_text::single_line_excerpt;
use super::request_capture::line_changes;
use super::subagents::is_spawn_tool;
use super::transcript_line::AssistantBlock;
use crate::pending_request::{EXIT_PLAN_MODE_TOOL, is_mcp_tool, plan_title, tool_label};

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

/// A tool call, or just its arguments, as it reads in the table and in the chat log.
pub(super) struct ToolCallDescription {
    /// One line, for the table's current task.
    pub(super) short: String,
    /// For the chat log, which caps the length.
    pub(super) full: String,
}

impl ToolCallDescription {
    fn of_text(text: &str) -> Self {
        Self {
            short: excerpt_of_first_line(text),
            full: text.to_owned(),
        }
    }

    fn of_path(path: &str) -> Self {
        Self {
            short: last_two_path_components(path),
            full: path.to_owned(),
        }
    }

    fn followed_by(self, suffix: &str) -> Self {
        Self {
            short: format!("{}{suffix}", self.short),
            full: format!("{}{suffix}", self.full),
        }
    }
}

pub(super) fn describe_tool_call(tool_name: &str, block: &AssistantBlock) -> ToolCallDescription {
    let input: Map<String, Value> = block
        .input_json()
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default();
    let label = tool_label(tool_name);
    if is_mcp_tool(tool_name) && !input.is_empty() {
        return describe_mcp_call(&label, &input);
    }
    match describe_arguments(tool_name, &input) {
        Some(arguments) => ToolCallDescription {
            short: format!("{label} {}", arguments.short),
            full: format!("{label} {}", arguments.full),
        },
        None => ToolCallDescription {
            short: label.clone(),
            full: label,
        },
    }
}

fn describe_mcp_call(label: &str, input: &Map<String, Value>) -> ToolCallDescription {
    let short = match headline_argument(input) {
        Some(argument) => format!("{label} {argument}"),
        None => label.to_owned(),
    };
    ToolCallDescription {
        short,
        full: format!("{label} {}", inline_arguments(input)),
    }
}

fn describe_arguments(tool_name: &str, input: &Map<String, Value>) -> Option<ToolCallDescription> {
    let specific = match tool_name {
        "Grep" | "Glob" => describe_search(input),
        "Read" => describe_read(input),
        "Edit" | "Write" | "MultiEdit" => describe_edit(tool_name, input),
        "SendMessage" => describe_message(input),
        "SubagentHandback" => text_of(input, "message").map(ToolCallDescription::of_text),
        "TaskStop" => text_of(input, "task_id").map(ToolCallDescription::of_text),
        "AskUserQuestion" => describe_question(input),
        EXIT_PLAN_MODE_TOOL => {
            text_of(input, "plan").map(|plan| ToolCallDescription::of_text(plan_title(plan)))
        }
        name if is_spawn_tool(name) => describe_spawn(input),
        _ => None,
    };
    specific.or_else(|| describe_well_known_argument(input))
}

fn describe_well_known_argument(input: &Map<String, Value>) -> Option<ToolCallDescription> {
    TOOL_ARGUMENT_KEYS.iter().find_map(|&key| {
        let value = text_of(input, key)?;
        Some(if key.ends_with("path") {
            ToolCallDescription::of_path(value)
        } else {
            ToolCallDescription::of_text(value)
        })
    })
}

fn describe_search(input: &Map<String, Value>) -> Option<ToolCallDescription> {
    let pattern = text_of(input, "pattern")?;
    let searched = ToolCallDescription {
        short: format!("\"{}\"", excerpt_of_first_line(pattern)),
        full: format!("\"{pattern}\""),
    };
    let Some(path) = text_of(input, "path") else {
        return Some(searched);
    };
    Some(ToolCallDescription {
        short: format!("{} in {}", searched.short, last_two_path_components(path)),
        full: format!("{} in {path}", searched.full),
    })
}

fn describe_read(input: &Map<String, Value>) -> Option<ToolCallDescription> {
    let file = ToolCallDescription::of_path(text_of(input, "file_path")?);
    let offset = input.get("offset").and_then(Value::as_u64);
    let limit = input.get("limit").and_then(Value::as_u64);
    let range = match (offset, limit) {
        (None, None) => String::new(),
        (Some(first), None) => format!(" from line {first}"),
        (first, Some(count)) => {
            let first = first.unwrap_or(1);
            let last = first.saturating_add(count.saturating_sub(1));
            format!(" lines {first}–{last}")
        }
    };
    Some(file.followed_by(&range))
}

fn describe_edit(tool_name: &str, input: &Map<String, Value>) -> Option<ToolCallDescription> {
    let file = ToolCallDescription::of_path(text_of(input, "file_path")?);
    let counts = line_changes(tool_name, input)
        .filter(|changes| changes.added + changes.removed > 0)
        .map(|changes| format!(" +{} -{}", changes.added, changes.removed))
        .unwrap_or_default();
    Some(file.followed_by(&counts))
}

fn describe_message(input: &Map<String, Value>) -> Option<ToolCallDescription> {
    let recipient = text_of(input, "to")?;
    let message = text_of(input, "message");
    let headline = text_of(input, "summary").or(message)?;
    Some(ToolCallDescription {
        short: format!("→ {recipient}: {}", excerpt_of_first_line(headline)),
        full: format!("→ {recipient}: {}", message.unwrap_or(headline)),
    })
}

fn describe_question(input: &Map<String, Value>) -> Option<ToolCallDescription> {
    let question = input.get("questions")?.get(0)?.get("question")?.as_str()?;
    Some(ToolCallDescription::of_text(question))
}

fn describe_spawn(input: &Map<String, Value>) -> Option<ToolCallDescription> {
    let task = ToolCallDescription::of_text(text_of(input, "description")?);
    let Some(agent_type) = text_of(input, "subagent_type") else {
        return Some(task);
    };
    Some(ToolCallDescription {
        short: format!("({agent_type}) {}", task.short),
        full: format!("({agent_type}) {}", task.full),
    })
}

fn text_of<'a>(input: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    input.get(key)?.as_str()
}

fn excerpt_of_first_line(text: &str) -> String {
    single_line_excerpt(
        text.lines().next().unwrap_or_default(),
        TOOL_ARGUMENT_MAX_CHARS,
    )
}

fn last_two_path_components(path: &str) -> String {
    let components: Vec<&str> = path.rsplit('/').take(2).collect();
    components.into_iter().rev().collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn described(tool_name: &str, input: Value) -> ToolCallDescription {
        let block = json!({"type": "tool_use", "name": tool_name, "input": input}).to_string();
        let block: AssistantBlock = serde_json::from_str(&block).expect("a tool call block");
        describe_tool_call(tool_name, &block)
    }

    #[test]
    fn a_search_shows_what_is_searched_for_and_where() {
        let search = described(
            "Grep",
            json!({"pattern": "fn main", "path": "/repo/app/src"}),
        );

        assert_eq!(search.short, "Grep \"fn main\" in app/src");
        assert_eq!(search.full, "Grep \"fn main\" in /repo/app/src");
    }

    #[test]
    fn a_search_without_a_folder_shows_only_the_pattern() {
        assert_eq!(
            described("Glob", json!({"pattern": "*.rs"})).short,
            "Glob \"*.rs\""
        );
    }

    #[test]
    fn a_read_names_the_lines_it_asks_for() {
        let read = |input| described("Read", input).short;

        assert_eq!(
            read(json!({"file_path": "/r/src/app.rs", "offset": 100, "limit": 51})),
            "Read src/app.rs lines 100–150"
        );
        assert_eq!(
            read(json!({"file_path": "/r/src/app.rs", "limit": 20})),
            "Read src/app.rs lines 1–20"
        );
        assert_eq!(
            read(json!({"file_path": "/r/src/app.rs", "offset": 7})),
            "Read src/app.rs from line 7"
        );
    }

    #[test]
    fn an_edit_counts_the_lines_it_changes() {
        let edit = described(
            "Edit",
            json!({"file_path": "/r/src/app.rs", "old_string": "a", "new_string": "b\nc"}),
        );

        assert_eq!(edit.short, "Edit src/app.rs +2 -1");
    }

    #[test]
    fn a_message_names_its_recipient_and_keeps_the_whole_text_in_the_chat() {
        let message = described(
            "SendMessage",
            json!({"to": "reviewer", "summary": "tests pass", "message": "All tests pass."}),
        );

        assert_eq!(message.short, "SendMessage → reviewer: tests pass");
        assert_eq!(message.full, "SendMessage → reviewer: All tests pass.");
    }

    #[test]
    fn a_spawned_agent_shows_its_type_before_its_task() {
        let spawn = described(
            "Agent",
            json!({"subagent_type": "Explore", "description": "find the loader"}),
        );

        assert_eq!(spawn.short, "Agent (Explore) find the loader");
    }

    #[test]
    fn a_question_and_a_plan_show_what_they_are_about() {
        let question = described(
            "AskUserQuestion",
            json!({"questions": [{"question": "Which database?"}]}),
        );
        let plan = described(
            "ExitPlanMode",
            json!({"plan": "# Add retry logic\n\n- one"}),
        );

        assert_eq!(question.short, "AskUserQuestion Which database?");
        assert_eq!(plan.short, "ExitPlanMode Add retry logic");
    }

    #[test]
    fn a_stopped_task_and_a_handback_show_their_argument() {
        assert_eq!(
            described("TaskStop", json!({"task_id": "b1"})).short,
            "TaskStop b1"
        );
        assert_eq!(
            described("SubagentHandback", json!({"message": "Done.\nDetails"})).short,
            "SubagentHandback Done."
        );
    }

    #[test]
    fn a_call_without_a_telling_argument_shows_only_its_name() {
        assert_eq!(described("ListAgents", json!({})).full, "ListAgents");
    }
}
