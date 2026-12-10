//! Fictional sessions, for tests and for running flock without live agents.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::cost_ledger::{CostLedger, Day};
use crate::history::{EndedSession, Ending, HistoryRow, RowState, TranscriptFile};
use crate::marks::{self, MarksStore};
use crate::model::{
    Attention, AttentionSource, AutoCompactWindow, AutoCompactWindowSource, ChatEntry, ChatRole,
    ContextUsage, EpochMillis, Location, Session, Subagent, TokenUsage,
};
use crate::pending_request::{PendingRequest, PendingRequests, RequestDetail, RequestOrigin};

const MINUTE_MILLIS: u64 = 60_000;
const CONTEXT_WINDOW: u64 = 200_000;
const EXTENDED_CONTEXT_WINDOW: u64 = 1_000_000;
const DEFAULT_AUTO_COMPACT_WINDOW: u64 = 400_000;
const OPUS: &str = "claude-opus-4-5";
const SONNET: &str = "claude-sonnet-4-5";
const HAIKU: &str = "claude-haiku-4-5";

/// Six live sessions covering every attention state, with usage, cost, context, chat and
/// subagents filled in the way the Claude provider reports them. The webapp session has 27
/// subagents with 2 running, the flock session a nested tree, and the pipeline session only
/// finished ones. The last session has none of the new fields, like a session whose
/// transcript has no replies yet.
pub fn realistic_sessions() -> Vec<Session> {
    let now = now_millis();
    let minutes_ago = |minutes: u64| Some(EpochMillis(now - minutes * MINUTE_MILLIS));
    vec![
        Session {
            pid: 41001,
            session_id: "0c1d-webapp".into(),
            name: "webapp-d0".into(),
            title: Some("Fix login form validation".into()),
            model: Some(OPUS.into()),
            tokens: TokenUsage {
                input: 402_000,
                output: 89_000,
                cache_read: 710_000,
                cache_write: 12_000,
            },
            estimated_cost_usd: Some(12.34),
            context: Some(context_of(164_000)),
            compactions: 2,
            pr_url: Some("https://github.com/acme/webapp/pull/482".into()),
            recent_turn_tokens: vec![12_000, 18_000, 9_000, 31_000, 24_000, 40_000, 28_000],
            cwd: "/work/acme/webapp".into(),
            git_branch: Some("fix/login".into()),
            entrypoint: "cli".into(),
            version: Some("2.1.337".into()),
            started_at: EpochMillis(now - 95 * MINUTE_MILLIS),
            status_updated_at: minutes_ago(2),
            attention: Attention::NeedsPermission,
            attention_source: AttentionSource::Reported,
            waiting_reason: Some("permission prompt".into()),
            current_task: Some("Bash npm test".into()),
            pending_requests: PendingRequests::One(PendingRequest {
                tool_use_id: "toolu_demo_npm_test".into(),
                tool_name: "Bash".into(),
                origin: RequestOrigin::MainThread,
                detail: RequestDetail::Command {
                    text: "npm test -- --coverage src/components/LoginForm".into(),
                    cwd: Some("/work/acme/webapp".into()),
                },
                is_truncated: false,
            }),
            first_prompt: Some("The login form accepts empty passwords".into()),
            last_prompt: Some("Also validate the email field and show the error inline".into()),
            last_answer: Some(
                "I added an email validator next to the password check.\n\n\
                 The error now renders under the field instead of in a toast, and the \
                 submit button stays disabled until both fields are valid. I want to run \
                 the test suite to confirm nothing else depends on the old toast."
                    .into(),
            ),
            recent_chat: chat(&[
                (ChatRole::User, "The login form accepts empty passwords"),
                (
                    ChatRole::Assistant,
                    "I'll look at the form validation first.",
                ),
                (ChatRole::Tool, "Read src/components/LoginForm.tsx"),
                (ChatRole::Tool, "Grep validatePassword"),
                (
                    ChatRole::Assistant,
                    "The password check only runs on blur, so submitting skips it. I'll move \
                     it into the submit handler and keep the blur check for early feedback.",
                ),
                (ChatRole::Tool, "Edit src/components/LoginForm.tsx"),
                (
                    ChatRole::User,
                    "Also validate the email field and show the error inline",
                ),
                (
                    ChatRole::Assistant,
                    "I added an email validator next to the password check.\n\n\
                     The error now renders under the field instead of in a toast.",
                ),
                (ChatRole::Tool, "Bash npm test"),
            ]),
            subagents: webapp_subagents(now),
            location: Location::Rex {
                block_id: "block:01a2".into(),
            },
            ..Session::default()
        },
        Session {
            pid: 41077,
            session_id: "7f2e-connector".into(),
            name: "connector-w3".into(),
            title: Some("Snowflake connector retries".into()),
            model: Some(SONNET.into()),
            tokens: TokenUsage {
                input: 95_000,
                output: 41_000,
                cache_read: 198_000,
                cache_write: 6_000,
            },
            estimated_cost_usd: Some(3.1),
            context: Some(context_of(186_000)),
            compactions: 0,
            recent_turn_tokens: vec![4_000, 6_500, 3_200, 9_900],
            cwd: "/work/acme/connector".into(),
            git_branch: Some("feat/retry-429".into()),
            entrypoint: "cli".into(),
            version: Some("2.1.337".into()),
            status_updated_at: minutes_ago(14),
            attention: Attention::NeedsAnswer,
            attention_source: AttentionSource::Reported,
            waiting_reason: Some("input needed".into()),
            last_prompt: Some("Retry only on 429, not on other 4xx".into()),
            last_answer: Some("Should the retry budget be per request or per sync run?".into()),
            recent_chat: chat(&[
                (ChatRole::User, "Retry only on 429, not on other 4xx"),
                (
                    ChatRole::Assistant,
                    "Should the retry budget be per request or per sync run?",
                ),
            ]),
            location: Location::JetBrains {
                bundle_id: "com.jetbrains.goland".into(),
            },
            ..Session::default()
        },
        Session {
            pid: 41230,
            session_id: "a91b-flock".into(),
            name: "flock-ui".into(),
            title: Some("Dashboard layout".into()),
            model: Some("claude-opus-5-5".into()),
            tokens: TokenUsage {
                input: 21_000,
                output: 8_400,
                cache_read: 26_000,
                cache_write: 900,
            },
            estimated_cost_usd: None,
            context: Some(extended_context_of(160_000)),
            recent_turn_tokens: vec![2_000, 5_000],
            cwd: "/work/rmennes/flock".into(),
            git_branch: Some("flock-v1".into()),
            entrypoint: "cli".into(),
            version: Some("2.1.340".into()),
            status_updated_at: minutes_ago(1),
            attention: Attention::Working,
            attention_source: AttentionSource::Reported,
            current_task: Some("Edit src/ui/mod.rs".into()),
            last_prompt: Some("Build the abtop-style dashboard".into()),
            subagents: flock_subagents(now),
            location: Location::Tmux { pane: "%4".into() },
            ..Session::default()
        },
        Session {
            pid: 41302,
            session_id: "c3d4-pipeline".into(),
            name: "data-pipeline".into(),
            title: Some("Backfill partitions".into()),
            model: Some(HAIKU.into()),
            tokens: TokenUsage {
                input: 3_100_000,
                output: 220_000,
                cache_read: 9_400_000,
                cache_write: 150_000,
            },
            estimated_cost_usd: Some(0.42),
            context: Some(context_of(24_000)),
            compactions: 7,
            cwd: "/work/acme/pipeline".into(),
            git_branch: Some("main".into()),
            entrypoint: "sdk-ts".into(),
            version: Some("2.1.330".into()),
            status_updated_at: minutes_ago(45),
            attention: Attention::Idle,
            attention_source: AttentionSource::Inferred,
            last_prompt: Some("Backfill March".into()),
            last_answer: Some("Backfilled 31 partitions; 0 failures.".into()),
            subagents: (1..=4)
                .map(|month| Subagent {
                    agent_id: format!("backfill-{month}"),
                    agent_type: "general-purpose".into(),
                    description: Some(format!("Backfill partition batch {month}")),
                    model: Some(HAIKU.into()),
                    tokens: tokens_of(30_000),
                    estimated_cost_usd: Some(0.03),
                    last_activity_at: Some(EpochMillis(now - (60 - month) * MINUTE_MILLIS)),
                    ..Subagent::default()
                })
                .collect(),
            location: Location::App {
                bundle_id: "com.example.agent-host".into(),
                name: Some("Agent Host".into()),
            },
            ..Session::default()
        },
        Session {
            pid: 41410,
            session_id: "e5f6-infra".into(),
            name: "infra-tf".into(),
            model: Some(SONNET.into()),
            tokens: TokenUsage {
                input: 12_000,
                output: 2_000,
                cache_read: 0,
                cache_write: 4_000,
            },
            estimated_cost_usd: Some(0.09),
            context: Some(context_of(16_000)),
            cwd: "/work/acme/infra".into(),
            git_branch: Some("chore/tf-1.9".into()),
            entrypoint: "cli".into(),
            version: Some("2.1.337".into()),
            status_updated_at: minutes_ago(180),
            attention: Attention::Errored,
            attention_source: AttentionSource::Reported,
            location: Location::ITerm {
                tty: "/dev/ttys004".into(),
            },
            ..Session::default()
        },
        Session {
            pid: 41500,
            session_id: "f7a8-fresh".into(),
            name: "scratch".into(),
            cwd: "/tmp/scratch".into(),
            entrypoint: "cli".into(),
            attention: Attention::Working,
            attention_source: AttentionSource::Inferred,
            ..Session::default()
        },
    ]
}

