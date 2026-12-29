use std::borrow::Cow;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Serialize, Serializer};

use crate::pending_request::PendingRequests;

mod chat;

pub(crate) use chat::{ChatEntry, ChatLog, ChatRole};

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
    /// The name the user gave the session in flock; wins over `title` and `name` on screen.
    pub nickname: Option<String>,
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
    /// What the session waits on; never serialized, since it holds commands and paths.
    #[serde(skip)]
    pub pending_requests: PendingRequests,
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
    /// The first prompt and the tail of the main-thread conversation.
    #[serde(skip_serializing)]
    pub recent_chat: ChatLog,
    /// The transcript the chat was read from, for loading the whole conversation on demand.
    #[serde(skip_serializing)]
    pub transcript_path: Option<PathBuf>,
    /// Every subagent the session spawned, in spawn order; nested ones follow their parent.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subagents: Vec<Subagent>,
    pub location: Location,
    /// Failures and caveats while reading this session (such as an unknown price); the
    /// fields affected may be stale or missing.
    // The JSON key predates the rename and stays for existing consumers.
    #[serde(rename = "collect_errors", skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct EpochMillis(pub u64);

impl EpochMillis {
    pub fn now() -> Self {
        // A clock set before 1970 reads as the epoch rather than crashing the dashboard.
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self(since_epoch.as_millis() as u64)
    }
}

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

    pub fn map_fields(self, transform: impl Fn(u64) -> u64) -> Self {
        Self {
            input: transform(self.input),
            output: transform(self.output),
            cache_read: transform(self.cache_read),
            cache_write: transform(self.cache_write),
        }
    }

    pub fn saturating_sub(self, other: Self) -> Self {
        Self {
            input: self.input.saturating_sub(other.input),
            output: self.output.saturating_sub(other.output),
            cache_read: self.cache_read.saturating_sub(other.cache_read),
            cache_write: self.cache_write.saturating_sub(other.cache_write),
        }
    }
}

impl std::ops::Add for TokenUsage {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            input: self.input + other.input,
            output: self.output + other.output,
            cache_read: self.cache_read + other.cache_read,
            cache_write: self.cache_write + other.cache_write,
        }
    }
}

/// How full the model's context window was at the latest reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ContextUsage {
    pub used_tokens: u64,
    pub window_tokens: u64,
    pub auto_compact_window: AutoCompactWindow,
}

impl ContextUsage {
    pub fn percent(self) -> f64 {
        share_percent(self.used_tokens, self.window_tokens)
    }

    /// How close the session is to compacting, capped at 100% like Claude Code's status line.
    pub fn auto_compact_percent(self) -> f64 {
        share_percent(self.used_tokens, self.auto_compact_window.tokens).min(100.0)
    }
}

fn share_percent(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        return 0.0;
    }
    part as f64 * 100.0 / whole as f64
}

/// The prompt size at which the agent compacts its conversation; never above the full window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AutoCompactWindow {
    pub tokens: u64,
    pub source: AutoCompactWindowSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoCompactWindowSource {
    /// The user set it in the environment or a settings file.
    Configured,
    /// The agent compacts near the end of the model's full window.
    FullWindow,
    /// The agent's built-in default, which its server may override out of flock's sight.
    EstimatedDefault,
}

impl AutoCompactWindowSource {
    pub fn is_estimate(self) -> bool {
        self == AutoCompactWindowSource::EstimatedDefault
    }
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
    /// The prompt the parent gave it, then its latest replies and tool calls; older ones in between are dropped.
    #[serde(skip_serializing)]
    pub recent_chat: ChatLog,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Attention {
    #[default]
    Working,
    NeedsPermission,
    /// Plan mode finished a plan and waits for the user to confirm it.
    NeedsPlan,
    NeedsAnswer,
    /// Idle since a turn finished that the user has not looked at; never reported by a
    /// provider, only derived when unread tracking is on.
    Unread,
    /// The turn is over but a background command or async agent is still running, so the
    /// session will start working again by itself.
    Background,
    Idle,
    Errored,
}

impl Attention {
    /// Position in the attention-sorted list; lower ranks need the user sooner.
    pub fn sort_rank(self) -> u8 {
        match self {
            Attention::NeedsPermission => 0,
            Attention::NeedsPlan => 1,
            Attention::NeedsAnswer => 2,
            Attention::Errored => 3,
            Attention::Unread => 4,
            Attention::Working => 5,
            Attention::Background => 6,
            Attention::Idle => 7,
        }
    }

