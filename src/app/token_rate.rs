use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::model::{Session, TokenUsage};

/// How far back the usage graph reaches, whatever the panel width.
pub(crate) const GRAPH_WINDOW: Duration = Duration::from_secs(15 * 60);
/// File-watch refreshes arrive milliseconds apart; sampling them all would make the graph
/// spike on every burst.
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

/// Growth older than this can no longer reach the graph, even with buckets as long as the
/// whole window.
const RETENTION: Duration = GRAPH_WINDOW.saturating_mul(2);

/// Tokens added across all live sessions over the last [`GRAPH_WINDOW`], oldest sample first.
#[derive(Debug, Default)]
pub struct TokenRateHistory {
    previous_sample: Option<TokenSample>,
    /// Graph buckets sit on a grid anchored here, so a sample never moves between buckets as
    /// newer samples arrive.
    graph_origin: Option<Instant>,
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
    pub fn record<'a>(&mut self, sessions: impl IntoIterator<Item = &'a Session>, now: Instant) {
        let Some(previous) = &self.previous_sample else {
            self.graph_origin = Some(now);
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
        self.drop_growth_older_than_retention(now);
    }

    fn drop_growth_older_than_retention(&mut self, now: Instant) {
        while let Some(oldest) = self.growth.front() {
            if now.saturating_duration_since(oldest.taken_at) < RETENTION {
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

    /// Tokens per minute in `bucket_count` equal slices of [`GRAPH_WINDOW`], oldest slice first.
    /// Each sample is spread over the time it covers, so a finished slice never changes value.
    /// The newest slice holds what was used so far, measured against its full length, so it
    /// grows until the slice is over.
    pub fn graph_rates(&self, bucket_count: usize) -> Vec<TokenUsage> {
        let mut added_by_bucket = vec![FractionalTokens::default(); bucket_count];
        let bucket_seconds = GRAPH_WINDOW.as_secs_f64() / bucket_count as f64;
        if let (Some(newest), Some(origin)) = (self.growth.back(), self.graph_origin) {
            let seconds_since_origin =
                |instant: Instant| instant.saturating_duration_since(origin).as_secs_f64();
            let filling_bucket = (seconds_since_origin(newest.taken_at) / bucket_seconds) as usize;
            for growth in &self.growth {
                let end = seconds_since_origin(growth.taken_at);
                let start = end - growth.elapsed.as_secs_f64();
                spread_growth_over_buckets(
                    &mut added_by_bucket,
                    growth.added,
                    start..end,
                    BucketGrid {
                        bucket_seconds,
                        filling_bucket,
                    },
                );
            }
        }
        added_by_bucket
            .into_iter()
            .map(|added| added.per_minute_over(bucket_seconds))
            .collect()
    }
}

struct BucketGrid {
    bucket_seconds: f64,
    /// The bucket the newest sample falls in, which is the last one drawn.
    filling_bucket: usize,
}

/// Adds `added` to every bucket the span `seconds` (since the graph origin) overlaps, in
/// proportion to the overlap.
fn spread_growth_over_buckets(
    added_by_bucket: &mut [FractionalTokens],
    added: TokenUsage,
    seconds: std::ops::Range<f64>,
    grid: BucketGrid,
) {
    let bucket_count = added_by_bucket.len();
    let first_bucket = (seconds.start / grid.bucket_seconds) as usize;
    let last_bucket = (seconds.end / grid.bucket_seconds) as usize;
    for bucket in first_bucket..=last_bucket {
        let Some(index) = (bucket + bucket_count).checked_sub(grid.filling_bucket + 1) else {
            continue;
        };
        let bucket_start = bucket as f64 * grid.bucket_seconds;
        let overlap =
            seconds.end.min(bucket_start + grid.bucket_seconds) - seconds.start.max(bucket_start);
        let share = overlap.max(0.0) / (seconds.end - seconds.start);
        added_by_bucket[index].add_share(added, share);
    }
}

/// A slice of a sample's growth, which rarely divides into whole tokens.
#[derive(Debug, Clone, Copy, Default)]
struct FractionalTokens {
    input: f64,
    output: f64,
    cache_read: f64,
    cache_write: f64,
}

impl FractionalTokens {
    fn add_share(&mut self, tokens: TokenUsage, share: f64) {
        self.input += tokens.input as f64 * share;
        self.output += tokens.output as f64 * share;
        self.cache_read += tokens.cache_read as f64 * share;
        self.cache_write += tokens.cache_write as f64 * share;
    }

    fn per_minute_over(self, seconds: f64) -> TokenUsage {
        TokenUsage {
            input: tokens_per_minute(self.input, seconds),
            output: tokens_per_minute(self.output, seconds),
            cache_read: tokens_per_minute(self.cache_read, seconds),
            cache_write: tokens_per_minute(self.cache_write, seconds),
        }
    }
}

impl TokenSample {
    fn of<'a>(sessions: impl IntoIterator<Item = &'a Session>, taken_at: Instant) -> Self {
        Self {
            taken_at,
            totals_by_session_id: sessions
                .into_iter()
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
    tokens.map_fields(|count| tokens_per_minute(count as f64, elapsed.as_secs_f64()))
}

fn tokens_per_minute(count: f64, seconds: f64) -> u64 {
    (count * 60.0 / seconds).round() as u64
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
        history.record(
            std::slice::from_ref(&session),
            start + Duration::from_secs(30),
        );
        history.record(&[session], start + Duration::from_secs(60));

        let rate = history.graph_rates(15)[13];
        assert_eq!(
            (rate.input, rate.output, rate.cache_read),
            (9_000, 0, 45_000)
        );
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
        assert_eq!(rates[rates.len() - 2].output, 60);
        assert_eq!(rates.first().map(|rate| rate.output), Some(0));
    }

    #[test]
    fn steady_growth_gives_every_finished_bucket_the_same_rate() {
        let (history, _) = history_growing_by_one_output_token_per_second(600);

        let rates = history.graph_rates(200);

        let steady_rates = &rates[rates.len() - 101..rates.len() - 1];
        assert!(steady_rates.iter().all(|rate| rate.output == 60));
    }

    #[test]
    fn finished_buckets_keep_their_value_as_samples_arrive() {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();
        let mut output = 0;
        let mut finished_rates_by_second = Vec::new();
        for second in 0..=120 {
            output += if second % 7 < 3 { 10 } else { 1 };
            history.record(
                &[session_with_tokens("a", output)],
                start + Duration::from_secs(second),
            );
            finished_rates_by_second.push(history.graph_rates(200));
        }

        let before = &finished_rates_by_second[100];
        let after = &finished_rates_by_second[120];
        let buckets_finished_since = 4;
        let filling_bucket = before.len() - 1;
        assert_eq!(
            before[buckets_finished_since..filling_bucket],
            after[..filling_bucket - buckets_finished_since]
        );
    }

    #[test]
    fn filling_bucket_grows_with_the_tokens_used_so_far() {
        let mut history = TokenRateHistory::default();
        let start = Instant::now();
        history.record(&[session_with_tokens("a", 0)], start);
        let mut newest_rates = Vec::new();
        for second in [10, 20, 30] {
            history.record(
                &[session_with_tokens("a", second * 10)],
                start + Duration::from_secs(second),
            );
            newest_rates.push(history.graph_rates(15).last().map(|rate| rate.output));
        }

        assert_eq!(newest_rates, [Some(100), Some(200), Some(300)]);
    }

    #[test]
    fn graph_rates_without_samples_are_all_zero() {
        let history = TokenRateHistory::default();

        assert_eq!(history.graph_rates(3), vec![TokenUsage::default(); 3]);
    }

    #[test]
    fn growth_older_than_the_retention_is_dropped() {
        let (history, _) = history_growing_by_one_output_token_per_second(RETENTION.as_secs() + 30);

        assert!(history.growth.len() <= RETENTION.as_secs() as usize);
    }
}