/// 25 finished helpers, one a minute, and two still running. Explorers run on haiku and
/// the reviewer on the session's own model.
/// Twelve days of observed cost, so the header shows the figure and when tracking began.
pub fn observed_cost_ledger() -> CostLedger {
    let today = Day::today();
    let daily_costs: Vec<(Day, f64)> = (0..12)
        .map(|days_ago| {
            (
                today.days_before(days_ago),
                28.0 + 11.5 * (days_ago % 4) as f64,
            )
        })
        .collect();
    CostLedger::in_memory(today.days_before(11), &daily_costs)
}

/// The connector session pinned, and the infra session nicknamed.
pub fn marks_store() -> MarksStore {
    MarksStore::in_memory(
        &[marks::session_key("7f2e-connector")],
        &[("e5f6-infra", "terraform cleanup")],
    )
}

/// Five ended sessions covering each way a transcript can end, plus one still loading.
pub fn history_rows() -> Vec<HistoryRow> {
    const HOUR_MILLIS: u64 = 60 * MINUTE_MILLIS;
    let now = now_millis();
    let ended_session = |hours_ago: u64, minutes_long: u64, ending: Ending| EndedSession {
        started_at: Some(EpochMillis(
            now - hours_ago * HOUR_MILLIS - minutes_long * MINUTE_MILLIS,
        )),
        ended_at: Some(EpochMillis(now - hours_ago * HOUR_MILLIS)),
        ending: Some(ending),
        ..EndedSession::default()
    };
    let row = |session_id: &str, hours_ago: u64, state: RowState| HistoryRow {
        file: TranscriptFile {
            path: format!("/demo/{session_id}.jsonl").into(),
            session_id: session_id.into(),
            modified_at: EpochMillis(now - hours_ago * HOUR_MILLIS),
        },
        state,
    };
    vec![
        row(
            "5e1f0a62-webapp",
            2,
            RowState::Loaded(EndedSession {
                title: Some("Add rate limiting to the API".into()),
                first_prompt: Some("Our public endpoints have no rate limiting, add it".into()),
                last_answer: Some(
                    "Rate limiting is in place: 100 requests per minute per API key, with a \
                     429 and a Retry-After header beyond that."
                        .into(),
                ),
                directory: Some("/work/acme/webapp".into()),
                branch: Some("feat/rate-limit".into()),
                pr_url: Some("https://github.com/acme/webapp/pull/491".into()),
                ..ended_session(2, 48, Ending::Finished)
            }),
        ),
        row(
            "b7c3d915-flock",
            5,
            RowState::Loaded(EndedSession {
                first_prompt: Some("Why does the table flicker when I resize the window?".into()),
                last_answer: Some("The redraw clears the area before the layout settles.".into()),
                directory: Some("/work/rmennes/flock".into()),
                branch: Some("main".into()),
                ..ended_session(5, 12, Ending::Interrupted)
            }),
        ),
        row(
            "91ad44e0-pipeline",
            27,
            RowState::Loaded(EndedSession {
                title: Some("Backfill the events table".into()),
                first_prompt: Some("Backfill events from the last quarter".into()),
                last_answer: Some("Starting the backfill for October.".into()),
                directory: Some("/work/acme/pipeline".into()),
                branch: Some("fix/backfill".into()),
                ..ended_session(27, 95, Ending::Errored)
            }),
        ),
        row(
            "0f2a8b37-docs",
            50,
            RowState::Unreadable("permission denied (os error 13)".into()),
        ),
        row("c4d6e1f8-loading", 71, RowState::Loading),
    ]
}

