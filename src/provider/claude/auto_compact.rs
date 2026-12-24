use super::pricing::EXTENDED_CONTEXT_WINDOW;
use crate::model::{AutoCompactWindow, AutoCompactWindowSource};

pub(super) const WINDOW_ENV_VAR: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
/// Claude Code's default for its cli, desktop, VS Code and SDK clients on a natively 1M model.
const CLIENT_DEFAULT_WINDOW: u64 = 400_000;

/// Where Claude Code compacts a session running in `full_window_tokens`. A window the user
/// configured is capped at the full window, as Claude Code does. A model that reaches 1M only
/// through its `[1m]` variant gets no early default.
pub(super) fn resolve_window(
    native_window_tokens: u64,
    full_window_tokens: u64,
    configured_tokens: Option<u64>,
) -> AutoCompactWindow {
    if let Some(configured_tokens) = configured_tokens {
        return AutoCompactWindow {
            tokens: configured_tokens.min(full_window_tokens),
            source: AutoCompactWindowSource::Configured,
        };
    }
    if native_window_tokens >= EXTENDED_CONTEXT_WINDOW {
        return AutoCompactWindow {
            tokens: CLIENT_DEFAULT_WINDOW,
            source: AutoCompactWindowSource::EstimatedDefault,
        };
    }
    AutoCompactWindow {
        tokens: full_window_tokens,
        source: AutoCompactWindowSource::FullWindow,
    }
}

/// Claude Code ignores a value of the environment variable that is not a positive integer.
pub(super) fn parse_window_env(value: &str) -> Option<u64> {
    value.trim().parse().ok().filter(|&tokens| tokens > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_window_is_used_as_set() {
        assert_eq!(
            resolve_window(1_000_000, 1_000_000, Some(600_000)),
            AutoCompactWindow {
                tokens: 600_000,
                source: AutoCompactWindowSource::Configured,
            }
        );
    }

    #[test]
    fn configured_window_is_capped_at_the_full_window() {
        assert_eq!(
            resolve_window(200_000, 200_000, Some(1_000_000)).tokens,
            200_000
        );
    }

    #[test]
    fn a_1m_model_defaults_to_an_estimated_400k() {
        assert_eq!(
            resolve_window(1_000_000, 1_000_000, None),
            AutoCompactWindow {
                tokens: 400_000,
                source: AutoCompactWindowSource::EstimatedDefault,
            }
        );
    }

    #[test]
    fn a_200k_model_compacts_near_its_full_window() {
        assert_eq!(
            resolve_window(200_000, 200_000, None),
            AutoCompactWindow {
                tokens: 200_000,
                source: AutoCompactWindowSource::FullWindow,
            }
        );
    }

    #[test]
    fn env_value_must_be_a_positive_integer() {
        assert_eq!(parse_window_env("500000"), Some(500_000));
        assert_eq!(parse_window_env("0"), None);
        assert_eq!(parse_window_env("-5"), None);
        assert_eq!(parse_window_env("auto"), None);
    }
}
