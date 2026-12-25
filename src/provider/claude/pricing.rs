//! Claude API list prices and context windows, from Anthropic's published "Models overview" and
//! "Pricing" pages (checked 2026-12-24).

use super::usage::ReplyTokens;

const TOKENS_PER_MILLION: f64 = 1_000_000.0;
const STANDARD_CONTEXT_WINDOW: u64 = 200_000;
pub(super) const EXTENDED_CONTEXT_WINDOW: u64 = 1_000_000;
const WINDOW_SIZES_ASCENDING: [u64; 2] = [STANDARD_CONTEXT_WINDOW, EXTENDED_CONTEXT_WINDOW];
const EXTENDED_CONTEXT_MARKER: &str = "[1m]";
const SNAPSHOT_DATE_DIGITS: usize = 8;

/// USD per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RateCard {
    input: f64,
    output: f64,
    cache_read: f64,
    cache_write_5m: f64,
    cache_write_1h: f64,
}

/// Cache writes cost 1.25x the input rate with the 5-minute TTL and 2x with the 1-hour TTL on
/// every model; only the cache-read rate varies per model.
const fn rate_card(input: f64, output: f64, cache_read: f64) -> RateCard {
    RateCard {
        input,
        output,
        cache_read,
        cache_write_5m: input * 1.25,
        cache_write_1h: input * 2.0,
    }
}

/// Claude Haiku 5.5 bills a prompt over 100K tokens at a higher rate card.
#[derive(Debug, Clone, Copy)]
struct LongPromptRates {
    above_prompt_tokens: u64,
    rates: RateCard,
}

#[derive(Debug, Clone, Copy)]
struct KnownModel {
    id: &'static str,
    rates: RateCard,
    long_prompt: Option<LongPromptRates>,
    context_window_tokens: u64,
}

const fn known_model(id: &'static str, rates: RateCard, context_window_tokens: u64) -> KnownModel {
    KnownModel {
        id,
        rates,
        long_prompt: None,
        context_window_tokens,
    }
}

const KNOWN_MODELS: &[KnownModel] = &[
    known_model(
        "claude-fable-5-2",
        rate_card(8.0, 40.0, 0.20),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-mythos-5-2",
        rate_card(8.0, 40.0, 0.20),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-fable-5-1",
        rate_card(10.0, 50.0, 0.25),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-mythos-5-1",
        rate_card(10.0, 50.0, 0.25),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-fable-5",
        rate_card(10.0, 50.0, 1.00),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-mythos-5",
        rate_card(10.0, 50.0, 1.00),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-opus-5-6",
        rate_card(4.0, 20.0, 0.20),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-opus-5-5",
        rate_card(4.0, 20.0, 0.20),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-opus-5",
        rate_card(5.0, 25.0, 0.50),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-opus-4-8",
        rate_card(5.0, 25.0, 0.50),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-opus-4-7",
        rate_card(5.0, 25.0, 0.50),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-opus-4-6",
        rate_card(5.0, 25.0, 0.50),
        STANDARD_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-sonnet-5-6",
        rate_card(2.0, 10.0, 0.10),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-sonnet-5-5",
        rate_card(2.0, 10.0, 0.10),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-sonnet-5",
        rate_card(2.0, 10.0, 0.20),
        EXTENDED_CONTEXT_WINDOW,
    ),
    known_model(
        "claude-sonnet-4-6",
        rate_card(3.0, 15.0, 0.30),
        STANDARD_CONTEXT_WINDOW,
    ),
    KnownModel {
        id: "claude-haiku-5-5",
        rates: rate_card(0.10, 0.50, 0.01),
        long_prompt: Some(LongPromptRates {
            above_prompt_tokens: 100_000,
            rates: rate_card(0.50, 2.50, 0.05),
        }),
        context_window_tokens: EXTENDED_CONTEXT_WINDOW,
    },
    known_model(
        "claude-haiku-4-5",
        rate_card(1.0, 5.0, 0.10),
        STANDARD_CONTEXT_WINDOW,
    ),
];

