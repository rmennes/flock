use std::path::PathBuf;

use serde::Serialize;

/// One live agent session, merged from every signal a provider has about it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Session {
    pub pid: u32,
    pub session_id: String,
    pub name: String,
    pub cwd: PathBuf,
    pub git_branch: Option<String>,
    /// How the agent was launched, as the agent reports it: `cli`, `sdk-ts`, `claude-desktop`, ...
    pub entrypoint: String,
    pub version: Option<String>,
    pub started_at: EpochMillis,
    pub status_updated_at: Option<EpochMillis>,
    pub attention: Attention,
    pub attention_source: AttentionSource,
    /// The agent's own explanation of why it is waiting, verbatim.
    pub waiting_reason: Option<String>,
    pub current_task: Option<String>,
    #[serde(skip_serializing)]
    pub first_prompt: Option<String>,
    #[serde(skip_serializing)]
    pub last_prompt: Option<String>,
    pub location: Location,
    /// Failures while reading this session; the fields they would have filled may be stale
    /// or missing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collect_errors: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct EpochMillis(pub u64);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Attention {
    #[default]
    Working,
    NeedsPermission,
    NeedsAnswer,
    Idle,
    Errored,
    Ended,
}

impl Attention {
    /// Position in the attention-sorted list; lower ranks need the user sooner.
    pub fn sort_rank(self) -> u8 {
        match self {
            Attention::NeedsPermission => 0,
            Attention::NeedsAnswer => 1,
            Attention::Idle => 2,
            Attention::Errored => 3,
            Attention::Working => 4,
            Attention::Ended => 5,
        }
    }

    pub fn is_inbox(self) -> bool {
        matches!(self, Attention::NeedsPermission | Attention::NeedsAnswer)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttentionSource {
    /// The agent wrote its own status.
    Reported,
    /// flock guessed the state from transcript and process heuristics.
    #[default]
    Inferred,
}

/// Where the agent's window lives, so a jump adapter can bring it to the front.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Location {
    Rex {
        block_id: String,
    },
    Cmux {
        workspace_id: String,
    },
    Tmux {
        pane: String,
    },
    #[serde(rename = "jetbrains")]
    JetBrains {
        bundle_id: String,
    },
    #[serde(rename = "iterm")]
    ITerm {
        tty: String,
    },
    App {
        bundle_id: String,
    },
    #[default]
    Unknown,
}

pub fn sort_by_attention(sessions: &mut [Session]) {
    sessions.sort_by_key(|session| session.attention.sort_rank());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session_with(attention: Attention) -> Session {
        Session {
            attention,
            ..Session::default()
        }
    }

    #[test]
    fn sort_by_attention_puts_inbox_first_then_idle_then_working() {
        let mut sessions = vec![
            session_with(Attention::Ended),
            session_with(Attention::Working),
            session_with(Attention::Idle),
            session_with(Attention::Errored),
            session_with(Attention::NeedsAnswer),
            session_with(Attention::NeedsPermission),
        ];

        sort_by_attention(&mut sessions);

        let order: Vec<Attention> = sessions.iter().map(|session| session.attention).collect();
        assert_eq!(
            order,
            vec![
                Attention::NeedsPermission,
                Attention::NeedsAnswer,
                Attention::Idle,
                Attention::Errored,
                Attention::Working,
                Attention::Ended,
            ]
        );
    }

    #[test]
    fn sort_by_attention_keeps_provider_order_within_a_state() {
        let mut sessions = vec![
            Session {
                pid: 1,
                ..session_with(Attention::Working)
            },
            Session {
                pid: 2,
                ..session_with(Attention::Working)
            },
        ];

        sort_by_attention(&mut sessions);

        let pids: Vec<u32> = sessions.iter().map(|session| session.pid).collect();
        assert_eq!(pids, vec![1, 2]);
    }

    #[test]
    fn only_permission_and_answer_states_are_inbox() {
        let inbox: Vec<Attention> = [
            Attention::Working,
            Attention::NeedsPermission,
            Attention::NeedsAnswer,
            Attention::Idle,
            Attention::Errored,
            Attention::Ended,
        ]
        .into_iter()
        .filter(|attention| attention.is_inbox())
        .collect();

        assert_eq!(
            inbox,
            vec![Attention::NeedsPermission, Attention::NeedsAnswer]
        );
    }

    #[test]
    fn json_omits_prompt_text() {
        let session = Session {
            first_prompt: Some("secret first".into()),
            last_prompt: Some("secret last".into()),
            ..Session::default()
        };

        let json = serde_json::to_string(&session).expect("session serializes");

        assert!(!json.contains("prompt"), "prompt leaked into {json}");
    }

    #[test]
    fn location_serializes_with_kind_tag() {
        let location = Location::Rex {
            block_id: "b1".into(),
        };

        let json = serde_json::to_value(&location).expect("location serializes");

        assert_eq!(json, serde_json::json!({"kind": "rex", "block_id": "b1"}));
    }
}
