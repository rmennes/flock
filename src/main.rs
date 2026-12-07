use std::io::{self, Write};

use anyhow::Context;
use clap::Parser;

use flock::app::App;
use flock::provider::{self, Provider};
use flock::tui;

/// See which AI coding agents are running, what they are doing, and which are waiting for you.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Print the current sessions as a JSON array and exit.
    #[arg(long)]
    json: bool,

    /// Quit after a successful jump, for running flock as a popup.
    #[arg(long)]
    exit_on_jump: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut providers = provider::default_providers();
    if cli.json {
        return print_sessions_json(&mut providers);
    }
    let mut app = App::new(providers);
    if cli.exit_on_jump {
        app = app.exit_on_jump();
    }
    tui::run(&mut app)
}

fn print_sessions_json(providers: &mut [Box<dyn Provider>]) -> anyhow::Result<()> {
    let sessions = provider::collect_all(providers)?;
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &sessions).context("writing sessions as JSON")?;
    writeln!(stdout).context("writing sessions as JSON")
}
