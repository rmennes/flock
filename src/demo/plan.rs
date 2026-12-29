//! The fictional session whose plan awaits confirmation.

use super::{MINUTE_MILLIS, OPUS, chat, context_of, minutes_ago};
use crate::model::{
    Attention, AttentionSource, ChatRole, EpochMillis, Location, Session, TokenUsage,
};
use crate::pending_request::{PendingRequest, PendingRequests, RequestDetail, RequestOrigin};

const DEMO_PLAN: &str = "\
# Add rate limiting to the public API

## Context

Public endpoints accept unlimited requests per key, so one noisy client can starve the rest. \
Limits belong in the gateway middleware so every handler gets them without changes.

## Steps

- Add a token-bucket limiter keyed by API key in `gateway/limits.go`
- Return 429 with a `Retry-After` header once the bucket is empty
- Read the per-key limit from the existing `plans` table, defaulting to 100 requests per minute
- Cover the limiter with table-driven tests, including bucket refill over time

## Verification

Run `go test ./gateway/...`, then hit the staging endpoint in a loop and confirm the 101st \
request in a minute is rejected.

## Risks

Clients behind a shared key share one bucket. Rollout starts in log-only mode so the real \
traffic shape is visible before anything is rejected.
";

pub(super) fn plan_session(now: u64) -> Session {
    Session {
        process: super::demo_process(41450),
        session_id: "c9d0-gateway".into(),
        name: "gateway-p1".into(),
        title: Some("Add rate limiting to the API".into()),
        model: Some(OPUS.into()),
        tokens: TokenUsage {
            input: 52_000,
            output: 9_000,
            cache_read: 120_000,
            cache_write: 5_000,
        },
        estimated_cost_usd: Some(1.42),
        context: Some(context_of(58_000)),
        recent_turn_tokens: vec![8_000, 14_000, 11_000],
        cwd: "/work/acme/gateway".into(),
        git_branch: Some("feat/rate-limit".into()),
        entrypoint: "cli".into(),
        version: Some("2.1.337".into()),
        started_at: EpochMillis(now - 20 * MINUTE_MILLIS),
        status_updated_at: minutes_ago(now, 1),
        attention: Attention::NeedsPlan,
        attention_source: AttentionSource::Reported,
        waiting_reason: Some("permission prompt".into()),
        current_task: Some("ExitPlanMode".into()),
        pending_requests: PendingRequests::One(PendingRequest {
            tool_use_id: "toolu_demo_plan".into(),
            tool_name: "ExitPlanMode".into(),
            origin: RequestOrigin::MainThread,
            detail: RequestDetail::Plan {
                text: DEMO_PLAN.into(),
            },
            is_truncated: false,
        }),
        first_prompt: Some("Our public endpoints have no rate limiting, plan it".into()),
        last_prompt: Some("Our public endpoints have no rate limiting, plan it".into()),
        recent_chat: chat(&[
            (
                ChatRole::User,
                "Our public endpoints have no rate limiting, plan it",
            ),
            (ChatRole::Tool, "Read gateway/middleware.go"),
            (ChatRole::Tool, "Grep plans"),
            (ChatRole::Tool, "ExitPlanMode"),
        ]),
        location: Location::Tmux { pane: "%7".into() },
        ..Session::default()
    }
}
