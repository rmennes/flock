use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::model::Session;

pub const TOKEN_RATE_HISTORY_LEN: usize = 240;
/// File-watch refreshes arrive milliseconds apart; sampling them all would make the graph
/// spike on every burst.
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

/// Tokens per minute across all live sessions, oldest sample first.
#[derive(Debug, Default)]
pub struct TokenRateHistory {
    previous_sample: Option<TokenSample>,
    tokens_per_minute: VecDeque<u64>,
}

#[derive(Debug)]
struct TokenSample {
    taken_at: Instant,
    totals_by_session_id: HashMap<String, u64>,
}

impl TokenRateHistory {
    /// Only growth of sessions seen in the previous sample counts, so a session that ends or
    /// first appears with a long history does not distort the rate.
    pub fn record(&mut self, sessions: &[Session], now: Instant) {
        let Some(previous) = &self.previous_sample else {
            self.previous_sample = Some(TokenSample::of(sessions, now));
            return;
        };
        let elapsed = now.saturating_duration_since(previous.taken_at);
        if elapsed < SAMPLE_INTERVAL {
            return;
        }
        let sample = TokenSample::of(sessions, now);
        let new_tokens = sample.tokens_added_since(previous);
        let per_minute = (new_tokens as f64 * 60.0 / elapsed.as_secs_f64()).round() as u64;
        if self.tokens_per_minute.len() == TOKEN_RATE_HISTORY_LEN {
            self.tokens_per_minute.pop_front();
        }
        self.tokens_per_minute.push_back(per_minute);
        self.previous_sample = Some(sample);
    }

    pub fn tokens_per_minute(&self) -> &VecDeque<u64> {
        &self.tokens_per_minute
    }

    pub fn latest(&self) -> Option<u64> {
        self.tokens_per_minute.back().copied()
    }
}

impl TokenSample {
    fn of(sessions: &[Session], taken_at: Instant) -> Self {
        Self {
            taken_at,
            totals_by_session_id: sessions
                .iter()
                .map(|session| (session.session_id.clone(), session.tokens.total()))
                .collect(),
        }
    }

    fn tokens_added_since(&self, previous: &TokenSample) -> u64 {
        self.totals_by_session_id
            .iter()
            .filter_map(|(session_id, &total)| {
                let previous_total = previous.totals_by_session_id.get(session_id)?;
                Some(total.saturating_sub(*previous_total))
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TokenUsage;

    fn session_with_tokens(session_id: &str, output: u64) -> Session {
        Session {
            session_id: session_id.into(),
            tokens: TokenUsage {
                output,
                ..TokenUsage::default()
            },
            ..Session::default()
        }
    }

    #[test]
    fn first_sample_only_sets_the_baseline() {
        let mut history = TokenRateHistory::default();

        history.record(&[session_with_tokens("a", 500)], Instant::now());

        assert!(history.tokens_per_minute().is_empty());
    }

    #[test]
    fn rate_is_new_tokens_per_minute() {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();
        history.record(&[session_with_tokens("a", 1_000)], start);

        history.record(
            &[session_with_tokens("a", 1_500)],
            start + Duration::from_secs(2),
        );

        assert_eq!(history.latest(), Some(15_000));
    }

    #[test]
    fn refreshes_within_the_sample_interval_are_folded_into_the_next_sample() {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();
        history.record(&[session_with_tokens("a", 0)], start);

        history.record(
            &[session_with_tokens("a", 100)],
            start + Duration::from_millis(100),
        );
        history.record(
            &[session_with_tokens("a", 300)],
            start + Duration::from_secs(1),
        );

        assert_eq!(history.tokens_per_minute().len(), 1);
        assert_eq!(history.latest(), Some(18_000));
    }

    #[test]
    fn ended_and_newly_seen_sessions_add_no_tokens() {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();
        history.record(&[session_with_tokens("ended", 9_000)], start);

        history.record(
            &[session_with_tokens("new", 50_000)],
            start + Duration::from_secs(1),
        );

        assert_eq!(history.latest(), Some(0));
    }

    #[test]
    fn history_keeps_only_the_latest_samples() {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();

        for second in 0..=TOKEN_RATE_HISTORY_LEN as u64 + 10 {
            history.record(
                &[session_with_tokens("a", second)],
                start + Duration::from_secs(second),
            );
        }

        assert_eq!(history.tokens_per_minute().len(), TOKEN_RATE_HISTORY_LEN);
        assert_eq!(history.latest(), Some(60));
    }
}
