use std::io::{self, Write};

use anyhow::Context;
use clap::Parser;

use flock::app::{App, ViewMode};
use flock::config::{self, Config};
use flock::cost_ledger;
use flock::marks::{self, MarksStore};
use flock::notify::Notifier;
use flock::provider::{self, Provider};
use flock::seen;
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

    /// Start in this view (flat, tree, project or host) instead of the config file's.
    #[arg(long, value_parser = config::parse_view)]
    view: Option<ViewMode>,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut providers = provider::default_providers();
    if cli.json {
        return print_sessions_json(&mut providers);
    }
    let config = config::load()?;
    let mut app = App::new(providers)
        .with_view(starting_view(&cli, &config))
        .with_sort_order(config.sort_order())
        .with_enabled_columns(config.columns)
        .with_panel_visibility(config.panels)
        .with_approval_from_dashboard(config.allow_from_dashboard)
        .track_marks(marks::state_path())
        .with_open_command(config.open_command)
        .with_history_window(config.history);
    if config.track_unread {
        app = app.track_unread(seen::state_path());
    }
    if config.track_cost {
        app = app.track_cost(cost_ledger::state_path());
    }
    if config.notify.enabled {
        app = app.with_notifier(Notifier::new(&config.notify).context("setting up notifications")?);
    }
    if cli.exit_on_jump {
        app = app.exit_on_jump();
    }
    tui::run(&mut app)
}

fn starting_view(cli: &Cli, config: &Config) -> ViewMode {
    cli.view.unwrap_or(config.view)
}

fn print_sessions_json(providers: &mut [Box<dyn Provider>]) -> anyhow::Result<()> {
    let mut sessions = provider::collect_all(providers)?;
    if let Some(marks_path) = marks::state_path() {
        MarksStore::load(marks_path)?.apply_nicknames(&mut sessions);
    }
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &sessions).context("writing sessions as JSON")?;
    writeln!(stdout).context("writing sessions as JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_flag_takes_a_view_name() {
        let cli = Cli::try_parse_from(["flock", "--view", "host"]).expect("valid flag");

        assert_eq!(cli.view, Some(ViewMode::Host));
    }

    #[test]
    fn an_unknown_view_flag_is_rejected_with_the_choices() {
        let error = Cli::try_parse_from(["flock", "--view", "forest"])
            .err()
            .expect("invalid flag");

        assert!(
            error.to_string().contains("flat, tree, project, host"),
            "{error}"
        );
    }

    fn configured_for(view: ViewMode) -> Config {
        Config {
            view,
            ..Config::default()
        }
    }

    #[test]
    fn the_view_flag_overrides_the_config_file() {
        let cli = Cli::try_parse_from(["flock", "--view", "flat"]).expect("valid flag");

        assert_eq!(
            starting_view(&cli, &configured_for(ViewMode::Project)),
            ViewMode::Flat
        );
    }

    #[test]
    fn without_the_flag_the_config_view_applies() {
        let cli = Cli::try_parse_from(["flock"]).expect("no flags");

        assert_eq!(
            starting_view(&cli, &configured_for(ViewMode::Project)),
            ViewMode::Project
        );
    }
}
