use std::path::PathBuf;

use serde::Deserialize;

/// The per-process file Claude Code keeps at `<config root>/sessions/<pid>.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionFile {
    pub pid: u32,
    pub session_id: String,
    pub cwd: PathBuf,
    pub started_at: Option<u64>,
    /// The process start time as `ps -o lstart=` prints it in UTC.
    pub proc_start: Option<String>,
    pub version: Option<String>,
    pub entrypoint: Option<String>,
    pub name: Option<String>,
    pub status: Option<String>,
    pub waiting_for: Option<String>,
    pub status_updated_at: Option<u64>,
}

impl SessionFile {
    pub(super) fn parse(json: &str) -> serde_json::Result<Self> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_full_session_file_and_ignores_unknown_fields() {
        let json = include_str!("../../../tests/fixtures/claude/sessions/waiting_permission.json");

        let session = SessionFile::parse(json).expect("fixture parses");

        assert_eq!(session.pid, 41001);
        assert_eq!(session.entrypoint.as_deref(), Some("cli"));
        assert_eq!(session.status.as_deref(), Some("waiting"));
        assert_eq!(session.waiting_for.as_deref(), Some("permission prompt"));
        assert_eq!(
            session.proc_start.as_deref(),
            Some("Mon Dec  7 14:26:39 2026")
        );
    }

    #[test]
    fn only_pid_session_id_and_cwd_are_required() {
        let session = SessionFile::parse(r#"{"pid":7,"sessionId":"s","cwd":"/tmp"}"#)
            .expect("minimal file parses");

        assert_eq!(session.status, None);
        assert_eq!(session.proc_start, None);
    }

    #[test]
    fn a_file_without_session_id_is_rejected() {
        assert!(SessionFile::parse(r#"{"pid":7,"cwd":"/tmp"}"#).is_err());
    }
}
