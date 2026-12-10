//! Finding the window an agent runs in, and bringing it to the front.

mod cmux;
mod command;
mod iterm;
mod jetbrains;
mod locate;
mod prompt_key;
mod rex;
mod tmux;

use std::path::Path;

use anyhow::bail;

pub use command::CommandLine;
pub use locate::{Environment, LiveProcessTable, ProcessTable, locate_in};
pub use prompt_key::{PromptKey, send_prompt_key, supports_prompt_keys};

use crate::model::Location;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpOutcome {
    /// The agent's own pane, tab or project window is in front.
    Focused,
    /// The agent's pane has focus, but its tab may be hidden until the user acts on the hint.
    FocusedWithHint(&'static str),
    /// Only the hosting app came forward; its windows are as the user left them.
    AppActivated,
}

/// Locates the agent running as `pid` by reading the live process table.
pub fn locate(pid: u32) -> anyhow::Result<Location> {
    locate_in(&mut LiveProcessTable::new()?, pid)
}

/// Brings `location` to the front. `cwd` is the agent's working directory, which
/// picks the project window in an IDE.
pub fn jump(location: &Location, cwd: &Path) -> anyhow::Result<JumpOutcome> {
    match location {
        Location::Rex { block_id } => return rex::focus(block_id),
        Location::Cmux { workspace_id } => cmux::focus(workspace_id)?,
        Location::Tmux { pane } => tmux::focus(pane)?,
        Location::JetBrains { bundle_id } => return jetbrains::focus(bundle_id, cwd),
        Location::ITerm { tty } => iterm::focus(tty)?,
        Location::App { bundle_id, .. } => {
            CommandLine::activate_app(bundle_id).run()?;
            return Ok(JumpOutcome::AppActivated);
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
