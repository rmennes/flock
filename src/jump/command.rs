use std::path::Path;

use crate::command_line::CommandLine;

/// The host platform, an input so both branches of platform-specific steps are testable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Platform {
    MacOs,
    Other,
}

impl Platform {
    pub(super) const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Other
        }
    }
}

/// `open -b <bundle_id>`: brings the app to the front, launching it if needed.
pub(super) fn activate_app(bundle_id: &str) -> CommandLine {
    CommandLine::new("open", ["-b", bundle_id])
}

/// Activates the app on macOS. Elsewhere there is no `open -b`, and the CLI focus
/// commands that precede it have already done the useful work, so the step is skipped.
pub(super) fn activate_app_on(bundle_id: &str, platform: Platform) -> Option<CommandLine> {
    match platform {
        Platform::MacOs => Some(activate_app(bundle_id)),
        Platform::Other => None,
    }
}

/// `open -b <bundle_id> <path>`: hands `path` to the app, which brings its window forward.
pub(super) fn open_in_app(bundle_id: &str, path: &Path) -> CommandLine {
    CommandLine::new(
        "open",
        [
            "-b".to_string(),
            bundle_id.to_string(),
            path.display().to_string(),
        ],
    )
}

pub(super) fn run_all(commands: &[CommandLine]) -> anyhow::Result<()> {
    commands.iter().try_for_each(CommandLine::run_and_wait)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activate_app_on_macos_runs_open() {
        assert_eq!(
            activate_app_on("com.example.app", Platform::MacOs),
            Some(CommandLine::new("open", ["-b", "com.example.app"]))
        );
    }

    #[test]
    fn activate_app_on_other_platforms_is_skipped() {
        assert_eq!(activate_app_on("com.example.app", Platform::Other), None);
    }
}
