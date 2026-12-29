//! Finding the window an agent runs in, and bringing it to the front.

mod cmux;
mod command;
mod ghostty;
mod iterm;
mod jetbrains;
mod kitty;
mod locate;
mod plan_dialog;
mod prompt_key;
mod rex;
mod tmux;
mod vscode;
mod wezterm;
mod zellij;

use std::path::Path;

use anyhow::bail;

#[cfg(test)]
pub(crate) use locate::Environment;
pub(crate) use locate::{LiveProcessTable, ProcessTable, locate_in};
pub(crate) use plan_dialog::PlanChoice;
pub(crate) use prompt_key::{PromptKey, approve_plan, cancel_plan, send_prompt_key};
pub(crate) use vscode::editor_name;

use crate::model::Location;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JumpOutcome {
    /// The agent's own pane, tab or project window is in front.
    Focused,
    /// A window came forward, and the hint says what the user may still have to check or do.
    FocusedWithHint(&'static str),
    /// Only the hosting app came forward; its windows are as the user left them.
    AppActivated,
    /// The exact window could not be reached, so only the hosting app came forward.
    AppActivatedBecause(String),
}

/// Brings `location` to the front. `cwd` is the agent's working directory, which
/// picks the project window in an IDE.
pub(crate) fn jump(location: &Location, cwd: &Path) -> anyhow::Result<JumpOutcome> {
    match location {
        Location::Rex { block_id } => return rex::focus(block_id),
        Location::Cmux { workspace_id } => cmux::focus(workspace_id)?,
        Location::Tmux { pane } => tmux::focus(pane)?,
        Location::Zellij {
            session,
            pane_id,
            host_bundle_id,
        } => {
            return zellij::focus(zellij::Target {
                session,
                pane_id,
                host_bundle_id: host_bundle_id.as_deref(),
            });
        }
        Location::JetBrains { bundle_id } => return jetbrains::focus(bundle_id, cwd),
        Location::VsCode { bundle_id } => return vscode::focus(bundle_id, cwd),
        Location::ITerm { tty } => iterm::focus(tty)?,
        Location::Ghostty { tty } => return ghostty::focus(tty),
        Location::Kitty {
            window_id,
            listen_on,
        } => return kitty::focus(window_id, listen_on.as_deref()),
        Location::WezTerm {
            pane_id,
            socket,
            tty,
        } => return wezterm::focus(*pane_id, tty, socket.as_deref()),
        Location::App { bundle_id, .. } => {
            command::activate_app(bundle_id).run_and_wait()?;
            return Ok(JumpOutcome::AppActivated);
        }
        Location::Ambiguous { window_count: 1 } => {
            bail!("can't tell whether the window here runs this session")
        }
        Location::Ambiguous { window_count } => {
            bail!("can't tell which of {window_count} windows here is this session")
        }
        Location::Unknown => bail!("no window found for this session"),
    }
    Ok(JumpOutcome::Focused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_to_an_unknown_location_explains_why() {
        let error = jump(&Location::Unknown, Path::new("/")).expect_err("unknown cannot jump");

        assert_eq!(error.to_string(), "no window found for this session");
    }
}