/// What one reply's tokens cost at list price, or `None` when the model has no known price.
pub(super) fn reply_cost_usd(model: &str, tokens: ReplyTokens) -> Option<f64> {
    let known = find_known_model(model)?;
    let rates = match known.long_prompt {
        Some(long_prompt) if tokens.prompt() > long_prompt.above_prompt_tokens => long_prompt.rates,
        _ => known.rates,
    };
    let dollars_times_million = tokens.input as f64 * rates.input
        + tokens.output as f64 * rates.output
        + tokens.cache_read as f64 * rates.cache_read
        + tokens.cache_write_5m as f64 * rates.cache_write_5m
        + tokens.cache_write_1h as f64 * rates.cache_write_1h;
    Some(dollars_times_million / TOKENS_PER_MILLION)
}

/// The context window a reply of `model` ran in. A `[1m]` model selection, in the transcript
/// or in the user's settings, means the 1M window. Usage beyond the window proves a larger
/// one, so the next larger size is assumed rather than reporting more than 100%.
pub(super) fn context_window_tokens(
    model: &str,
    is_extended_context_selected: bool,
    used_tokens: u64,
) -> u64 {
    let table_window = native_context_window_tokens(model);
    let selected_window = if is_extended_context_selected || is_extended_context_model(model) {
        table_window.max(EXTENDED_CONTEXT_WINDOW)
    } else {
        table_window
    };
    if used_tokens <= selected_window {
        return selected_window;
    }
    WINDOW_SIZES_ASCENDING
        .into_iter()
        .find(|window| *window >= used_tokens)
        .unwrap_or(EXTENDED_CONTEXT_WINDOW)
}

/// The window `model` runs in when no `[1m]` variant is selected.
pub(super) fn native_context_window_tokens(model: &str) -> u64 {
    find_known_model(model).map_or(STANDARD_CONTEXT_WINDOW, |known| known.context_window_tokens)
}

pub(super) fn is_extended_context_model(model: &str) -> bool {
    model.ends_with(EXTENDED_CONTEXT_MARKER)
}

fn find_known_model(model: &str) -> Option<&'static KnownModel> {
    let base_id = base_model_id(model);
    KNOWN_MODELS.iter().find(|known| known.id == base_id)
}

