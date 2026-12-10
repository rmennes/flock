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
}

pub(crate) fn supports_prompt_keys(location: &Location) -> bool {
    matches!(
        location,
        Location::Rex { .. } | Location::Cmux { .. } | Location::Tmux { .. }
    )
}

/// Presses `key` in the pane, tab or workspace the agent runs in.
pub(crate) fn send_prompt_key(location: &Location, key: PromptKey) -> anyhow::Result<()> {
    match location {
        Location::Rex { block_id } => rex::send_key(block_id, key),
        Location::Cmux { workspace_id } => cmux::send_key(workspace_id, key),
        Location::Tmux { pane } => tmux::send_key(pane, key),
        _ => bail!("sending keys is not supported for this terminal"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplexers_support_prompt_keys() {
        assert!(supports_prompt_keys(&Location::Tmux { pane: "%1".into() }));
        assert!(supports_prompt_keys(&Location::Rex {
            block_id: "b".into()
        }));
        assert!(supports_prompt_keys(&Location::Cmux {
            workspace_id: "w".into()
        }));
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
            assert!(!supports_prompt_keys(&location), "{location:?}");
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
