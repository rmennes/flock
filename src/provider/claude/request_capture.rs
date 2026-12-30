//! Turns the input of a tool call into the [`PendingRequest`] shown while it waits.

use serde_json::Value;

use super::capped_text::CappedText;
use super::mcp_arguments::argument_lines;
use crate::pending_request::{
    EXIT_PLAN_MODE_TOOL, LineChanges, PendingRequest, RequestDetail, RequestOrigin, is_mcp_tool,
};

const REQUEST_MAX_BYTES: usize = 4 * 1024;
pub(super) const PLAN_MAX_BYTES: usize = 64 * 1024;
const MAX_OPTIONS_SHOWN: usize = 8;

pub(super) struct ToolCall<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub input_json: Option<&'a str>,
    pub cwd: Option<&'a str>,
}

struct Captured {
    detail: RequestDetail,
    is_truncated: bool,
}

pub(super) fn capture_request(call: &ToolCall) -> PendingRequest {
    let input: Option<Value> = call
        .input_json
        .and_then(|json| serde_json::from_str(json).ok());
    let captured = input
        .as_ref()
        .and_then(|input| capture_known_tool(call, input))
        .unwrap_or_else(|| capture_raw(input.as_ref()));
    PendingRequest {
        tool_use_id: call.id.to_owned(),
        tool_name: call.name.to_owned(),
        origin: RequestOrigin::MainThread,
        detail: captured.detail,
        is_truncated: captured.is_truncated,
    }
}

fn capture_known_tool(call: &ToolCall, input: &Value) -> Option<Captured> {
    match call.name {
        "Bash" => capture_command(input, call.cwd),
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => capture_edit(call.name, input),
        "WebFetch" => capture_url(input, "url"),
        "WebSearch" => capture_url(input, "query"),
        "AskUserQuestion" => capture_question(input),
        EXIT_PLAN_MODE_TOOL => capture_plan(input),
        name if is_mcp_tool(name) => capture_arguments(input),
        _ => None,
    }
}

fn capture_command(input: &Value, cwd: Option<&str>) -> Option<Captured> {
    let (text, is_truncated) = capped(input.get("command")?.as_str()?);
    Some(Captured {
        detail: RequestDetail::Command {
            text,
            cwd: cwd.map(str::to_owned),
        },
        is_truncated,
    })
}

fn capture_edit(tool_name: &str, input: &Value) -> Option<Captured> {
    let path = input
        .get("file_path")
        .or_else(|| input.get("notebook_path"))?
        .as_str()?;
    let (path, is_truncated) = capped(path);
    Some(Captured {
        detail: RequestDetail::Path {
            path,
            changes: line_changes(tool_name, input),
        },
        is_truncated,
    })
}

fn line_changes(tool_name: &str, input: &Value) -> Option<LineChanges> {
    match tool_name {
        "Edit" => Some(replacement_changes(input)),
        "Write" => Some(LineChanges {
            added: line_count(input.get("content")),
            removed: 0,
        }),
        "MultiEdit" => {
            let edits = input.get("edits")?.as_array()?;
            Some(edits.iter().map(replacement_changes).fold(
                LineChanges {
                    added: 0,
                    removed: 0,
                },
                |total, edit| LineChanges {
                    added: total.added + edit.added,
                    removed: total.removed + edit.removed,
                },
            ))
        }
        _ => None,
    }
}

fn replacement_changes(replacement: &Value) -> LineChanges {
    LineChanges {
        added: line_count(replacement.get("new_string")),
        removed: line_count(replacement.get("old_string")),
    }
}

fn line_count(text: Option<&Value>) -> usize {
    text.and_then(Value::as_str)
        .map_or(0, |text| text.lines().count())
}

fn capture_url(input: &Value, key: &str) -> Option<Captured> {
    let (url, is_truncated) = capped(input.get(key)?.as_str()?);
    Some(Captured {
        detail: RequestDetail::Url(url),
        is_truncated,
    })
}

/// Only the first question is shown; any further ones count as truncation.
fn capture_question(input: &Value) -> Option<Captured> {
    let questions = input.get("questions")?.as_array()?;
    let first = questions.first()?;
    let (text, mut is_truncated) = capped(first.get("question")?.as_str()?);
    let labels: Vec<&str> = first
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|option| option.get("label")?.as_str())
        .collect();
    is_truncated |= questions.len() > 1 || labels.len() > MAX_OPTIONS_SHOWN;
    let options = labels
        .into_iter()
        .take(MAX_OPTIONS_SHOWN)
        .map(|label| {
            let (label, label_is_truncated) = capped(label);
            is_truncated |= label_is_truncated;
            label
        })
        .collect();
    Some(Captured {
        detail: RequestDetail::Question { text, options },
        is_truncated,
    })
}

