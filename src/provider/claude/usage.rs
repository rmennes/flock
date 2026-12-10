use crate::model::TokenUsage;

use super::pricing;

/// The tokens one reply consumed, as its transcript line records them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ReplyTokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write_5m: u64,
    pub cache_write_1h: u64,
}

impl ReplyTokens {
    /// Everything the model read for this reply, which is how full its context was.
    pub(crate) fn prompt(self) -> u64 {
        self.input + self.cache_read + self.cache_write_5m + self.cache_write_1h
    }

    pub(crate) fn total(self) -> u64 {
        self.prompt() + self.output
    }

    fn as_token_usage(self) -> TokenUsage {
        TokenUsage {
            input: self.input,
            output: self.output,
            cache_read: self.cache_read,
            cache_write: self.cache_write_5m + self.cache_write_1h,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct UsageTotals {
    tokens: TokenUsage,
    priced_cost_usd: f64,
    unpriced_models: Vec<String>,
}

impl UsageTotals {
    pub(crate) fn tokens(&self) -> TokenUsage {
        self.tokens
    }

    /// `None` while any reply came from a model without a known price.
    pub(crate) fn estimated_cost_usd(&self) -> Option<f64> {
        self.unpriced_models
            .is_empty()
            .then_some(self.priced_cost_usd)
    }

    pub(crate) fn unpriced_models(&self) -> &[String] {
        &self.unpriced_models
    }

    pub(crate) fn add(&mut self, other: &UsageTotals) {
        self.tokens = sum_tokens(self.tokens, other.tokens);
        self.priced_cost_usd += other.priced_cost_usd;
        for model in &other.unpriced_models {
            self.remember_unpriced_model(model);
        }
    }

    fn add_reply(&mut self, model: &str, tokens: ReplyTokens, cost_usd: Option<f64>) {
        self.tokens = sum_tokens(self.tokens, tokens.as_token_usage());
        match cost_usd {
            Some(cost_usd) => self.priced_cost_usd += cost_usd,
            None => self.remember_unpriced_model(model),
        }
    }

    fn remove_reply(&mut self, tokens: ReplyTokens, cost_usd: Option<f64>) {
        self.tokens = subtract_tokens(self.tokens, tokens.as_token_usage());
        if let Some(cost_usd) = cost_usd {
            self.priced_cost_usd -= cost_usd;
        }
    }

    fn remember_unpriced_model(&mut self, model: &str) {
        if !self.unpriced_models.iter().any(|known| known == model) {
            self.unpriced_models.push(model.to_owned());
        }
    }
}

/// Running totals for one transcript, fed one transcript line at a time.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct UsageLedger {
    totals: UsageTotals,
    last_reply: Option<RecordedReply>,
}

#[derive(Debug, Clone, PartialEq)]
struct RecordedReply {
    id: String,
    tokens: ReplyTokens,
    cost_usd: Option<f64>,
}

impl UsageLedger {
    pub(super) fn totals(&self) -> &UsageTotals {
        &self.totals
    }

    /// Claude Code writes a reply split over consecutive lines that share its id and repeat
    /// its usage, so a line with the previous line's id replaces that reply's count.
    pub(super) fn record(&mut self, reply_id: Option<&str>, model: &str, tokens: ReplyTokens) {
        let repeated_reply = self
            .last_reply
            .take()
            .filter(|previous| Some(previous.id.as_str()) == reply_id);
        if let Some(previous) = repeated_reply {
            self.totals.remove_reply(previous.tokens, previous.cost_usd);
        }
        let cost_usd = pricing::reply_cost_usd(model, tokens);
        self.totals.add_reply(model, tokens, cost_usd);
        self.last_reply = reply_id.map(|id| RecordedReply {
            id: id.to_owned(),
            tokens,
            cost_usd,
        });
    }
}

fn sum_tokens(left: TokenUsage, right: TokenUsage) -> TokenUsage {
    TokenUsage {
        input: left.input + right.input,
        output: left.output + right.output,
        cache_read: left.cache_read + right.cache_read,
        cache_write: left.cache_write + right.cache_write,
    }
}

fn subtract_tokens(left: TokenUsage, right: TokenUsage) -> TokenUsage {
    TokenUsage {
        input: left.input.saturating_sub(right.input),
        output: left.output.saturating_sub(right.output),
        cache_read: left.cache_read.saturating_sub(right.cache_read),
        cache_write: left.cache_write.saturating_sub(right.cache_write),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRICED_MODEL: &str = "claude-sonnet-5-5";

    fn reply(input: u64, output: u64) -> ReplyTokens {
        ReplyTokens {
            input,
            output,
            ..ReplyTokens::default()
        }
    }

    #[test]
    fn lines_of_one_reply_are_counted_once() {
        let mut ledger = UsageLedger::default();

        ledger.record(Some("msg_1"), PRICED_MODEL, reply(10, 5));
        ledger.record(Some("msg_1"), PRICED_MODEL, reply(10, 5));
        ledger.record(Some("msg_1"), PRICED_MODEL, reply(10, 5));

        assert_eq!(ledger.totals().tokens().total(), 15);
    }

    #[test]
    fn the_last_line_of_a_reply_carries_its_final_usage() {
        let mut ledger = UsageLedger::default();

        ledger.record(Some("msg_1"), PRICED_MODEL, reply(10, 1));
        ledger.record(Some("msg_1"), PRICED_MODEL, reply(10, 40));

        assert_eq!(ledger.totals().tokens().output, 40);
        let expected_cost = pricing::reply_cost_usd(PRICED_MODEL, reply(10, 40));
        assert_eq!(ledger.totals().estimated_cost_usd(), expected_cost);
    }

    #[test]
    fn distinct_replies_add_up() {
        let mut ledger = UsageLedger::default();

        ledger.record(Some("msg_1"), PRICED_MODEL, reply(10, 5));
        ledger.record(Some("msg_2"), PRICED_MODEL, reply(20, 5));
        ledger.record(None, PRICED_MODEL, reply(1, 1));
        ledger.record(None, PRICED_MODEL, reply(1, 1));

        assert_eq!(ledger.totals().tokens().total(), 44);
    }

    #[test]
    fn an_unpriced_model_makes_the_cost_unknown_and_is_named_once() {
        let mut ledger = UsageLedger::default();

        ledger.record(Some("msg_1"), PRICED_MODEL, reply(10, 5));
        ledger.record(Some("msg_2"), "claude-unreleased", reply(10, 5));
        ledger.record(Some("msg_3"), "claude-unreleased", reply(10, 5));

        assert_eq!(ledger.totals().estimated_cost_usd(), None);
        assert_eq!(ledger.totals().unpriced_models(), ["claude-unreleased"]);
        assert_eq!(ledger.totals().tokens().total(), 45);
    }

    #[test]
    fn totals_from_several_transcripts_add_up() {
        let mut main = UsageLedger::default();
        main.record(Some("msg_1"), PRICED_MODEL, reply(10, 5));
        let mut subagent = UsageLedger::default();
        subagent.record(Some("msg_9"), "claude-haiku-5-5", reply(100, 50));

        let mut combined = main.totals().clone();
        combined.add(subagent.totals());

        assert_eq!(combined.tokens().total(), 165);
        let expected_cost = pricing::reply_cost_usd(PRICED_MODEL, reply(10, 5)).unwrap()
            + pricing::reply_cost_usd("claude-haiku-5-5", reply(100, 50)).unwrap();
        let actual_cost = combined.estimated_cost_usd().expect("all models priced");
        assert!((actual_cost - expected_cost).abs() < 1e-12);
    }
}
