//! Prints where every live Claude Code session's window is, for checking `flock::jump`
//! by hand. `--jump <pid>` also brings that session's window to the front.
//!
//! cargo run --example locate [-- --jump <pid>]

#![expect(
    clippy::print_stdout,
    reason = "a command-line tool whose output is its result"
)]

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, bail};
use clap::Parser;
use serde::Deserialize;

use flock::jump::{self, LiveProcessTable};

#[derive(Parser)]
struct Cli {
    /// Jump to the session with this pid after listing.
    #[arg(long)]
    jump: Option<u32>,
}

#[derive(Deserialize)]
struct SessionFile {
    pid: u32,
    cwd: PathBuf,
    #[serde(default)]
    entrypoint: String,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let sessions = read_session_files()?;
    let mut processes = LiveProcessTable::new()?;
    for session in &sessions {
        let location = jump::locate_in(&mut processes, session.pid)?;
        println!(
            "{:>6}  {:<8}  {}  {}",
            session.pid,
            session.entrypoint,
            serde_json::to_string(&location)?,
            session.cwd.display()
        );
    }
    let Some(pid) = cli.jump else {
        return Ok(());
    };
    let Some(session) = sessions.iter().find(|session| session.pid == pid) else {
        bail!("no live session with pid {pid}");
    };
    let location = jump::locate_in(&mut processes, pid)?;
    let outcome = jump::jump(&location, &session.cwd)?;
    println!("jumped to {pid}: {outcome:?}");
    Ok(())
}

fn read_session_files() -> anyhow::Result<Vec<SessionFile>> {
    let directory = dirs::home_dir()
        .context("finding the home directory")?
        .join(".claude/sessions");
    let mut sessions = Vec::new();
    for entry in
        fs::read_dir(&directory).with_context(|| format!("reading {}", directory.display()))?
    {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let contents =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let session: SessionFile = serde_json::from_str(&contents)
            .with_context(|| format!("parsing {}", path.display()))?;
        sessions.push(session);
    }
    sessions.sort_by_key(|session| session.pid);
    Ok(sessions)
}