fn capture_plan(input: &Value) -> Option<Captured> {
    let (text, is_truncated) = capped_to(input.get("plan")?.as_str()?, PLAN_MAX_BYTES);
    Some(Captured {
        detail: RequestDetail::Plan { text },
        is_truncated,
    })
}

fn capture_arguments(input: &Value) -> Option<Captured> {
    let arguments = input
        .as_object()
        .filter(|arguments| !arguments.is_empty())?;
    let (lines, is_truncated) = capped(&argument_lines(arguments));
    Some(Captured {
        detail: RequestDetail::Arguments(lines),
        is_truncated,
    })
}

fn capture_raw(input: Option<&Value>) -> Captured {
    let (json, is_truncated) = capped(&input.map(Value::to_string).unwrap_or_default());
    Captured {
        detail: RequestDetail::Raw(json),
        is_truncated,
    }
}

fn capped(text: &str) -> (String, bool) {
    capped_to(text, REQUEST_MAX_BYTES)
}

fn capped_to(text: &str, max_bytes: usize) -> (String, bool) {
    let mut capped = CappedText::new(max_bytes);
    capped.push_str(text);
    (capped.as_str().to_owned(), capped.is_truncated())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn capture(name: &str, input: Value) -> PendingRequest {
        capture_request(&ToolCall {
            id: "toolu_1",
            name,
            input_json: Some(&input.to_string()),
            cwd: Some("/work/app"),
        })
    }

    #[test]
    fn bash_keeps_the_full_command_and_the_working_directory() {
        let request = capture(
            "Bash",
            json!({"command": "cargo test\n  --all", "description": "x"}),
        );

        assert_eq!(
            request.detail,
            RequestDetail::Command {
                text: "cargo test\n  --all".into(),
                cwd: Some("/work/app".into())
            }
        );
        assert!(!request.is_truncated);
    }

    #[test]
    fn a_command_over_the_cap_is_cut_and_flagged() {
        let command = "x".repeat(REQUEST_MAX_BYTES * 2);

        let request = capture("Bash", json!({"command": command}));

        let RequestDetail::Command { text, .. } = request.detail else {
            panic!("expected a command");
        };
        assert!(text.len() <= REQUEST_MAX_BYTES);
        assert!(request.is_truncated);
    }

    #[test]
    fn edit_counts_replaced_and_new_lines_without_an_excerpt() {
        let request = capture(
            "Edit",
            json!({"file_path": "/work/app/src/main.rs", "old_string": "a\nb\nc", "new_string": "d\ne"}),
        );

        assert_eq!(
            request.detail,
            RequestDetail::Path {
                path: "/work/app/src/main.rs".into(),
                changes: Some(LineChanges {
                    added: 2,
                    removed: 3
                })
            }
        );
    }

    #[test]
    fn write_counts_every_line_as_added() {
        let request = capture(
            "Write",
            json!({"file_path": "/work/app/new.rs", "content": "a\nb\nc\n"}),
        );

        assert_eq!(
            request.detail,
            RequestDetail::Path {
                path: "/work/app/new.rs".into(),
                changes: Some(LineChanges {
                    added: 3,
                    removed: 0
                })
            }
        );
    }

    #[test]
    fn multi_edit_sums_its_edits() {
        let request = capture(
            "MultiEdit",
            json!({"file_path": "/f", "edits": [
                {"old_string": "a", "new_string": "b\nc"},
                {"old_string": "d\ne", "new_string": "f"},
            ]}),
        );

        assert_eq!(
            request.detail,
            RequestDetail::Path {
                path: "/f".into(),
                changes: Some(LineChanges {
                    added: 3,
                    removed: 3
                })
            }
        );
    }

    #[test]
    fn notebook_edit_shows_the_path_without_counts() {
        let request = capture(
            "NotebookEdit",
            json!({"notebook_path": "/n.ipynb", "new_source": "x"}),
        );

        assert_eq!(
            request.detail,
            RequestDetail::Path {
                path: "/n.ipynb".into(),
                changes: None
            }
        );
    }

    #[test]
    fn web_tools_show_the_url_or_the_query() {
        let fetch = capture(
            "WebFetch",
            json!({"url": "https://example.com", "prompt": "p"}),
        );
        let search = capture("WebSearch", json!({"query": "rust ratatui"}));

        assert_eq!(
            fetch.detail,
            RequestDetail::Url("https://example.com".into())
        );
        assert_eq!(search.detail, RequestDetail::Url("rust ratatui".into()));
    }

    #[test]
    fn a_question_lists_its_options() {
        let request = capture(
            "AskUserQuestion",
            json!({"questions": [{"question": "Which budget?", "options": [
                {"label": "Per request", "description": "d"},
                {"label": "Per run", "description": "d"},
            ]}]}),
        );

        assert_eq!(
            request.detail,
            RequestDetail::Question {
                text: "Which budget?".into(),
                options: vec!["Per request".into(), "Per run".into()]
            }
        );
        assert!(!request.is_truncated);
    }

    #[test]
    fn further_questions_flag_truncation() {
        let request = capture(
            "AskUserQuestion",
            json!({"questions": [{"question": "One?"}, {"question": "Two?"}]}),
        );

        assert!(request.is_truncated);
    }

    #[test]
    fn unknown_tools_show_compact_json_of_the_input() {
        let request = capture("UnknownTool", json!({"sql": "select 1", "limit": 5}));

        assert_eq!(
            request.detail,
            RequestDetail::Raw(r#"{"limit":5,"sql":"select 1"}"#.into())
        );
    }

    #[test]
    fn an_mcp_tool_shows_one_line_per_argument() {
        let request = capture("mcp__db__query", json!({"sql": "select 1", "limit": 5}));

        assert_eq!(
            request.detail,
            RequestDetail::Arguments("limit: 5\nsql: select 1".into())
        );
    }

    #[test]
    fn mcp_arguments_over_the_cap_are_cut_and_flagged() {
        let request = capture(
            "mcp__db__query",
            json!({"sql": "x".repeat(REQUEST_MAX_BYTES * 2)}),
        );

        let RequestDetail::Arguments(lines) = request.detail else {
            panic!("expected arguments");
        };
        assert!(lines.len() <= REQUEST_MAX_BYTES);
        assert!(request.is_truncated);
    }

    #[test]
    fn a_known_tool_without_its_expected_input_falls_back_to_raw() {
        let request = capture("Bash", json!({"unexpected": true}));

        assert_eq!(
            request.detail,
            RequestDetail::Raw(r#"{"unexpected":true}"#.into())
        );
    }

    #[test]
    fn the_request_starts_on_the_main_thread() {
        let request = capture("Bash", json!({"command": "ls"}));

        assert_eq!(request.origin, RequestOrigin::MainThread);
        assert_eq!(request.tool_use_id, "toolu_1");
    }

    fn capture_json(name: &str, input_json: Option<&str>, cwd: Option<&str>) -> PendingRequest {
        capture_request(&ToolCall {
            id: "toolu_1",
            name,
            input_json,
            cwd,
        })
    }

    #[test]
    fn a_command_without_a_known_working_directory_shows_none() {
        let request = capture_json("Bash", Some(r#"{"command": "ls"}"#), None);

        assert_eq!(
            request.detail,
            RequestDetail::Command {
                text: "ls".into(),
                cwd: None
            }
        );
    }

    #[test]
    fn a_call_without_input_shows_an_empty_raw_detail() {
        let request = capture_json("Bash", None, Some("/work/app"));

        assert_eq!(request.detail, RequestDetail::Raw(String::new()));
        assert!(!request.is_truncated);
    }

    #[test]
    fn a_call_with_unparseable_input_shows_an_empty_raw_detail() {
        let request = capture_json("UnknownTool", Some("{cut off"), None);

        assert_eq!(request.detail, RequestDetail::Raw(String::new()));
    }

    #[test]
    fn raw_input_over_the_cap_is_cut_and_flagged() {
        let request = capture(
            "UnknownTool",
            json!({"sql": "x".repeat(REQUEST_MAX_BYTES * 2)}),
        );

        let RequestDetail::Raw(json) = request.detail else {
            panic!("expected raw input");
        };
        assert!(json.len() <= REQUEST_MAX_BYTES);
        assert!(request.is_truncated);
    }

    #[test]
    fn an_edit_without_replaced_text_counts_no_lines() {
        let request = capture("Edit", json!({"file_path": "/f"}));

        assert_eq!(
            request.detail,
            RequestDetail::Path {
                path: "/f".into(),
                changes: Some(LineChanges {
                    added: 0,
                    removed: 0
                })
            }
        );
    }

    #[test]
    fn a_multi_edit_without_its_edit_list_shows_the_path_without_counts() {
        let request = capture("MultiEdit", json!({"file_path": "/f"}));

        assert_eq!(
            request.detail,
            RequestDetail::Path {
                path: "/f".into(),
                changes: None
            }
        );
    }

    #[test]
    fn an_edit_without_a_path_falls_back_to_raw() {
        let request = capture("Write", json!({"content": "a"}));

        assert_eq!(
            request.detail,
            RequestDetail::Raw(r#"{"content":"a"}"#.into())
        );
    }

    #[test]
    fn a_path_over_the_cap_is_cut_and_flagged() {
        let request = capture(
            "Write",
            json!({"file_path": "p".repeat(REQUEST_MAX_BYTES * 2)}),
        );

        let RequestDetail::Path { path, .. } = request.detail else {
            panic!("expected a path");
        };
        assert!(path.len() <= REQUEST_MAX_BYTES);
        assert!(request.is_truncated);
    }

    #[test]
    fn a_url_over_the_cap_is_cut_and_flagged() {
        let request = capture(
            "WebFetch",
            json!({"url": "u".repeat(REQUEST_MAX_BYTES * 2)}),
        );

        let RequestDetail::Url(url) = request.detail else {
            panic!("expected a url");
        };
        assert!(url.len() <= REQUEST_MAX_BYTES);
        assert!(request.is_truncated);
    }

    #[test]
    fn a_question_shows_at_most_eight_options_and_flags_the_rest() {
        let options: Vec<Value> = (1..=9)
            .map(|n| json!({"label": format!("option {n}")}))
            .collect();

        let request = capture(
            "AskUserQuestion",
            json!({"questions": [{"question": "Which?", "options": options}]}),
        );

        let RequestDetail::Question { options, .. } = request.detail else {
            panic!("expected a question");
        };
        assert_eq!(options.len(), 8);
        assert_eq!(options.last().map(String::as_str), Some("option 8"));
        assert!(request.is_truncated);
    }

    #[test]
    fn exit_plan_mode_keeps_the_whole_plan() {
        let plan = "# Plan\n\n- first\n- second";

        let request = capture("ExitPlanMode", json!({"plan": plan}));

        assert_eq!(request.detail, RequestDetail::Plan { text: plan.into() });
        assert!(!request.is_truncated);
    }

    #[test]
    fn a_plan_longer_than_a_request_but_within_the_plan_cap_is_not_cut() {
        let plan = "x".repeat(REQUEST_MAX_BYTES * 4);

        let request = capture("ExitPlanMode", json!({"plan": plan}));

        assert!(request.is_plan());
        assert!(!request.is_truncated);
    }

    #[test]
    fn a_plan_over_the_plan_cap_is_cut_and_flagged() {
        let plan = "x".repeat(PLAN_MAX_BYTES * 2);

        let request = capture("ExitPlanMode", json!({"plan": plan}));

        let RequestDetail::Plan { text } = request.detail else {
            panic!("expected a plan");
        };
        assert!(text.len() <= PLAN_MAX_BYTES);
        assert!(request.is_truncated);
    }

    #[test]
    fn exit_plan_mode_without_a_plan_falls_back_to_raw() {
        let request = capture("ExitPlanMode", json!({"unexpected": true}));

        assert_eq!(
            request.detail,
            RequestDetail::Raw(r#"{"unexpected":true}"#.into())
        );
    }

    #[test]
    fn a_question_without_options_shows_just_the_text() {
        let request = capture(
            "AskUserQuestion",
            json!({"questions": [{"question": "Sure?"}]}),
        );

        assert_eq!(
            request.detail,
            RequestDetail::Question {
                text: "Sure?".into(),
                options: vec![]
            }
        );
        assert!(!request.is_truncated);
    }

    #[test]
    fn a_question_call_without_questions_falls_back_to_raw() {
        let request = capture("AskUserQuestion", json!({"questions": []}));

        assert_eq!(
            request.detail,
            RequestDetail::Raw(r#"{"questions":[]}"#.into())
        );
    }

    #[test]
    fn a_question_option_over_the_cap_flags_truncation() {
        let request = capture(
            "AskUserQuestion",
            json!({"questions": [{"question": "Which?", "options": [
                {"label": "l".repeat(REQUEST_MAX_BYTES * 2)}
            ]}]}),
        );

        assert!(request.is_truncated);
    }
}
