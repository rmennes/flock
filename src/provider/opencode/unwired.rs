//! Stand-ins until the real server client and window lister are wired in.

use crate::provider::windows::{AgentWindow, WindowLister};

use super::server::{OpenCodeServer, Snapshot};

struct NoServer;

impl OpenCodeServer for NoServer {
    fn snapshot(&mut self) -> anyhow::Result<Option<Snapshot>> {
        Ok(None)
    }
}

struct NoWindows;

impl WindowLister for NoWindows {
    fn windows_of(&mut self, _program: &str) -> anyhow::Result<Vec<AgentWindow>> {
        Ok(Vec::new())
    }
}

pub(super) fn connect_server() -> Box<dyn OpenCodeServer> {
    Box::new(NoServer)
}

pub(super) fn window_lister() -> Box<dyn WindowLister> {
    Box::new(NoWindows)
}
