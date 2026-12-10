use anyhow::bail;

use super::{cmux, rex, tmux};
use crate::model::Location;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKey {
    /// "Yes", the first option of the prompt; never "don't ask again" or "allow all edits".
    AllowOnce,
    /// Escape rejects the prompt and stops the turn.
    Deny,
}

impl PromptKey {
    pub fn name(self) -> &'static str {
        match self {
            Self::AllowOnce => "1",
            Self::Deny => "escape",
        }
    }

    /// tmux key names are case-sensitive and know `Escape`, not `escape`.
    pub fn tmux_name(self) -> &'static str {
        match self {
            Self::AllowOnce => "1",
            Self::Deny => "Escape",
        }
    }
}

/// Presses `key` in the pane, tab or workspace the agent runs in.
pub(crate) fn send_prompt_key(location: &Location, key: PromptKey) -> anyhow::Result<()> {
    match location {
        Location::Rex { block_id } => rex::send_key(block_id, key),
        Location::Cmux { workspace_id } => cmux::send_key(workspace_id, key),
        Location::Tmux { pane } => tmux::send_key(pane, key),
        Location::JetBrains { .. }
        | Location::ITerm { .. }
        | Location::App { .. }
        | Location::Unknown => bail!("sending keys is not supported for this terminal"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tmux_names_escape_with_a_capital() {
        assert_eq!(PromptKey::Deny.tmux_name(), "Escape");
        assert_eq!(PromptKey::AllowOnce.tmux_name(), "1");
    }

    #[test]
    fn multiplexers_support_prompt_keys() {
        assert!(Location::Tmux { pane: "%1".into() }.supports_prompt_keys());
        assert!(
            Location::Rex {
                block_id: "b".into()
            }
            .supports_prompt_keys()
        );
        assert!(
            Location::Cmux {
                workspace_id: "w".into()
            }
            .supports_prompt_keys()
        );
    }

    #[test]
    fn other_hosts_do_not_support_prompt_keys() {
        for location in [
            Location::Unknown,
            Location::ITerm { tty: "t".into() },
            Location::JetBrains {
                bundle_id: "b".into(),
            },
            Location::App {
                bundle_id: "b".into(),
                name: None,
            },
        ] {
            assert!(!location.supports_prompt_keys(), "{location:?}");
        }
    }

    #[test]
    fn sending_to_an_unsupported_host_fails_instead_of_doing_nothing() {
        let error = send_prompt_key(&Location::Unknown, PromptKey::Deny).expect_err("unsupported");

        assert_eq!(
            error.to_string(),
            "sending keys is not supported for this terminal"
        );
    }
}
