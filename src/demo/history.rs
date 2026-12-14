//! Fictional finished sessions for the history screen.

use super::MINUTE_MILLIS;
use crate::history::{EndedSession, Ending, HistoryRow, RowState, TranscriptFile};
use crate::model::EpochMillis;

const HOUR_MILLIS: u64 = 60 * MINUTE_MILLIS;

/// Five ended sessions covering each way a transcript can end, plus one still loading.
pub(crate) fn history_rows() -> Vec<HistoryRow> {
    let now = EpochMillis::now().0;
    vec![
        history_row(
            now,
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
                ..ended_session(now, 2, 48, Ending::Finished)
            }),
        ),
        history_row(
            now,
            "b7c3d915-flock",
            5,
            RowState::Loaded(EndedSession {
                first_prompt: Some("Why does the table flicker when I resize the window?".into()),
                last_answer: Some("The redraw clears the area before the layout settles.".into()),
                directory: Some("/work/rmennes/flock".into()),
                branch: Some("main".into()),
                ..ended_session(now, 5, 12, Ending::Interrupted)
            }),
        ),
        history_row(
            now,
            "91ad44e0-pipeline",
            27,
            RowState::Loaded(EndedSession {
                title: Some("Backfill the events table".into()),
                first_prompt: Some("Backfill events from the last quarter".into()),
                last_answer: Some("Starting the backfill for October.".into()),
                directory: Some("/work/acme/pipeline".into()),
                branch: Some("fix/backfill".into()),
                ..ended_session(now, 27, 95, Ending::Errored)
            }),
        ),
        history_row(
            now,
            "0f2a8b37-docs",
            50,
            RowState::Unreadable("permission denied (os error 13)".into()),
        ),
        history_row(now, "c4d6e1f8-loading", 71, RowState::Loading),
    ]
}

fn ended_session(now: u64, hours_ago: u64, minutes_long: u64, ending: Ending) -> EndedSession {
    EndedSession {
        started_at: Some(EpochMillis(
            now - hours_ago * HOUR_MILLIS - minutes_long * MINUTE_MILLIS,
        )),
        ended_at: Some(EpochMillis(now - hours_ago * HOUR_MILLIS)),
        ending: Some(ending),
        ..EndedSession::default()
    }
}

fn history_row(now: u64, session_id: &str, hours_ago: u64, state: RowState) -> HistoryRow {
    HistoryRow {
        file: TranscriptFile {
            path: format!("/demo/{session_id}.jsonl").into(),
            session_id: session_id.into(),
            modified_at: EpochMillis(now - hours_ago * HOUR_MILLIS),
        },
        state,
    }
}
