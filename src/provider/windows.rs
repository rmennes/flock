//! The terminal windows an agent runs in, for agents whose sessions live in a shared server
//! rather than in the window's own process.

use std::path::PathBuf;

use crate::model::{Location, SessionProcess};

/// A running process of an agent and where to find it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentWindow {
    pub process: SessionProcess,
    /// The process's working directory.
    pub directory: PathBuf,
    /// The command line, program included.
    pub arguments: Vec<String>,
    pub location: Location,
}

pub(crate) trait WindowLister: Send {
    /// Every process of the current user running `program`, servers and one-shot commands
    /// included; the caller knows which command lines are windows.
    fn windows_of(&mut self, program: &str) -> anyhow::Result<Vec<AgentWindow>>;
}
