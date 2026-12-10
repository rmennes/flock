//! Runs flock on fictional sessions, for trying the UI without live agents and for
//! recording the README screenshots. The sessions have no recorded process start time,
//! so flock refuses to kill them, and their prompt answers go to terminals that do not exist.

use flock::api::{demo, tui};

fn main() -> anyhow::Result<()> {
    tui::run(&mut demo::app())
}
