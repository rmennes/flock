use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;

use lek::api::config::{self, Config};
use lek::api::{App, MarksStore, Provider, ViewMode};
use lek::api::{marks, provider, tui};

/// See which AI coding agents are running, what they are doing, and which are waiting for you.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Print the current sessions as a JSON array and exit.
    #[arg(long)]
    json: bool,

    /// Quit after a successful jump, for running lek as a popup.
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
    let mut app = App::new(providers).track_marks(marks::state_path());
    app.apply_config(&starting_config(&cli, config));
    if cli.exit_on_jump {
        app = app.exit_on_jump();
    }
    tui::run(&mut app)
}

fn starting_config(cli: &Cli, config: Config) -> Config {
    Config {
        view: cli.view.unwrap_or(config.view),
        ..config
    }
}

fn print_sessions_json(providers: &mut [Box<dyn Provider>]) -> anyhow::Result<()> {
    write_sessions_json(providers, marks::state_path(), &mut io::stdout().lock())
}

/// Writes what the answering providers list, then fails if any did not answer, so that a
/// script never takes a partial list for a complete one.
fn write_sessions_json(
    providers: &mut [Box<dyn Provider>],
    marks_path: Option<PathBuf>,
    output: &mut impl Write,
) -> anyhow::Result<()> {
    let mut collection = provider::collect_all(providers);
    if !collection.is_total_failure() {
        if let Some(marks_path) = marks_path {
            let marks = MarksStore::load(marks_path).map_err(|error| {
                match collection.failure_summary() {
                    Some(failures) => anyhow::anyhow!("{failures}; {error:#}"),
                    None => error,
                }
            })?;
            marks.apply_nicknames(&mut collection.sessions);
        }
        serde_json::to_writer_pretty(&mut *output, &collection.sessions)
            .context("writing sessions as JSON")?;
        writeln!(output).context("writing sessions as JSON")?;
    }
    match collection.failure_summary() {
        Some(summary) => Err(anyhow::anyhow!(summary)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lek::api::Session;

    #[test]
    fn the_view_flag_takes_a_view_name() {
        let cli = Cli::try_parse_from(["lek", "--view", "host"]).expect("valid flag");

        assert_eq!(cli.view, Some(ViewMode::Host));
    }

    #[test]
    fn an_unknown_view_flag_is_rejected_with_the_choices() {
        let error = Cli::try_parse_from(["lek", "--view", "forest"])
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
        let cli = Cli::try_parse_from(["lek", "--view", "flat"]).expect("valid flag");

        let config = starting_config(&cli, configured_for(ViewMode::Project));

        assert_eq!(config.view, ViewMode::Flat);
    }

    #[test]
    fn without_the_flag_the_config_view_applies() {
        let cli = Cli::try_parse_from(["lek"]).expect("no flags");

        let config = starting_config(&cli, configured_for(ViewMode::Project));

        assert_eq!(config.view, ViewMode::Project);
    }

    struct ScriptedProvider(Result<Vec<Session>, &'static str>);

    impl Provider for ScriptedProvider {
        fn name(&self) -> &'static str {
            "scripted"
        }

        fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
            self.0.clone().map_err(anyhow::Error::msg)
        }
    }

    fn json_written(providers: Vec<ScriptedProvider>) -> (anyhow::Result<()>, String) {
        let mut providers: Vec<Box<dyn Provider>> = providers
            .into_iter()
            .map(|provider| Box::new(provider) as Box<dyn Provider>)
            .collect();
        let mut output = Vec::new();
        let result = write_sessions_json(&mut providers, None, &mut output);
        (result, String::from_utf8(output).expect("JSON is UTF-8"))
    }

    #[test]
    fn json_lists_the_other_sessions_and_fails_when_a_provider_fails() {
        let session = Session {
            name: "healthy".into(),
            ..Session::default()
        };

        let (result, output) = json_written(vec![
            ScriptedProvider(Err("server unreachable")),
            ScriptedProvider(Ok(vec![session])),
        ]);

        assert!(output.contains("\"healthy\""), "{output}");
        let error = result.expect_err("the list is partial");
        assert_eq!(
            error.to_string(),
            "collecting scripted sessions: server unreachable"
        );
    }

    #[test]
    fn json_writes_nothing_when_every_provider_fails() {
        let (result, output) = json_written(vec![ScriptedProvider(Err("server unreachable"))]);

        assert_eq!(output, "");
        assert!(result.is_err());
    }

    #[test]
    fn json_names_the_failed_provider_when_the_marks_file_is_unreadable_too() {
        let directory = tempfile::tempdir().expect("temp dir");
        let marks_path = directory.path().join("marks.json");
        std::fs::write(&marks_path, "not json").expect("marks file written");
        let mut providers: Vec<Box<dyn Provider>> = vec![
            Box::new(ScriptedProvider(Err("server unreachable"))),
            Box::new(ScriptedProvider(Ok(Vec::new()))),
        ];

        let result = write_sessions_json(&mut providers, Some(marks_path), &mut Vec::new());

        let message = result.expect_err("both fail").to_string();
        assert!(message.contains("server unreachable"), "{message}");
        assert!(message.contains("marks.json"), "{message}");
    }
}
