use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::{
    Attention, AttentionSource, ContextUsage, EpochMillis, Location, Session, TokenUsage,
};

const MINUTE_MILLIS: u64 = 60_000;
const CONTEXT_WINDOW: u64 = 200_000;

/// Six live sessions covering every attention state, with usage, cost, context and
/// conversation text filled in the way the Claude provider reports them. The last one has
/// none of the new fields, like a session whose transcript has no replies yet.
pub fn realistic_sessions() -> Vec<Session> {
    let now = now_millis();
    let minutes_ago = |minutes: u64| Some(EpochMillis(now - minutes * MINUTE_MILLIS));
    vec![
        Session {
            pid: 41001,
            session_id: "0c1d-webapp".into(),
            name: "webapp-d0".into(),
            title: Some("Fix login form validation".into()),
            model: Some("claude-opus-4-5".into()),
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
            first_prompt: Some("The login form accepts empty passwords".into()),
            last_prompt: Some("Also validate the email field and show the error inline".into()),
            last_answer: Some(
                "I added an email validator next to the password check.\n\n\
                 The error now renders under the field instead of in a toast, and the \
                 submit button stays disabled until both fields are valid. I want to run \
                 the test suite to confirm nothing else depends on the old toast."
                    .into(),
            ),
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
            model: Some("claude-sonnet-4-5".into()),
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
            model: Some("claude-opus-4-5".into()),
            tokens: TokenUsage {
                input: 21_000,
                output: 8_400,
                cache_read: 26_000,
                cache_write: 900,
            },
            estimated_cost_usd: None,
            context: Some(context_of(80_000)),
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
            location: Location::Tmux { pane: "%4".into() },
            ..Session::default()
        },
        Session {
            pid: 41302,
            session_id: "c3d4-pipeline".into(),
            name: "data-pipeline".into(),
            title: Some("Backfill partitions".into()),
            model: Some("claude-haiku-4-5".into()),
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
            location: Location::App {
                bundle_id: "com.orca.app".into(),
            },
            ..Session::default()
        },
        Session {
            pid: 41410,
            session_id: "e5f6-infra".into(),
            name: "infra-tf".into(),
            model: Some("claude-sonnet-4-5".into()),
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

fn context_of(used_tokens: u64) -> ContextUsage {
    ContextUsage {
        used_tokens,
        window_tokens: CONTEXT_WINDOW,
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after 1970")
        .as_millis() as u64
}
