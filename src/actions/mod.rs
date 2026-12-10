//! Actions on the selected session that leave flock running: opening its directory or pull
//! request, and copying its details to the clipboard.

mod clipboard;
mod copy_target;
mod launch;

use anyhow::Context;

use crate::command_line::CommandLine;

pub(crate) use copy_target::CopyTarget;
pub(crate) use launch::{OpenCommandTemplate, open_in_browser_command};

/// What the event loop should run for an action the user asked for, reported back with
/// [`crate::app::App::finish_action`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRequest {
    pub task: ActionTask,
    pub success_message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionTask {
    Launch(CommandLine),
    Copy(String),
}

impl ActionTask {
    pub fn run(&self) -> anyhow::Result<()> {
        match self {
            Self::Launch(command) => launch::launch_detached(command),
            Self::Copy(text) => clipboard::copy(text).context("copying to the clipboard"),
        }
    }

    pub fn running_message(&self) -> &'static str {
        match self {
            Self::Launch(_) => "opening…",
            Self::Copy(_) => "copying…",
        }
    }

    pub fn failure_prefix(&self) -> &'static str {
        match self {
            Self::Launch(_) => "couldn't open",
            Self::Copy(_) => "couldn't copy",
        }
    }
}