fn webapp_subagents(now: u64) -> Vec<Subagent> {
    const FINISHED_TASKS: [(&str, &str, &str); 5] = [
        ("Explore", "Find where forms validate input", HAIKU),
        (
            "general-purpose",
            "Check the password rules against the API",
            SONNET,
        ),
        ("Explore", "List components that show toasts", HAIKU),
        ("code-reviewer", "Review the validator change", OPUS),
        (
            "general-purpose",
            "Draft test cases for empty fields",
            SONNET,
        ),
    ];
    let mut subagents: Vec<Subagent> = (0..25_u64)
        .map(|index| {
            let (agent_type, description, model) =
                FINISHED_TASKS[index as usize % FINISHED_TASKS.len()];
            Subagent {
                agent_id: format!("webapp-done-{index}"),
                agent_type: agent_type.into(),
                description: Some(format!("{description} ({})", index + 1)),
                model: Some(model.into()),
                tokens: tokens_of(10_000 + index * 1_000),
                estimated_cost_usd: Some(0.05),
                started_at: Some(EpochMillis(now - (90 - index) * MINUTE_MILLIS)),
                last_activity_at: Some(EpochMillis(now - (60 - index) * MINUTE_MILLIS)),
                ..Subagent::default()
            }
        })
        .collect();
    subagents.extend([
        Subagent {
            agent_id: "webapp-live-1".into(),
            agent_type: "Explore".into(),
            description: Some("Find every form that posts credentials".into()),
            model: Some(HAIKU.into()),
            is_running: true,
            tokens: tokens_of(42_000),
            estimated_cost_usd: Some(0.04),
            started_at: Some(EpochMillis(now - 3 * MINUTE_MILLIS)),
            last_activity_at: Some(EpochMillis(now - MINUTE_MILLIS)),
            ..Subagent::default()
        },
        Subagent {
            agent_id: "webapp-live-2".into(),
            agent_type: "test-runner".into(),
            description: Some("Run the auth test suite and report failures".into()),
            model: Some(SONNET.into()),
            is_running: true,
            tokens: tokens_of(8_000),
            estimated_cost_usd: Some(0.02),
            started_at: Some(EpochMillis(now - 2 * MINUTE_MILLIS)),
            last_activity_at: Some(EpochMillis(now - MINUTE_MILLIS)),
            ..Subagent::default()
        },
    ]);
    subagents
}

