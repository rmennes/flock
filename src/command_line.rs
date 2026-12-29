use std::fmt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus};

use anyhow::{Context, bail};

/// An external command, kept as data so callers can be tested by comparing the commands
/// they would run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub program: String,
    pub args: Vec<String>,
    /// Variables set on top of the inherited environment.
    pub env: Vec<(String, String)>,
}

impl CommandLine {
    pub fn new<I, S>(program: impl Into<String>, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            env: Vec::new(),
        }
    }

    pub fn with_env(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    /// Runs the command to completion, failing when it exits non-zero.
    pub fn run_and_wait(&self) -> anyhow::Result<()> {
        self.run_for_stdout().map(drop)
    }

    /// Runs the command and returns its stdout, failing when it exits non-zero.
    pub fn run_for_stdout(&self) -> anyhow::Result<String> {
        let output = self
            .std_command()
            .output()
            .with_context(|| self.spawn_failure())?;
        if !output.status.success() {
            return Err(self.status_error(output.status, &String::from_utf8_lossy(&output.stderr)));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Starts the command, letting `configure` set up its standard streams first.
    pub fn spawn_with(&self, configure: impl FnOnce(&mut Command)) -> anyhow::Result<Child> {
        let mut command = self.std_command();
        configure(&mut command);
        command.spawn().with_context(|| self.spawn_failure())
    }

    pub fn status_error(&self, status: ExitStatus, stderr: &str) -> anyhow::Error {
        anyhow::anyhow!(
            "{} failed ({status}): {}",
            self.program_name(),
            stderr.trim()
        )
    }

    fn std_command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        command.envs(self.env.iter().map(|(name, value)| (name, value)));
        command
    }

    fn spawn_failure(&self) -> String {
        format!("running {}", self.program)
    }

    fn program_name(&self) -> String {
        Path::new(&self.program).file_name().map_or_else(
            || self.program.clone(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

impl fmt::Display for CommandLine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.program)?;
        for arg in &self.args {
            write!(formatter, " {arg}")?;
        }
        Ok(())
    }
}

/// Splits on whitespace, honouring single and double quotes. No shell is involved, so a
/// session name substituted later can never be interpreted as syntax.
pub(crate) fn split_command(command: &str) -> anyhow::Result<Vec<String>> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut has_argument = false;
    let mut open_quote: Option<char> = None;
    for character in command.chars() {
        match (open_quote, character) {
            (Some(quote), character) if character == quote => open_quote = None,
            (Some(_), character) => current.push(character),
            (None, '\'' | '"') => {
                open_quote = Some(character);
                has_argument = true;
            }
            (None, character) if character.is_whitespace() => {
                if has_argument {
                    arguments.push(std::mem::take(&mut current));
                    has_argument = false;
                }
            }
            (None, character) => {
                current.push(character);
                has_argument = true;
            }
        }
    }
    if open_quote.is_some() {
        bail!("unterminated quote in {command:?}");
    }
    if has_argument {
        arguments.push(current);
    }
    Ok(arguments)
}

/// The inverse of [`split_command`]: quotes every argument that would not survive splitting.
pub(crate) fn join_command(arguments: &[String]) -> String {
    arguments
        .iter()
        .map(|argument| quote_argument(argument))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_argument(argument: &str) -> String {
    let is_plain = !argument.is_empty()
        && !argument
            .chars()
            .any(|character| character.is_whitespace() || matches!(character, '\'' | '"'));
    if is_plain {
        return argument.to_owned();
    }
    // split_command has no escapes, so a single quote is spliced in as a double-quoted one.
    let quoted_pieces: Vec<String> = argument
        .split('\'')
        .map(|piece| format!("'{piece}'"))
        .collect();
    quoted_pieces.join("\"'\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_for_stdout_returns_stdout() {
        let output = CommandLine::new("sh", ["-c", "echo FOUND"])
            .run_for_stdout()
            .expect("command succeeds");

        assert_eq!(output, "FOUND\n");
    }

    #[test]
    fn added_variables_reach_the_command() {
        let output = CommandLine::new("sh", ["-c", "echo \"$FLOCK_TEST_SOCKET\""])
            .with_env("FLOCK_TEST_SOCKET", "/run/a=b")
            .run_for_stdout()
            .expect("command succeeds");

        assert_eq!(output, "/run/a=b\n");
    }

    #[test]
    fn run_and_wait_reports_the_program_and_its_stderr_on_failure() {
        let error = CommandLine::new("/bin/sh", ["-c", "echo 'no such pane' >&2; exit 3"])
            .run_and_wait()
            .expect_err("command fails");

        assert_eq!(
            error.to_string(),
            "sh failed (exit status: 3): no such pane"
        );
    }

    #[test]
    fn run_and_wait_reports_a_missing_program() {
        let error = CommandLine::new("/nonexistent/flock-test-program", Vec::<String>::new())
            .run_and_wait()
            .expect_err("program is missing");

        assert_eq!(error.to_string(), "running /nonexistent/flock-test-program");
    }

    #[test]
    fn display_joins_program_and_arguments() {
        assert_eq!(
            CommandLine::new("open", ["-b", "com.example.app"]).to_string(),
            "open -b com.example.app"
        );
    }

    #[test]
    fn splitting_honours_quotes_and_collapses_whitespace() {
        let arguments = split_command("say  -v 'Good News'  \"{name} waits\"").expect("splits");

        assert_eq!(arguments, ["say", "-v", "Good News", "{name} waits"]);
    }

    #[test]
    fn splitting_keeps_an_empty_quoted_argument() {
        assert_eq!(split_command("echo ''").expect("splits"), ["echo", ""]);
    }

    #[test]
    fn an_empty_command_splits_into_nothing() {
        assert!(split_command("  ").expect("splits").is_empty());
    }

    #[test]
    fn an_unterminated_quote_is_rejected() {
        let message = split_command("say 'oops")
            .expect_err("rejected")
            .to_string();

        assert!(message.contains("unterminated quote"), "{message}");
    }

    #[test]
    fn joining_then_splitting_returns_the_same_arguments() {
        let samples: [&[&str]; 5] = [
            &["say", "{name}"],
            &["say", "-v", "Good News", ""],
            &["it's", "say \"hi\"", "both ' and \""],
            &["'", "\"", "''"],
            &[],
        ];
        for sample in samples {
            let arguments: Vec<String> = sample.iter().map(|&word| word.to_owned()).collect();

            let line = join_command(&arguments);

            assert_eq!(split_command(&line).expect("splits"), arguments, "{line}");
        }
    }

    #[test]
    fn joining_leaves_plain_arguments_unquoted() {
        let arguments = ["open".to_owned(), "--dir={dir}".to_owned()];

        assert_eq!(join_command(&arguments), "open --dir={dir}");
    }
}
