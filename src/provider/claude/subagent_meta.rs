use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use anyhow::Context;
use serde::Deserialize;

/// A model setting that means "the model of whoever spawned me" rather than a model name.
const INHERITED_MODEL: &str = "inherit";

/// What Claude Code records in `agent-<id>.meta.json` when it starts a subagent, rewritten
/// when the subagent finishes.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SubagentMeta {
    pub agent_type: Option<String>,
    pub description: Option<String>,
    model: Option<String>,
    /// The `Agent` tool call that spawned the subagent; teammates have none.
    pub tool_use_id: Option<String>,
    pub parent_agent_id: Option<String>,
    /// 1 for a subagent the main thread or a teammate spawned, 0 for a teammate.
    #[serde(default)]
    pub spawn_depth: u32,
    /// Written only as `true`, once the subagent has returned its result.
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub stopped_by_user: bool,
}

impl SubagentMeta {
    /// The model the subagent was asked to run, which may be an alias such as `sonnet`.
    pub(super) fn requested_model(&self) -> Option<&str> {
        self.model
            .as_deref()
            .filter(|model| *model != INHERITED_MODEL)
    }
}

/// A meta file that is read again only when it changed on disk.
#[derive(Debug)]
pub(super) struct SubagentMetaFile {
    path: PathBuf,
    read_version: Option<FileVersion>,
    meta: SubagentMeta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileVersion {
    modified: SystemTime,
    length: u64,
}

impl SubagentMetaFile {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            read_version: None,
            meta: SubagentMeta::default(),
        }
    }

    pub(super) fn meta(&self) -> &SubagentMeta {
        &self.meta
    }

    pub(super) fn reload_if_changed(&mut self) -> anyhow::Result<()> {
        let reading_context = || format!("reading {}", self.path.display());
        let metadata = match std::fs::metadata(&self.path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error).with_context(reading_context),
        };
        let version = FileVersion {
            modified: metadata.modified().with_context(reading_context)?,
            length: metadata.len(),
        };
        if self.read_version == Some(version) {
            return Ok(());
        }
        let json = match std::fs::read_to_string(&self.path) {
            Ok(json) => json,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error).with_context(reading_context),
        };
        // A file caught mid-write fails to parse; the next refresh reads the complete file.
        if let Ok(meta) = serde_json::from_str(&json) {
            self.meta = meta;
            self.read_version = Some(version);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_recorded_meta_file_and_ignores_unknown_fields() {
        let json = r#"{"agentType":"web-fetch","isBuiltIn":true,"description":"Read a page",
            "toolUseId":"toolu_01","spawnDepth":1,"requestShape":"foreground",
            "model":"claude-haiku-5-5","modelNotNamed":true,"finished":true}"#;

        let meta: SubagentMeta = serde_json::from_str(json).expect("meta parses");

        assert_eq!(meta.agent_type.as_deref(), Some("web-fetch"));
        assert_eq!(meta.tool_use_id.as_deref(), Some("toolu_01"));
        assert_eq!(meta.requested_model(), Some("claude-haiku-5-5"));
        assert!(meta.finished);
        assert!(!meta.stopped_by_user);
        assert_eq!(meta.parent_agent_id, None);
    }

    #[test]
    fn an_inherited_model_is_no_model_name() {
        let meta: SubagentMeta =
            serde_json::from_str(r#"{"agentType":"Explore","model":"inherit"}"#)
                .expect("meta parses");

        assert_eq!(meta.requested_model(), None);
    }

    #[test]
    fn a_torn_write_keeps_the_previous_meta_until_the_file_is_complete() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("agent-a1.meta.json");
        std::fs::write(&path, r#"{"agentType":"Explore"}"#).expect("write meta");
        let mut file = SubagentMetaFile::new(path.clone());
        file.reload_if_changed().expect("first read");

        std::fs::write(&path, r#"{"agentType":"Explore","fini"#).expect("torn write");
        file.reload_if_changed().expect("torn read");
        assert!(!file.meta().finished);
        assert_eq!(file.meta().agent_type.as_deref(), Some("Explore"));

        std::fs::write(&path, r#"{"agentType":"Explore","finished":true}"#).expect("rewrite");
        file.reload_if_changed().expect("complete read");
        assert!(file.meta().finished);
    }
}
