use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::model::{Session, TokenUsage};

/// How far back the usage graph reaches, whatever the panel width.
pub const GRAPH_WINDOW: Duration = Duration::from_secs(15 * 60);
/// File-watch refreshes arrive milliseconds apart; sampling them all would make the graph
/// spike on every burst.
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

/// Tokens added across all live sessions over the last [`GRAPH_WINDOW`], oldest sample first.
#[derive(Debug, Default)]
pub struct TokenRateHistory {
    previous_sample: Option<TokenSample>,
    growth: VecDeque<TokenGrowth>,
}

#[derive(Debug)]
struct TokenSample {
    taken_at: Instant,
    totals_by_session_id: HashMap<String, TokenUsage>,
}

#[derive(Debug)]
struct TokenGrowth {
    taken_at: Instant,
    elapsed: Duration,
    added: TokenUsage,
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
        self.growth.push_back(TokenGrowth {
            taken_at: now,
            elapsed,
            added: sample.tokens_added_since(previous),
        });
        self.previous_sample = Some(sample);
        self.drop_growth_older_than_graph_window(now);
    }

    fn drop_growth_older_than_graph_window(&mut self, now: Instant) {
        while let Some(oldest) = self.growth.front() {
            if now.saturating_duration_since(oldest.taken_at) < GRAPH_WINDOW {
                return;
            }
            self.growth.pop_front();
        }
    }

    /// Total tokens per minute over the latest sample alone.
    pub fn latest_total(&self) -> Option<u64> {
        let latest = self.growth.back()?;
        Some(per_minute(latest.added, latest.elapsed).total())
    }

    /// Total tokens per minute over the samples taken within `window` of the newest.
    pub fn average_total(&self, window: Duration) -> Option<u64> {
        let newest = self.growth.back()?;
        let (added, elapsed) = self
            .growth
            .iter()
            .rev()
            .take_while(|growth| {
                newest.taken_at.saturating_duration_since(growth.taken_at) < window
            })
            .fold(
                (TokenUsage::default(), Duration::ZERO),
                |(added, elapsed), growth| (added + growth.added, elapsed + growth.elapsed),
            );
        Some(per_minute(added, elapsed).total())
    }

    /// Tokens per minute in `bucket_count` equal slices of [`GRAPH_WINDOW`] ending at the
    /// newest sample, oldest slice first.
    pub fn graph_rates(&self, bucket_count: usize) -> Vec<TokenUsage> {
        let Some(newest) = self.growth.back() else {
            return vec![TokenUsage::default(); bucket_count];
        };
        let bucket_length = GRAPH_WINDOW.div_f64(bucket_count as f64);
        let mut added_by_bucket = vec![TokenUsage::default(); bucket_count];
        for growth in &self.growth {
            let age = newest.taken_at.saturating_duration_since(growth.taken_at);
            let buckets_from_newest = (age.as_secs_f64() / bucket_length.as_secs_f64()) as usize;
            let Some(index) = bucket_count.checked_sub(buckets_from_newest + 1) else {
                continue;
            };
            added_by_bucket[index] = added_by_bucket[index] + growth.added;
        }
        added_by_bucket
            .into_iter()
            .map(|added| per_minute(added, bucket_length))
            .collect()
    }
}

impl TokenSample {
    fn of(sessions: &[Session], taken_at: Instant) -> Self {
        Self {
            taken_at,
            totals_by_session_id: sessions
                .iter()
                .map(|session| (session.session_id.clone(), session.tokens))
                .collect(),
        }
    }

    fn tokens_added_since(&self, previous: &TokenSample) -> TokenUsage {
        self.totals_by_session_id
            .iter()
            .filter_map(|(session_id, &total)| {
                let previous_total = previous.totals_by_session_id.get(session_id)?;
                Some(total.saturating_sub(*previous_total))
            })
            .fold(TokenUsage::default(), |sum, added| sum + added)
    }
}

fn per_minute(tokens: TokenUsage, elapsed: Duration) -> TokenUsage {
    let scale = |count: u64| (count as f64 * 60.0 / elapsed.as_secs_f64()).round() as u64;
    TokenUsage {
        input: scale(tokens.input),
        output: scale(tokens.output),
        cache_read: scale(tokens.cache_read),
        cache_write: scale(tokens.cache_write),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn history_growing_by_one_output_token_per_second(seconds: u64) -> (TokenRateHistory, Instant) {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();
        for second in 0..=seconds {
            history.record(
                &[session_with_tokens("a", second)],
                start + Duration::from_secs(second),
            );
        }
        (history, start)
    }

    #[test]
    fn first_sample_only_sets_the_baseline() {
        let mut history = TokenRateHistory::default();

        history.record(&[session_with_tokens("a", 500)], Instant::now());

        assert_eq!(history.latest_total(), None);
        assert_eq!(history.average_total(Duration::from_secs(60)), None);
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

        assert_eq!(history.latest_total(), Some(15_000));
    }

    #[test]
    fn rate_is_split_by_token_kind() {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();
        let mut session = session_with_tokens("a", 0);
        history.record(std::slice::from_ref(&session), start);

        session.tokens.input = 9_000;
        session.tokens.cache_read = 45_000;
        history.record(&[session], start + Duration::from_secs(30));

        let rate = history.graph_rates(1)[0];
        assert_eq!((rate.input, rate.output, rate.cache_read), (600, 0, 3_000));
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

        assert_eq!(history.latest_total(), Some(18_000));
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

        assert_eq!(history.latest_total(), Some(0));
    }

    #[test]
    fn average_covers_only_the_requested_window() {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();
        history.record(&[session_with_tokens("a", 0)], start);
        history.record(
            &[session_with_tokens("a", 6_000)],
            start + Duration::from_secs(10),
        );
        history.record(
            &[session_with_tokens("a", 6_060)],
            start + Duration::from_secs(70),
        );
        history.record(
            &[session_with_tokens("a", 6_120)],
            start + Duration::from_secs(130),
        );

        assert_eq!(history.average_total(Duration::from_secs(60)), Some(60));
        assert_eq!(history.average_total(GRAPH_WINDOW), Some(2_825));
    }

    #[test]
    fn graph_rates_slice_the_window_into_equal_buckets() {
        let (history, _) = history_growing_by_one_output_token_per_second(120);

        let rates = history.graph_rates(15);

        assert_eq!(rates.len(), 15);
        assert_eq!(rates.last().map(|rate| rate.output), Some(60));
        assert_eq!(rates.first().map(|rate| rate.output), Some(0));
    }

    #[test]
    fn graph_rates_without_samples_are_all_zero() {
        let history = TokenRateHistory::default();

        assert_eq!(history.graph_rates(3), vec![TokenUsage::default(); 3]);
    }

    #[test]
    fn samples_older_than_the_graph_window_are_dropped() {
        let (history, _) =
            history_growing_by_one_output_token_per_second(GRAPH_WINDOW.as_secs() + 30);

        assert!(history.growth.len() <= GRAPH_WINDOW.as_secs() as usize);
    }
}