/// A planner that spawned two explorers, one still running, next to a running reviewer.
fn flock_subagents(now: u64) -> Vec<Subagent> {
    let minutes_ago = |minutes: u64| Some(EpochMillis(now - minutes * MINUTE_MILLIS));
    vec![
        Subagent {
            agent_id: "flock-plan".into(),
            agent_type: "Plan".into(),
            description: Some("Design the subagent tree view".into()),
            model: Some(OPUS.into()),
            tokens: tokens_of(64_000),
            estimated_cost_usd: Some(1.2),
            started_at: minutes_ago(20),
            last_activity_at: minutes_ago(12),
            ..Subagent::default()
        },
        Subagent {
            agent_id: "flock-read-abtop".into(),
            agent_type: "Explore".into(),
            description: Some("Read abtop's tree rendering".into()),
            model: Some(HAIKU.into()),
            is_running: true,
            parent_agent_id: Some("flock-plan".into()),
            tokens: tokens_of(18_000),
            estimated_cost_usd: Some(0.02),
            started_at: minutes_ago(15),
            last_activity_at: minutes_ago(1),
        },
        Subagent {
            agent_id: "flock-widths".into(),
            agent_type: "Explore".into(),
            description: Some("Map ratatui table column widths".into()),
            model: Some(HAIKU.into()),
            parent_agent_id: Some("flock-plan".into()),
            tokens: tokens_of(9_500),
            estimated_cost_usd: Some(0.01),
            started_at: minutes_ago(14),
            last_activity_at: minutes_ago(13),
            ..Subagent::default()
        },
        Subagent {
            agent_id: "flock-review".into(),
            agent_type: "code-reviewer".into(),
            description: Some("Review session_table.rs".into()),
            model: Some(SONNET.into()),
            is_running: true,
            tokens: tokens_of(21_000),
            estimated_cost_usd: Some(0.11),
            started_at: minutes_ago(4),
            last_activity_at: minutes_ago(1),
            ..Subagent::default()
        },
    ]
}

pub fn chat(entries: &[(ChatRole, &str)]) -> Vec<ChatEntry> {
    entries
        .iter()
        .map(|&(role, text)| ChatEntry {
            role,
            text: text.into(),
        })
        .collect()
}

fn tokens_of(total: u64) -> TokenUsage {
    TokenUsage {
        input: total / 4,
        output: total / 4,
        cache_read: total / 2,
        cache_write: 0,
    }
}

fn context_of(used_tokens: u64) -> ContextUsage {
    ContextUsage {
        used_tokens,
        window_tokens: CONTEXT_WINDOW,
        auto_compact_window: AutoCompactWindow {
            tokens: CONTEXT_WINDOW,
            source: AutoCompactWindowSource::FullWindow,
        },
    }
}

fn extended_context_of(used_tokens: u64) -> ContextUsage {
    ContextUsage {
        used_tokens,
        window_tokens: EXTENDED_CONTEXT_WINDOW,
        auto_compact_window: AutoCompactWindow {
            tokens: DEFAULT_AUTO_COMPACT_WINDOW,
            source: AutoCompactWindowSource::EstimatedDefault,
        },
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after 1970")
        .as_millis() as u64
}