/// `claude-haiku-4-5-20251001` and `claude-sonnet-5[1m]` price as `claude-haiku-4-5` and
/// `claude-sonnet-5`.
pub(crate) fn base_model_id(model: &str) -> &str {
    let without_marker = model.strip_suffix(EXTENDED_CONTEXT_MARKER).unwrap_or(model);
    match without_marker.rsplit_once('-') {
        Some((base, date))
            if date.len() == SNAPSHOT_DATE_DIGITS
                && date.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            base
        }
        _ => without_marker,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: Option<f64>, expected: f64) {
        let actual = actual.expect("model is priced");
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    }

    #[test]
    fn five_minute_and_one_hour_cache_writes_are_priced_separately() {
        let million = 1_000_000;

        assert_close(
            reply_cost_usd(
                "claude-opus-5-5",
                ReplyTokens {
                    cache_write_5m: million,
                    ..ReplyTokens::default()
                },
            ),
            5.0,
        );
        assert_close(
            reply_cost_usd(
                "claude-opus-5-5",
                ReplyTokens {
                    cache_write_1h: million,
                    ..ReplyTokens::default()
                },
            ),
            8.0,
        );
    }

    #[test]
    fn every_token_kind_is_priced_at_its_own_rate() {
        let cost = reply_cost_usd(
            "claude-sonnet-5-5",
            ReplyTokens {
                input: 1_000_000,
                output: 1_000_000,
                cache_read: 1_000_000,
                cache_write_5m: 1_000_000,
                cache_write_1h: 1_000_000,
            },
        );

        assert_close(cost, 2.0 + 10.0 + 0.10 + 2.5 + 4.0);
    }

    #[test]
    fn the_5_6_models_have_their_list_prices_and_a_1m_window() {
        let tokens = ReplyTokens {
            input: 1_000_000,
            output: 1_000_000,
            cache_read: 1_000_000,
            ..ReplyTokens::default()
        };

        for (model, expected_cost) in [
            ("claude-opus-5-6", 4.0 + 20.0 + 0.20),
            ("claude-sonnet-5-6", 2.0 + 10.0 + 0.10),
        ] {
            assert_close(reply_cost_usd(model, tokens), expected_cost);
            assert_eq!(context_window_tokens(model, false, 10), 1_000_000);
        }
    }

    #[test]
    fn unknown_model_has_no_price() {
        assert_eq!(
            reply_cost_usd(
                "gpt-5",
                ReplyTokens {
                    input: 10,
                    output: 10,
                    ..ReplyTokens::default()
                }
            ),
            None
        );
        assert_eq!(
            reply_cost_usd(
                "<synthetic>",
                ReplyTokens {
                    input: 10,
                    output: 10,
                    ..ReplyTokens::default()
                }
            ),
            None
        );
    }

    #[test]
    fn dated_snapshot_and_1m_marker_price_as_the_base_model() {
        assert_close(
            reply_cost_usd(
                "claude-haiku-4-5-20251001",
                ReplyTokens {
                    input: 1_000_000,
                    ..ReplyTokens::default()
                },
            ),
            1.0,
        );
        assert_close(
            reply_cost_usd(
                "claude-sonnet-5[1m]",
                ReplyTokens {
                    output: 1_000_000,
                    ..ReplyTokens::default()
                },
            ),
            10.0,
        );
    }

    #[test]
    fn a_dated_snapshot_never_matches_a_shorter_model_id() {
        assert_close(
            reply_cost_usd(
                "claude-opus-5-5",
                ReplyTokens {
                    input: 1_000_000,
                    ..ReplyTokens::default()
                },
            ),
            4.0,
        );
        assert_close(
            reply_cost_usd(
                "claude-opus-5",
                ReplyTokens {
                    input: 1_000_000,
                    ..ReplyTokens::default()
                },
            ),
            5.0,
        );
    }

    #[test]
    fn haiku_5_5_prompt_over_100k_uses_the_long_prompt_rates() {
        assert_close(
            reply_cost_usd(
                "claude-haiku-5-5",
                ReplyTokens {
                    input: 100_000,
                    output: 1_000_000,
                    ..ReplyTokens::default()
                },
            ),
            0.01 + 0.50,
        );
        assert_close(
            reply_cost_usd(
                "claude-haiku-5-5",
                ReplyTokens {
                    input: 100_001,
                    output: 1_000_000,
                    ..ReplyTokens::default()
                },
            ),
            0.0500005 + 2.50,
        );
    }

    #[test]
    fn context_window_comes_from_the_model_table() {
        assert_eq!(
            context_window_tokens("claude-opus-5-5", false, 10),
            1_000_000
        );
        assert_eq!(
            context_window_tokens("claude-haiku-4-5-20251001", false, 10),
            200_000
        );
        assert_eq!(
            context_window_tokens("some-future-model", false, 10),
            200_000
        );
    }

    #[test]
    fn selecting_1m_extends_a_standard_window() {
        assert_eq!(
            context_window_tokens("claude-haiku-4-5", true, 10),
            1_000_000
        );
        assert_eq!(
            context_window_tokens("claude-sonnet-5[1m]", false, 10),
            1_000_000
        );
    }

    #[test]
    fn usage_beyond_the_window_assumes_the_next_larger_window() {
        assert_eq!(
            context_window_tokens("claude-haiku-4-5", false, 250_000),
            1_000_000
        );
        assert_eq!(
            context_window_tokens("claude-opus-5-5", false, 1_200_000),
            1_000_000
        );
    }
}
