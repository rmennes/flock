use serde::Serialize;

/// Which coding agent a session belongs to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    #[default]
    Claude,
    OpenCode,
}

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::OpenCode => "OpenCode",
        }
    }

    /// Whether lek can read the session's conversation, and so its tokens, cost, context and
    /// pending request.
    pub fn has_transcript(self) -> bool {
        match self {
            Agent::Claude => true,
            Agent::OpenCode => false,
        }
    }

    pub fn can_be_killed(self) -> bool {
        match self {
            Agent::Claude => true,
            Agent::OpenCode => false,
        }
    }
}
