use anyhow::{Context, bail};

use super::plan_dialog::{self, PlanChoice};
use super::{cmux, rex, tmux};
use crate::model::Location;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PromptKey {
    /// "Yes", the first option of the prompt; never "don't ask again" or "allow all edits".
    AllowOnce,
    /// The option with this number, 1 to 9.
    Option(u8),
    /// Escape rejects the prompt and stops the turn.
    Deny,
}

const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

impl PromptKey {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::AllowOnce => DIGITS[0],
            Self::Option(number) => DIGITS[usize::from(number.clamp(1, 9)) - 1],
            Self::Deny => "escape",
        }
    }

    /// tmux key names are case-sensitive and know `Escape`, not `escape`.
    pub(crate) fn tmux_name(self) -> &'static str {
        match self {
            Self::Deny => "Escape",
            Self::AllowOnce | Self::Option(_) => self.name(),
        }
    }
}

/// Presses `key` in the pane, tab or workspace the agent runs in.
pub(crate) fn send_prompt_key(location: &Location, key: PromptKey) -> anyhow::Result<()> {
    match location {
        Location::Rex { block_id } => rex::send_key(block_id, key),
        Location::Cmux { workspace_id } => cmux::send_key(workspace_id, key),
        Location::Tmux { pane } => tmux::send_key(pane, key),
        Location::Zellij { .. }
        | Location::JetBrains { .. }
        | Location::VsCode { .. }
        | Location::ITerm { .. }
        | Location::Ghostty { .. }
        | Location::Kitty { .. }
        | Location::WezTerm { .. }
        | Location::App { .. }
        | Location::Ambiguous { .. }
        | Location::Unknown => bail!("sending keys is not supported for this terminal"),
    }
}

fn capture_screen(location: &Location) -> anyhow::Result<String> {
    match location {
        Location::Rex { block_id } => rex::capture_screen(block_id),
        Location::Cmux { workspace_id } => cmux::capture_screen(workspace_id),
        Location::Tmux { pane } => tmux::capture_screen(pane),
        Location::Zellij { .. }
        | Location::JetBrains { .. }
        | Location::VsCode { .. }
        | Location::ITerm { .. }
        | Location::Ghostty { .. }
        | Location::Kitty { .. }
        | Location::WezTerm { .. }
        | Location::App { .. }
        | Location::Ambiguous { .. }
        | Location::Unknown => bail!("reading the screen is not supported for this terminal"),
    }
}

/// Presses the number of the dialog option that approves the plan the way `choice` says,
/// found by reading the dialog off the screen. Nothing is sent when it is not there.
pub(crate) fn approve_plan(location: &Location, choice: PlanChoice) -> anyhow::Result<()> {
    let screen = capture_screen(location).context("reading the terminal screen")?;
    let number = plan_dialog::option_number(&screen, choice)?;
    send_prompt_key(location, PromptKey::Option(number))
}

/// Escape closes the plan dialog and leaves the agent in plan mode. Nothing is sent when
/// the dialog is not on screen, so a key never lands in another prompt.
pub(crate) fn cancel_plan(location: &Location) -> anyhow::Result<()> {
    let screen = capture_screen(location).context("reading the terminal screen")?;
    if !plan_dialog::is_plan_dialog(&screen) {
        return Err(plan_dialog::PlanDialogError::NotShowing.into());
    }
    send_prompt_key(location, PromptKey::Deny)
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
    fn option_keys_are_their_digit() {
        assert_eq!(PromptKey::Option(2).name(), "2");
        assert_eq!(PromptKey::Option(2).tmux_name(), "2");
    }

    #[test]
    fn approving_a_plan_in_an_unsupported_host_sends_nothing() {
        let error =
            approve_plan(&Location::Unknown, PlanChoice::UseAutoMode).expect_err("unsupported");

        assert_eq!(
            format!("{error:#}"),
            "reading the terminal screen: reading the screen is not supported for this terminal"
        );
    }

    #[test]
    fn cancelling_a_plan_in_an_unsupported_host_sends_nothing() {
        assert!(cancel_plan(&Location::Unknown).is_err());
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
            Location::Ghostty { tty: "t".into() },
            Location::Zellij {
                session: "s".into(),
                pane_id: "1".into(),
                host_bundle_id: None,
            },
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
