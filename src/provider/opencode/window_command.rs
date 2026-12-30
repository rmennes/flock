//! Telling an OpenCode window apart from its servers and one-shot commands by command line.

use std::path::PathBuf;

/// The subcommand that opens a window; every other one serves or runs once.
const WINDOW_SUBCOMMAND: &str = "mini";

const OTHER_SUBCOMMANDS: &[&str] = &[
    "acp",
    "api",
    "auth",
    "debug",
    "machine",
    "mcp",
    "models",
    "pair",
    "plugin",
    "reload",
    "run",
    "serve",
    "service",
    "session",
    "stats",
    "uninstall",
    "update",
    "upgrade",
];

/// Flags after which the process is not a window of the background server: it either talks
/// to another server or only prints something.
const DISQUALIFYING_FLAGS: &[&str] = &[
    "--standalone",
    "--server",
    "--completions",
    "--help",
    "-h",
    "--version",
    "-v",
];

const FLAGS_WITH_VALUE: &[&str] = &[
    "--session",
    "-s",
    "--prompt",
    "-p",
    "--model",
    "-m",
    "--agent",
    "--replay-limit",
    "--log-level",
];

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct WindowCommand {
    pub(super) session_id: Option<String>,
    /// Whether it was started to continue the last session.
    pub(super) is_continuing: bool,
    /// The directory argument, as typed.
    pub(super) directory: Option<PathBuf>,
}

impl WindowCommand {
    /// Reads a command line, program included; `None` when it is not a window.
    pub(super) fn parse(command_line: &[String]) -> Option<Self> {
        let mut command = Self::default();
        let mut may_be_subcommand = true;
        let mut is_forking = false;
        let mut arguments = command_line.iter().skip(1);
        while let Some(argument) = arguments.next() {
            if !argument.starts_with('-') {
                if may_be_subcommand && OTHER_SUBCOMMANDS.contains(&argument.as_str()) {
                    return None;
                }
                if !(may_be_subcommand && argument == WINDOW_SUBCOMMAND) {
                    command.directory = Some(PathBuf::from(argument));
                }
                may_be_subcommand = false;
                continue;
            }
            let (flag, attached_value) = match argument.split_once('=') {
                Some((flag, value)) => (flag, Some(value)),
                None => (argument.as_str(), None),
            };
            if DISQUALIFYING_FLAGS.contains(&flag) {
                return None;
            }
            is_forking |= flag == "--fork";
            if matches!(flag, "--continue" | "-c") {
                command.is_continuing = true;
            }
            if FLAGS_WITH_VALUE.contains(&flag) {
                let value = attached_value.or_else(|| arguments.next().map(String::as_str));
                if matches!(flag, "--session" | "-s") {
                    command.session_id = value.map(str::to_owned);
                }
            }
        }
        // A fork is a new session, which the command line cannot name.
        if is_forking {
            command.session_id = None;
            command.is_continuing = false;
        }
        Some(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Option<WindowCommand> {
        let command_line: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        WindowCommand::parse(&command_line)
    }

    #[test]
    fn a_bare_or_interactive_command_is_a_window() {
        for line in [
            "opencode",
            "/opt/homebrew/bin/opencode",
            "opencode mini",
            "opencode --log-level debug --auto",
        ] {
            assert_eq!(parse(line), Some(WindowCommand::default()), "{line}");
        }
    }

    #[test]
    fn servers_and_one_shot_commands_are_not_windows() {
        for line in [
            "opencode serve --port 4096",
            "opencode run fix",
            "opencode --print-logs service start",
            "opencode session list",
            "opencode --version",
            "opencode --standalone",
            "opencode --server http://example.invalid",
            "opencode --server=http://example.invalid",
        ] {
            assert_eq!(parse(line), None, "{line}");
        }
    }

    #[test]
    fn a_resumed_session_is_named_in_every_flag_spelling() {
        for line in [
            "opencode --session ses_1",
            "opencode -s ses_1",
            "opencode --session=ses_1",
            "opencode mini -s ses_1",
        ] {
            let command = parse(line).expect("a window");

            assert_eq!(command.session_id.as_deref(), Some("ses_1"), "{line}");
        }
    }

    #[test]
    fn continuing_the_last_session_is_recognised() {
        for line in ["opencode --continue", "opencode -c", "opencode mini -c"] {
            let command = parse(line).expect("a window");

            assert!(command.is_continuing, "{line}");
        }
    }

    #[test]
    fn a_flag_value_of_the_minimal_interface_is_not_a_directory() {
        for line in [
            "opencode mini --model fake/fake-model",
            "opencode mini -m fake/fake-model",
            "opencode mini --agent build",
            "opencode mini --replay-limit 50 --no-replay",
        ] {
            assert_eq!(parse(line), Some(WindowCommand::default()), "{line}");
        }
    }

    #[test]
    fn a_forking_window_neither_names_nor_continues_a_session() {
        for line in [
            "opencode mini --session ses_1 --fork",
            "opencode mini --fork -c",
        ] {
            assert_eq!(parse(line), Some(WindowCommand::default()), "{line}");
        }
    }

    #[test]
    fn a_positional_argument_is_the_directory_and_a_flag_value_is_not() {
        let command = parse("opencode --prompt run ../webapp").expect("a window");

        assert_eq!(command.directory, Some(PathBuf::from("../webapp")));
    }
}
