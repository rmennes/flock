use std::borrow::Cow;
use std::path::PathBuf;

use serde::{Serialize, Serializer};

const SHELL_TOOL_PREFIX: &str = "Bash ";

/// One live agent session, merged from every signal a provider has about it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Session {
    pub pid: u32,
    /// When the process `pid` started, as `ps -o lstart=` prints it in UTC; tells it apart
    /// from a later process that reuses the PID.
    #[serde(skip_serializing)]
    pub process_start_time: Option<String>,
    pub session_id: String,
    pub name: String,
    /// The agent's own one-line summary of the session; a title the user set wins over a
    /// generated one.
    pub title: Option<String>,
    /// The model of the latest main-thread reply.
    pub model: Option<String>,
    pub tokens: TokenUsage,
    /// What the session's tokens would cost at API list prices; `None` while any model it
    /// used has no known price.
    pub estimated_cost_usd: Option<f64>,
    pub context: Option<ContextUsage>,
    pub compactions: u32,
    pub pr_url: Option<String>,
    /// Total tokens of each recent turn, oldest first, for a sparkline.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_turn_tokens: Vec<u64>,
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
    /// The pending tool call, such as `Edit src/main.rs`. Serialized without the arguments of
    /// a shell command, which may hold secrets.
    #[serde(serialize_with = "serialize_redacted_task")]
    pub current_task: Option<String>,
    #[serde(skip_serializing)]
    pub first_prompt: Option<String>,
    #[serde(skip_serializing)]
    pub last_prompt: Option<String>,
    #[serde(skip_serializing)]
    pub last_answer: Option<String>,
    /// The tail of the main-thread conversation, oldest first.
    #[serde(skip_serializing)]
    pub recent_chat: Vec<ChatEntry>,
    /// Every subagent the session spawned, in spawn order; nested ones follow their parent.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subagents: Vec<Subagent>,
    pub location: Location,
    /// Failures while reading this session; the fields they would have filled may be stale
    /// or missing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collect_errors: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct EpochMillis(pub u64);

/// Cumulative tokens across every reply in the session, subagents included.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl TokenUsage {
    pub fn total(self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

/// How full the model's context window was at the latest reply.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ContextUsage {
    pub used_tokens: u64,
    pub window_tokens: u64,
}

impl ContextUsage {
    pub fn percent(self) -> f64 {
        if self.window_tokens == 0 {
            return 0.0;
        }
        self.used_tokens as f64 * 100.0 / self.window_tokens as f64
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEntry {
    pub role: ChatRole,
    /// For a tool call, the tool name and its first argument, such as `Edit src/main.rs`.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Subagent {
    pub agent_id: String,
    /// The kind of agent, such as `Explore` or a custom agent name.
    pub agent_type: String,
    pub description: Option<String>,
    pub model: Option<String>,
    pub is_running: bool,
    /// The subagent that spawned this one; `None` when the main thread did.
    pub parent_agent_id: Option<String>,
    pub tokens: TokenUsage,
    pub estimated_cost_usd: Option<f64>,
    pub started_at: Option<EpochMillis>,
    pub last_activity_at: Option<EpochMillis>,
}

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
            Attention::Errored => 2,
            Attention::Working => 3,
            Attention::Idle => 4,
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

fn serialize_redacted_task<S: Serializer>(
    task: &Option<String>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    task.as_deref()
        .map(redact_shell_command)
        .serialize(serializer)
}

/// `Bash cargo test` becomes `Bash cargo`. A command that does not start with a plain
/// program, such as `TOKEN=x cargo test`, keeps only the tool name.
fn redact_shell_command(task: &str) -> Cow<'_, str> {
    let Some(command) = task.strip_prefix(SHELL_TOOL_PREFIX) else {
        return Cow::Borrowed(task);
    };
    let program_path = command.split_whitespace().next().unwrap_or_default();
    let program = program_path.rsplit('/').next().unwrap_or_default();
    if !is_plain_program_name(program) {
        return Cow::Borrowed(SHELL_TOOL_PREFIX.trim_end());
    }
    Cow::Owned(format!("{SHELL_TOOL_PREFIX}{program}"))
}

fn is_plain_program_name(program: &str) -> bool {
    !program.is_empty()
        && program
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._+-".contains(character))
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
    fn sort_by_attention_puts_waiting_first_then_working_and_idle_last() {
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
                Attention::Errored,
                Attention::Working,
                Attention::Idle,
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
    fn json_omits_prompt_and_answer_text() {
        let session = Session {
            first_prompt: Some("secret first".into()),
            last_prompt: Some("secret last".into()),
            last_answer: Some("secret answer".into()),
            ..Session::default()
        };

        let json = serde_json::to_string(&session).expect("session serializes");

        assert!(
            !json.contains("secret"),
            "conversation text leaked into {json}"
        );
    }

    #[test]
    fn context_percent_is_zero_without_a_known_window() {
        let context = ContextUsage {
            used_tokens: 500,
            window_tokens: 0,
        };

        assert_eq!(context.percent(), 0.0);
    }

    #[test]
    fn context_percent_relates_used_tokens_to_the_window() {
        let context = ContextUsage {
            used_tokens: 50_000,
            window_tokens: 200_000,
        };

        assert_eq!(context.percent(), 25.0);
    }

    fn serialized_task(current_task: &str) -> serde_json::Value {
        let session = Session {
            current_task: Some(current_task.into()),
            ..Session::default()
        };
        serde_json::to_value(&session).expect("session serializes")["current_task"].clone()
    }

    #[test]
    fn json_keeps_only_the_program_of_a_shell_command() {
        assert_eq!(
            serialized_task("Bash curl -H 'Authorization: Bearer s3cret' x"),
            "Bash curl"
        );
        assert_eq!(serialized_task("Bash /usr/local/bin/gh pr list"), "Bash gh");
    }

    #[test]
    fn json_drops_a_shell_command_that_starts_with_an_assignment() {
        assert_eq!(serialized_task("Bash TOKEN=s3cret cargo test"), "Bash");
    }

    #[test]
    fn json_keeps_other_tool_calls() {
        assert_eq!(serialized_task("Edit src/main.rs"), "Edit src/main.rs");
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