    pub fn is_inbox(self) -> bool {
        matches!(
            self,
            Attention::NeedsPermission | Attention::NeedsPlan | Attention::NeedsAnswer
        )
    }

    pub fn needs_you(self) -> bool {
        self.is_inbox() || matches!(self, Attention::Unread | Attention::Errored)
    }
}

impl Session {
    pub fn display_name(&self) -> &str {
        self.nickname
            .as_deref()
            .or(self.title.as_deref())
            .unwrap_or(&self.name)
    }

    /// A session that has not recorded any tokens yet has no usage to show, rather than zero.
    pub fn known_total_tokens(&self) -> Option<u64> {
        Some(self.tokens.total()).filter(|&total| total > 0)
    }

    /// A guess: the agent's last words end in a question to the user.
    pub fn ends_with_question(&self) -> bool {
        self.last_answer.as_deref().is_some_and(ends_with_question)
    }
}

fn ends_with_question(text: &str) -> bool {
    let Some(last_line) = text.lines().rev().find(|line| !line.trim().is_empty()) else {
        return false;
    };
    last_line
        .trim_end_matches(|character: char| {
            character.is_whitespace() || matches!(character, '*' | '_' | '`')
        })
        .ends_with('?')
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
    Zellij {
        session: String,
        pane_id: String,
        /// The app the session was first started from, on macOS.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host_bundle_id: Option<String>,
    },
    #[serde(rename = "jetbrains")]
    JetBrains {
        bundle_id: String,
    },
    #[serde(rename = "vscode")]
    VsCode {
        bundle_id: String,
    },
    #[serde(rename = "iterm")]
    ITerm {
        tty: String,
    },
    Ghostty {
        tty: String,
    },
    Kitty {
        window_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        listen_on: Option<String>,
    },
    App {
        bundle_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    #[default]
    Unknown,
}

impl Location {
    /// Whether a prompt answer can be sent as a key press to the agent's window.
    pub(crate) fn supports_prompt_keys(&self) -> bool {
        match self {
            Location::Rex { .. } | Location::Cmux { .. } | Location::Tmux { .. } => true,
            Location::Zellij { .. }
            | Location::JetBrains { .. }
            | Location::VsCode { .. }
            | Location::ITerm { .. }
            | Location::Ghostty { .. }
            | Location::Kitty { .. }
            | Location::App { .. }
            | Location::Unknown => false,
        }
    }
}

pub(crate) fn sort_by_attention(sessions: &mut [Session]) {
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
            session_with(Attention::Working),
            session_with(Attention::Idle),
            session_with(Attention::Errored),
            session_with(Attention::NeedsAnswer),
            session_with(Attention::NeedsPlan),
            session_with(Attention::NeedsPermission),
        ];

        sort_by_attention(&mut sessions);

        let order: Vec<Attention> = sessions.iter().map(|session| session.attention).collect();
        assert_eq!(
            order,
            vec![
                Attention::NeedsPermission,
                Attention::NeedsPlan,
                Attention::NeedsAnswer,
                Attention::Errored,
                Attention::Working,
                Attention::Idle,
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
    fn only_permission_plan_and_answer_states_are_inbox() {
        let inbox: Vec<Attention> = [
            Attention::Working,
            Attention::NeedsPermission,
            Attention::NeedsPlan,
            Attention::NeedsAnswer,
            Attention::Unread,
            Attention::Idle,
            Attention::Errored,
        ]
        .into_iter()
        .filter(|attention| attention.is_inbox())
        .collect();

        assert_eq!(
            inbox,
            vec![
                Attention::NeedsPermission,
                Attention::NeedsPlan,
                Attention::NeedsAnswer
            ]
        );
    }

    #[test]
    fn errored_sessions_need_the_user_without_being_in_the_inbox() {
        let needing_you: Vec<Attention> = [
            Attention::Working,
            Attention::NeedsPermission,
            Attention::NeedsPlan,
            Attention::NeedsAnswer,
            Attention::Unread,
            Attention::Background,
            Attention::Idle,
            Attention::Errored,
        ]
        .into_iter()
        .filter(|attention| attention.needs_you())
        .collect();

        assert_eq!(
            needing_you,
            vec![
                Attention::NeedsPermission,
                Attention::NeedsPlan,
                Attention::NeedsAnswer,
                Attention::Unread,
                Attention::Errored,
            ]
        );
    }

    #[test]
    fn json_names_the_errored_state_error() {
        let json = serde_json::to_string(&Attention::Errored).expect("attention serializes");

        assert_eq!(json, "\"errored\"");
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

    fn context_with(used_tokens: u64, window_tokens: u64, compact_tokens: u64) -> ContextUsage {
        ContextUsage {
            used_tokens,
            window_tokens,
            auto_compact_window: AutoCompactWindow {
                tokens: compact_tokens,
                source: AutoCompactWindowSource::Configured,
            },
        }
    }

    #[test]
    fn context_percents_are_zero_without_a_known_window() {
        let context = context_with(500, 0, 0);

        assert_eq!(context.percent(), 0.0);
        assert_eq!(context.auto_compact_percent(), 0.0);
    }

    #[test]
    fn context_percent_relates_used_tokens_to_the_window() {
        let context = context_with(50_000, 200_000, 200_000);

        assert_eq!(context.percent(), 25.0);
    }

    #[test]
    fn auto_compact_percent_relates_used_tokens_to_the_compact_window() {
        let context = context_with(100_000, 1_000_000, 400_000);

        assert_eq!(context.auto_compact_percent(), 25.0);
        assert_eq!(context.percent(), 10.0);
    }

    #[test]
    fn auto_compact_percent_stops_at_100() {
        let context = context_with(500_000, 1_000_000, 400_000);

        assert_eq!(context.auto_compact_percent(), 100.0);
    }

    #[test]
    fn json_names_the_auto_compact_window_source() {
        let context = ContextUsage {
            auto_compact_window: AutoCompactWindow {
                tokens: 400_000,
                source: AutoCompactWindowSource::EstimatedDefault,
            },
            ..context_with(1, 1_000_000, 0)
        };

        let json = serde_json::to_value(context).expect("context serializes");

        assert_eq!(
            json["auto_compact_window"],
            serde_json::json!({"tokens": 400_000, "source": "estimated_default"})
        );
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

    #[test]
    fn unread_and_inbox_states_need_the_user() {
        assert!(Attention::Unread.needs_you());
        assert!(Attention::NeedsAnswer.needs_you());
        assert!(!Attention::Idle.needs_you());
        assert!(!Attention::Working.needs_you());
    }

    #[test]
    fn a_last_line_ending_in_a_question_mark_is_a_question() {
        assert!(ends_with_question("Done.\nShall I proceed?"));
    }

    #[test]
    fn a_statement_is_not_a_question() {
        assert!(!ends_with_question("All tests pass."));
    }

    #[test]
    fn a_question_earlier_in_the_answer_does_not_count() {
        assert!(!ends_with_question("Why did it fail?\nThe disk was full."));
    }

    #[test]
    fn trailing_blank_lines_and_spaces_are_ignored() {
        assert!(ends_with_question("Shall I proceed?  \n\n \n"));
    }

    #[test]
    fn markdown_emphasis_and_code_after_the_question_mark_are_ignored() {
        for text in [
            "**Shall I proceed?**",
            "_Shall I proceed?_",
            "Use `foo`? `",
            "Ok? *_`",
        ] {
            assert!(ends_with_question(text), "{text}");
        }
    }

    #[test]
    fn a_question_mark_inside_code_followed_by_text_is_not_a_question() {
        assert!(!ends_with_question("Run `a?` now."));
    }

    #[test]
    fn empty_and_blank_answers_are_not_questions() {
        assert!(!ends_with_question(""));
        assert!(!ends_with_question("  \n\t\n"));
    }

    #[test]
    fn a_closing_code_fence_after_a_question_is_not_a_question() {
        assert!(!ends_with_question("Is this right?\n```"));
    }

    #[test]
    fn a_session_without_an_answer_asks_no_question() {
        assert!(!Session::default().ends_with_question());
    }
}
