use std::io::{self, Write};
use std::process::{Command, Stdio};

use anyhow::{Context, bail};

use super::Notification;

const BELL: &[u8] = b"\x07";

/// How a notification reaches the user. Cloneable so each delivery can run on its own thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    bell: bool,
    command_template: Vec<String>,
}

impl Delivery {
    /// An empty `command` selects the platform's default notifier.
    pub fn new(bell: bool, command: &str) -> anyhow::Result<Self> {
        Ok(Self {
            bell,
            command_template: split_command(command)?,
        })
    }

    pub fn deliver(&self, notification: &Notification) -> anyhow::Result<()> {
        if self.bell {
            ring_bell()?;
        }
        let argv = self.argv_for(notification)?;
        run(&argv)
    }

    fn argv_for(&self, notification: &Notification) -> anyhow::Result<Vec<String>> {
        if self.command_template.is_empty() {
            return default_argv(notification);
        }
        Ok(self
            .command_template
            .iter()
            .map(|argument| substitute_placeholders(argument, notification))
            .collect())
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

fn substitute_placeholders(argument: &str, notification: &Notification) -> String {
    argument
        .replace("{name}", &notification.name)
        .replace("{state}", &notification.state)
        .replace("{count}", &notification.count.to_string())
}

fn default_argv(notification: &Notification) -> anyhow::Result<Vec<String>> {
    if cfg!(target_os = "macos") {
        return Ok(vec![
            "osascript".to_owned(),
            "-e".to_owned(),
            "on run argv".to_owned(),
            "-e".to_owned(),
            "display notification (item 2 of argv) with title (item 1 of argv)".to_owned(),
            "-e".to_owned(),
            "end run".to_owned(),
            "--".to_owned(),
            notification.title.clone(),
            notification.body.clone(),
        ]);
    }
    if cfg!(target_os = "linux") {
        return Ok(vec![
            "notify-send".to_owned(),
            "--".to_owned(),
            notification.title.clone(),
            notification.body.clone(),
        ]);
    }
    bail!("no default notifier on this platform; set `notify.command`")
}

fn ring_bell() -> anyhow::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(BELL)
        .context("ringing the terminal bell")?;
    stdout.flush().context("ringing the terminal bell")
}

fn run(argv: &[String]) -> anyhow::Result<()> {
    let (program, arguments) = argv
        .split_first()
        .context("the notification command is empty")?;
    let output = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("running notification command `{program}`"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    bail!(
        "notification command `{program}` failed ({}): {}",
        output.status,
        stderr.trim()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notification(name: &str) -> Notification {
        Notification {
            title: "flock: x".to_owned(),
            body: "x needs permission".to_owned(),
            name: name.to_owned(),
            state: "needs permission".to_owned(),
            count: 1,
        }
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
    fn placeholders_are_substituted_per_argument() {
        let delivery = Delivery::new(false, "say {name} {state} {count}").expect("valid");

        let argv = delivery.argv_for(&notification("webapp")).expect("argv");

        assert_eq!(argv, ["say", "webapp", "needs permission", "1"]);
    }

    #[test]
    fn a_session_name_with_shell_syntax_stays_one_literal_argument() {
        let delivery = Delivery::new(false, "say {name}").expect("valid");

        let argv = delivery
            .argv_for(&notification("a; rm -rf ~ 'b'"))
            .expect("argv");

        assert_eq!(argv, ["say", "a; rm -rf ~ 'b'"]);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn an_empty_command_uses_the_platform_notifier_with_title_and_body_as_arguments() {
        let delivery = Delivery::new(false, "").expect("valid");

        let argv = delivery.argv_for(&notification("a")).expect("argv");

        assert_eq!(argv[argv.len() - 2], "flock: x");
        assert_eq!(argv[argv.len() - 1], "x needs permission");
    }

    #[test]
    fn a_failing_command_reports_its_exit_status() {
        let error = run(&["false".to_owned()]).expect_err("fails");

        assert!(format!("{error:#}").contains("failed"), "{error:#}");
    }

    #[test]
    fn a_missing_program_reports_its_name() {
        let error = run(&["flock-no-such-program".to_owned()]).expect_err("fails");

        assert!(
            format!("{error:#}").contains("flock-no-such-program"),
            "{error:#}"
        );
    }

    fn written_by(directory: &std::path::Path) -> (String, std::path::PathBuf) {
        let target = directory.join("delivered");
        let command = format!(
            "sh -c 'printf \"%s|%s\" \"$0\" \"$1\" > {}' {{name}} {{state}}",
            target.display()
        );
        (command, target)
    }

    #[test]
    fn delivering_runs_the_command_with_each_placeholder_in_its_own_argument() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (command, target) = written_by(directory.path());
        let delivery = Delivery::new(false, &command).expect("valid");

        delivery
            .deliver(&notification("web app"))
            .expect("delivers");

        assert_eq!(
            std::fs::read_to_string(target).expect("read"),
            "web app|needs permission"
        );
    }

    #[test]
    fn delivering_with_the_bell_still_runs_the_command() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (command, target) = written_by(directory.path());
        let delivery = Delivery::new(true, &command).expect("valid");

        delivery.deliver(&notification("web")).expect("delivers");

        assert!(target.is_file());
    }

    #[test]
    fn delivering_surfaces_the_failure_of_the_command() {
        let delivery = Delivery::new(false, "sh -c 'echo no display >&2; exit 4'").expect("valid");

        let error = delivery
            .deliver(&notification("web"))
            .expect_err("command fails");

        let message = format!("{error:#}");
        assert!(message.contains("`sh` failed"), "{message}");
        assert!(message.contains("no display"), "{message}");
    }

    #[test]
    fn delivering_surfaces_a_command_that_does_not_exist() {
        let delivery = Delivery::new(false, "flock-no-such-program {name}").expect("valid");

        let error = delivery
            .deliver(&notification("web"))
            .expect_err("program is missing");

        assert!(
            format!("{error:#}").contains("flock-no-such-program"),
            "{error:#}"
        );
    }

    #[test]
    fn running_without_a_program_is_an_error() {
        let error = run(&[]).expect_err("nothing to run");

        assert_eq!(error.to_string(), "the notification command is empty");
    }

    #[test]
    fn a_succeeding_command_is_ok() {
        assert!(run(&["true".to_owned()]).is_ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_default_notifier_on_macos_passes_title_and_body_after_the_script() {
        let argv = default_argv(&notification("web")).expect("argv");

        assert_eq!(
            argv,
            [
                "osascript",
                "-e",
                "on run argv",
                "-e",
                "display notification (item 2 of argv) with title (item 1 of argv)",
                "-e",
                "end run",
                "--",
                "flock: x",
                "x needs permission",
            ]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_default_notifier_on_linux_passes_title_and_body_after_a_separator() {
        let argv = default_argv(&notification("web")).expect("argv");

        assert_eq!(
            argv,
            ["notify-send", "--", "flock: x", "x needs permission"]
        );
    }
}
