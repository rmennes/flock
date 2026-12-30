//! Renders the arguments of an MCP tool call, whose names and types differ per tool.

use serde_json::{Map, Value};

use super::prompt_text::single_line_excerpt;
use super::tool_description::TOOL_ARGUMENT_KEYS;

const ARGUMENT_MAX_CHARS: usize = 60;
const MASK: &str = "***";
const SECRET_NAME_ENDINGS: [&str; 8] = [
    "token",
    "password",
    "secret",
    "apikey",
    "privatekey",
    "authorization",
    "cookie",
    "credentials",
];

/// Every argument as `name=value` on one line, for the chat log.
pub(super) fn inline_arguments(arguments: &Map<String, Value>) -> String {
    let pairs: Vec<String> = arguments
        .iter()
        .map(|(name, value)| {
            let shown = if is_secret(name) {
                MASK.to_owned()
            } else {
                inline_value(value)
            };
            format!("{}={shown}", single_line_excerpt(name, ARGUMENT_MAX_CHARS))
        })
        .collect();
    pairs.join(" ")
}

/// The one argument that says most about the call, for the table's current task.
pub(super) fn headline_argument(arguments: &Map<String, Value>) -> Option<String> {
    let well_known = TOOL_ARGUMENT_KEYS
        .iter()
        .filter_map(|&name| arguments.get_key_value(name));
    well_known
        .chain(arguments)
        .filter(|(name, _)| !is_secret(name))
        .filter_map(|(_, value)| value.as_str())
        .map(|text| single_line_excerpt(text, ARGUMENT_MAX_CHARS))
        .find(|excerpt| !excerpt.is_empty())
}

/// Every argument in full and unmasked, because it is read to decide whether to approve.
pub(super) fn argument_lines(arguments: &Map<String, Value>) -> String {
    let lines: Vec<String> = arguments
        .iter()
        .map(|(name, value)| match value {
            Value::String(text) => format!("{name}: {}", text.replace('\n', "\n  ")),
            other => format!("{name}: {other}"),
        })
        .collect();
    lines.join("\n")
}

fn inline_value(value: &Value) -> String {
    match value {
        Value::String(text) => {
            let excerpt = single_line_excerpt(text, ARGUMENT_MAX_CHARS);
            if excerpt.is_empty() || excerpt.contains(' ') {
                format!("\"{excerpt}\"")
            } else {
                excerpt
            }
        }
        Value::Array(_) => "[…]".to_owned(),
        Value::Object(_) => "{…}".to_owned(),
        scalar => scalar.to_string(),
    }
}

/// Matches on the end of the name, so that counts such as `max_tokens` stay readable.
fn is_secret(name: &str) -> bool {
    let normalized = name.to_ascii_lowercase().replace(['_', '-'], "");
    SECRET_NAME_ENDINGS
        .iter()
        .any(|ending| normalized.ends_with(ending))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn arguments(input: Value) -> Map<String, Value> {
        input.as_object().expect("an object").clone()
    }

    #[test]
    fn inline_arguments_name_every_value_and_collapse_nested_ones() {
        let inline = inline_arguments(&arguments(json!({
            "fields": ["summary"],
            "filter": {"open": true},
            "issue": "ABC-1",
            "limit": 50,
            "sql": "select *\nfrom t",
        })));

        assert_eq!(
            inline,
            r#"fields=[…] filter={…} issue=ABC-1 limit=50 sql="select * from t""#
        );
    }

    #[test]
    fn a_long_inline_value_is_shortened() {
        let inline = inline_arguments(&arguments(json!({"body": "x".repeat(200)})));

        assert_eq!(
            inline,
            format!("body={}…", "x".repeat(ARGUMENT_MAX_CHARS - 1))
        );
    }

    #[test]
    fn secrets_are_masked_inline_but_token_counts_are_not() {
        let inline = inline_arguments(&arguments(json!({
            "API-Key": "k",
            "accessToken": "t",
            "max_tokens": 10,
        })));

        assert_eq!(inline, "API-Key=*** accessToken=*** max_tokens=10");
    }

    #[test]
    fn the_headline_prefers_a_well_known_argument() {
        let headline = headline_argument(&arguments(json!({"cloudId": "c", "query": "open bugs"})));

        assert_eq!(headline.as_deref(), Some("open bugs"));
    }

    #[test]
    fn the_headline_falls_back_to_the_first_text_that_is_not_a_secret() {
        let headline = headline_argument(&arguments(
            json!({"api_key": "k", "limit": 5, "issue": "ABC-1"}),
        ));

        assert_eq!(headline.as_deref(), Some("ABC-1"));
    }

    #[test]
    fn a_call_without_text_arguments_has_no_headline() {
        assert_eq!(headline_argument(&arguments(json!({"limit": 5}))), None);
    }

    #[test]
    fn argument_lines_keep_every_value_whole_and_indent_continuations() {
        let lines = argument_lines(&arguments(json!({
            "body": "first\nsecond",
            "fields": ["a", "b"],
            "token": "t",
        })));

        assert_eq!(
            lines,
            "body: first\n  second\nfields: [\"a\",\"b\"]\ntoken: t"
        );
    }
}
