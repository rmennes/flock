//! Builders for transcript lines and files shared by the tests of this provider.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use serde_json::json;

pub(crate) fn jsonl(value: serde_json::Value) -> String {
    value.to_string() + "\n"
}

pub(crate) fn append(path: &Path, text: &str) {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open file");
    file.write_all(text.as_bytes()).expect("append");
}

pub(crate) fn user_prompt(text: &str) -> String {
    jsonl(json!({
        "type": "user",
        "gitBranch": "main",
        "version": "2.1.337",
        "message": {"role": "user", "content": text},
    }))
}

pub(crate) fn tool_use(id: &str, name: &str, input: serde_json::Value) -> String {
    jsonl(json!({
        "type": "assistant",
        "message": {"role": "assistant", "content": [
            {"type": "tool_use", "id": id, "name": name, "input": input}
        ]},
    }))
}

pub(crate) fn tool_result(id: &str) -> String {
    jsonl(json!({
        "type": "user",
        "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": id, "content": "ok"}
        ]},
    }))
}

pub(crate) fn text_block(text: &str) -> serde_json::Value {
    json!({"type": "text", "text": text})
}

pub(crate) fn usage_json(
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
) -> serde_json::Value {
    json!({
        "input_tokens": input,
        "output_tokens": output,
        "cache_read_input_tokens": cache_read,
        "cache_creation_input_tokens": cache_write,
        "cache_creation": {
            "ephemeral_5m_input_tokens": cache_write,
            "ephemeral_1h_input_tokens": 0
        },
    })
}

pub(crate) fn assistant_reply(
    id: &str,
    model: &str,
    usage: serde_json::Value,
    block: serde_json::Value,
) -> String {
    jsonl(json!({
        "type": "assistant",
        "isSidechain": false,
        "message": {
            "id": id, "model": model, "role": "assistant",
            "content": [block], "usage": usage,
        },
    }))
}

pub(crate) fn api_error_reply(text: &str) -> String {
    jsonl(json!({
        "type": "assistant",
        "isApiErrorMessage": true,
        "message": {
            "role": "assistant", "model": "<synthetic>", "stop_reason": "stop_sequence",
            "content": [{"type": "text", "text": text}],
        },
    }))
}
