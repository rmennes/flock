use std::path::Path;
use std::process::Stdio;
use std::thread;

use anyhow::bail;

use crate::command_line::{CommandLine, join_command, split_command};

const DIRECTORY_PLACEHOLDER: &str = "{dir}";

/// The configured command for opening a session's directory, split into arguments up front
/// so a path can only ever land inside one argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCommandTemplate {
    arguments: Vec<String>,
}

impl OpenCommandTemplate {
    /// Splits `template` like `[notify] command` does; some argument must contain `{dir}`.
    pub fn parse(template: &str) -> anyhow::Result<Self> {
        let arguments = split_command(template)?;
        if !arguments
            .iter()
            .any(|argument| argument.contains(DIRECTORY_PLACEHOLDER))
        {
            bail!(
                "expected a command containing {DIRECTORY_PLACEHOLDER}, such as `goland {DIRECTORY_PLACEHOLDER}`"
            );
        }
        Ok(Self { arguments })
    }

    /// A line that [`OpenCommandTemplate::parse`] reads back into this template.
    pub fn to_line(&self) -> String {
        join_command(&self.arguments)
    }

    pub fn command_for(&self, directory: &Path) -> CommandLine {
        let directory = directory.display().to_string();
        let mut arguments = self
            .arguments
            .iter()
            .map(|argument| argument.replace(DIRECTORY_PLACEHOLDER, &directory));
        let program = arguments.next().unwrap_or_default();
        CommandLine::new(program, arguments)
    }
}

/// Only web URLs are handed to the opener, so a value starting with `-` can never act as an
/// option.
pub(crate) fn open_in_browser_command(url: &str) -> anyhow::Result<CommandLine> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        bail!("not a web URL: {url}");
    }
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Ok(CommandLine::new(opener, [url]))
}

/// Starts the command without a shell and without waiting for it, with no access to the
/// terminal flock draws on.
pub(super) fn launch_detached(command: &CommandLine) -> anyhow::Result<()> {
    let mut child = command.spawn_with(|process| {
        process
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    })?;
    // Reaps the child so it does not stay a zombie; its exit status does not matter.
    thread::spawn(move || drop(child.wait()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_directory_replaces_the_placeholder_inside_one_argument() {
        let template = OpenCommandTemplate::parse("code --folder-uri={dir} --reuse-window")
            .expect("valid template");

        let command = template.command_for(Path::new("/work/my project"));

        assert_eq!(
            command,
            CommandLine::new("code", ["--folder-uri=/work/my project", "--reuse-window"])
        );
    }

    #[test]
    fn shell_syntax_in_the_directory_stays_inside_its_argument() {
        let template = OpenCommandTemplate::parse("goland {dir}").expect("valid template");

        let command = template.command_for(Path::new("/tmp/$(rm -rf ~); echo"));

        assert_eq!(
            command,
            CommandLine::new("goland", ["/tmp/$(rm -rf ~); echo"])
        );
    }

    #[test]
    fn quotes_group_words_into_one_argument() {
        let template = OpenCommandTemplate::parse("code '--user-data-dir=/a b' {dir}")
            .expect("valid template");

        let command = template.command_for(Path::new("/work/app"));

        assert_eq!(
            command,
            CommandLine::new("code", ["--user-data-dir=/a b", "/work/app"])
        );
    }

    #[test]
    fn the_placeholder_is_substituted_inside_a_quoted_argument() {
        let template =
            OpenCommandTemplate::parse("code \"--folder={dir}\" --reuse-window").expect("valid");

        let command = template.command_for(Path::new("/work/my project"));

        assert_eq!(
            command,
            CommandLine::new("code", ["--folder=/work/my project", "--reuse-window"])
        );
    }

    #[test]
    fn an_unquoted_template_splits_on_whitespace_as_before() {
        let template = OpenCommandTemplate::parse("  open  -a   Editor {dir} ").expect("valid");

        let command = template.command_for(Path::new("/work/app"));

        assert_eq!(
            command,
            CommandLine::new("open", ["-a", "Editor", "/work/app"])
        );
    }

    #[test]
    fn an_unterminated_quote_is_rejected() {
        let error = OpenCommandTemplate::parse("code 'oops {dir}").expect_err("unterminated");

        assert!(error.to_string().contains("unterminated quote"), "{error}");
    }

    #[test]
    fn a_template_without_the_placeholder_is_rejected() {
        let error = OpenCommandTemplate::parse("goland .").expect_err("no placeholder");

        assert!(error.to_string().contains("{dir}"), "{error}");
    }

    #[test]
    fn web_urls_open_with_the_platform_opener() {
        let command = open_in_browser_command("https://github.com/acme/app/pull/1")
            .expect("web URL is accepted");

        assert_eq!(command.args, ["https://github.com/acme/app/pull/1"]);
    }

    #[test]
    fn a_url_that_could_pass_as_an_option_is_rejected() {
        let error = open_in_browser_command("--help").expect_err("not a web URL");

        assert_eq!(error.to_string(), "not a web URL: --help");
    }

    #[test]
    fn launching_a_missing_program_reports_it() {
        let error = launch_detached(&CommandLine::new(
            "/nonexistent/flock-test-program",
            Vec::<String>::new(),
        ))
        .expect_err("program is missing");

        assert_eq!(error.to_string(), "running /nonexistent/flock-test-program");
    }

    #[test]
    fn launching_a_program_returns_without_waiting_for_it() {
        let command = CommandLine::new("sh", ["-c", "sleep 0.1"]);

        launch_detached(&command).expect("program starts");
    }

    #[test]
    fn a_template_with_spaces_and_quotes_round_trips_through_its_line() {
        let template = OpenCommandTemplate::parse("code '--user-data-dir=/a b' \"it's {dir}\"")
            .expect("valid");

        let reparsed = OpenCommandTemplate::parse(&template.to_line()).expect("valid");

        assert_eq!(reparsed, template);
    }
}
