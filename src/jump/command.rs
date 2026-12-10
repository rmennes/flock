use std::fmt;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, bail};

/// An external command an adapter runs, kept as data so adapters can be tested by
/// comparing the commands they would run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub program: String,
    pub args: Vec<String>,
}

/// The host platform, an input so both branches of platform-specific steps are testable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Other,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Other
        }
    }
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
        }
    }

    /// `open -b <bundle_id>`: brings the app to the front, launching it if needed.
    pub fn activate_app(bundle_id: &str) -> Self {
        Self::new("open", ["-b", bundle_id])
    }

    /// Activates the app on macOS. Elsewhere there is no `open -b`, and the CLI focus
    /// commands that precede it have already done the useful work, so the step is skipped.
    pub fn activate_app_on(bundle_id: &str, platform: Platform) -> Option<Self> {
        match platform {
            Platform::MacOs => Some(Self::activate_app(bundle_id)),
            Platform::Other => None,
        }
    }

    /// `open -b <bundle_id> <path>`: hands `path` to the app, which brings its window forward.
    pub fn open_in_app(bundle_id: &str, path: &Path) -> Self {
        Self::new(
            "open",
            [
                "-b".to_string(),
                bundle_id.to_string(),
                path.display().to_string(),
            ],
        )
    }

    /// Runs the command and returns its stdout, failing when it exits non-zero.
    pub fn run(&self) -> anyhow::Result<String> {
        let output = Command::new(&self.program)
            .args(&self.args)
            .output()
            .with_context(|| format!("running {}", self.program_name()))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "{} failed ({}): {}",
                self.program_name(),
                output.status,
                stderr.trim()
            );
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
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

pub(super) fn run_all(commands: &[CommandLine]) -> anyhow::Result<()> {
    for command in commands {
        command.run()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_returns_stdout() {
        let output = CommandLine::new("sh", ["-c", "echo FOUND"])
            .run()
            .expect("command succeeds");

        assert_eq!(output, "FOUND\n");
    }

    #[test]
    fn run_reports_the_program_and_its_stderr_on_failure() {
        let error = CommandLine::new("/bin/sh", ["-c", "echo 'no such pane' >&2; exit 3"])
            .run()
            .expect_err("command fails");

        assert_eq!(
            error.to_string(),
            "sh failed (exit status: 3): no such pane"
        );
    }

    #[test]
    fn run_reports_a_missing_program() {
        let error = CommandLine::new("/nonexistent/flock-test-program", Vec::<String>::new())
            .run()
            .expect_err("program is missing");

        assert_eq!(error.to_string(), "running flock-test-program");
    }

    #[test]
    fn activate_app_on_macos_runs_open() {
        assert_eq!(
            CommandLine::activate_app_on("com.example.app", Platform::MacOs),
            Some(CommandLine::new("open", ["-b", "com.example.app"]))
        );
    }

    #[test]
    fn activate_app_on_other_platforms_is_skipped() {
        assert_eq!(
            CommandLine::activate_app_on("com.example.app", Platform::Other),
            None
        );
    }

    #[test]
    fn display_joins_program_and_arguments() {
        assert_eq!(
            CommandLine::activate_app("com.example.app").to_string(),
            "open -b com.example.app"
        );
    }
}
