use crate::model::{Attention, AttentionSource};

/// What the transcript says the session was last doing, for sessions that do not report
/// their own status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranscriptActivity {
    ToolPending,
    AwaitingReply,
    /// The turn is over, but a background command or async agent has not reported back.
    BackgroundWork,
    Quiet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Assessment {
    pub attention: Attention,
    pub source: AttentionSource,
    pub waiting_reason: Option<String>,
}

/// Reasons Claude Code writes to `waitingFor` while a tool approval dialog is open.
const PERMISSION_REASONS: [&str; 3] = ["permission prompt", "sandbox request", "worker request"];

/// Combines the status Claude Code reports in its session file with the transcript activity.
/// A recognised reported status wins, except that `idle` is overridden while background work
/// is still running: Claude Code reports `idle` as soon as the turn ends and has no field for
/// the tasks it is still waiting on. The transcript is otherwise only a fallback.
pub(super) fn assess_attention(
    status: Option<&str>,
    waiting_for: Option<&str>,
    activity: TranscriptActivity,
) -> Assessment {
    let reported = status.and_then(|status| reported_attention(status, waiting_for));
    if reported == Some(Attention::Idle) && activity == TranscriptActivity::BackgroundWork {
        return Assessment {
            attention: Attention::Background,
            source: AttentionSource::Inferred,
            waiting_reason: None,
        };
    }
    match reported {
        Some(attention) => Assessment {
            attention,
            source: AttentionSource::Reported,
            waiting_reason: waiting_for
                .filter(|_| attention.is_inbox())
                .map(str::to_owned),
        },
        None => Assessment {
            attention: inferred_attention(activity),
            source: AttentionSource::Inferred,
            waiting_reason: None,
        },
    }
}

fn reported_attention(status: &str, waiting_for: Option<&str>) -> Option<Attention> {
    match status {
        "busy" => Some(Attention::Working),
        "idle" => Some(Attention::Idle),
        "waiting" if waiting_for.is_some_and(|reason| PERMISSION_REASONS.contains(&reason)) => {
            Some(Attention::NeedsPermission)
        }
        "waiting" => Some(Attention::NeedsAnswer),
        _ => None,
    }
}

fn inferred_attention(activity: TranscriptActivity) -> Attention {
    match activity {
        TranscriptActivity::ToolPending | TranscriptActivity::AwaitingReply => Attention::Working,
        TranscriptActivity::BackgroundWork => Attention::Background,
        TranscriptActivity::Quiet => Attention::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TranscriptActivity::{AwaitingReply, BackgroundWork, Quiet, ToolPending};

    #[test]
    fn maps_every_known_status_and_reason() {
        let cases = [
            (Some("busy"), None, Quiet, Attention::Working),
            (Some("idle"), None, ToolPending, Attention::Idle),
            (
                Some("waiting"),
                Some("permission prompt"),
                Quiet,
                Attention::NeedsPermission,
            ),
            (
                Some("waiting"),
                Some("sandbox request"),
                Quiet,
                Attention::NeedsPermission,
            ),
            (
                Some("waiting"),
                Some("worker request"),
                Quiet,
                Attention::NeedsPermission,
            ),
            (
                Some("waiting"),
                Some("input needed"),
                Quiet,
                Attention::NeedsAnswer,
            ),
            (
                Some("waiting"),
                Some("dialog open"),
                Quiet,
                Attention::NeedsAnswer,
            ),
            (
                Some("waiting"),
                Some("goal proposal"),
                Quiet,
                Attention::NeedsAnswer,
            ),
            (
                Some("waiting"),
                Some("a reason from a future version"),
                Quiet,
                Attention::NeedsAnswer,
            ),
            (Some("waiting"), None, Quiet, Attention::NeedsAnswer),
        ];

        for (status, waiting_for, activity, expected) in cases {
            let assessment = assess_attention(status, waiting_for, activity);

            assert_eq!(
                (assessment.attention, assessment.source),
                (expected, AttentionSource::Reported),
                "status {status:?}, waiting for {waiting_for:?}"
            );
        }
    }

    #[test]
    fn infers_from_the_transcript_when_status_is_missing_or_unrecognised() {
        let cases = [
            (None, ToolPending, Attention::Working),
            (None, AwaitingReply, Attention::Working),
            (None, BackgroundWork, Attention::Background),
            (None, Quiet, Attention::Idle),
            (Some("compacting"), Quiet, Attention::Idle),
        ];

        for (status, activity, expected) in cases {
            let assessment = assess_attention(status, None, activity);

            assert_eq!(
                (assessment.attention, assessment.source),
                (expected, AttentionSource::Inferred),
                "status {status:?}, activity {activity:?}"
            );
        }
    }

    #[test]
    fn reported_idle_is_background_while_background_work_runs() {
        let assessment = assess_attention(Some("idle"), None, BackgroundWork);

        assert_eq!(
            (assessment.attention, assessment.source),
            (Attention::Background, AttentionSource::Inferred)
        );
    }

    #[test]
    fn a_prompt_waiting_on_the_user_outranks_background_work() {
        let assessment = assess_attention(Some("waiting"), Some("input needed"), BackgroundWork);

        assert_eq!(assessment.attention, Attention::NeedsAnswer);
    }

    #[test]
    fn waiting_reason_is_kept_verbatim_while_waiting() {
        let assessment = assess_attention(Some("waiting"), Some("dialog open"), Quiet);

        assert_eq!(assessment.waiting_reason.as_deref(), Some("dialog open"));
    }

    #[test]
    fn stale_waiting_reason_is_dropped_once_busy_again() {
        let assessment = assess_attention(Some("busy"), Some("permission prompt"), Quiet);

        assert_eq!(assessment.waiting_reason, None);
    }
}
