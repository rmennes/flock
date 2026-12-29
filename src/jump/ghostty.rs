use anyhow::{Context, bail};

use super::JumpOutcome;
use super::command;
use super::iterm::applescript_string;
use crate::command_line::CommandLine;

pub(super) const BUNDLE_ID: &str = "com.mitchellh.ghostty";

const FOUND: &str = "FOUND";
const NOT_FOUND: &str = "NOTFOUND";
const NOT_RUNNING: &str = "NOTRUNNING";
const NO_TERMINALS: &str = "NOTERMINALS";
const NOT_RUNNING_MESSAGE: &str = "Ghostty is not running";
/// The first release whose AppleScript terminals expose `tty`.
const FIRST_VERSION_WITH_TTY: (u32, u32) = (1, 4);
/// `errAEEventNotPermitted`: macOS refused the Automation permission.
const NOT_PERMITTED_ERROR: &str = "(-1743)";
/// `procNotFound`: the app quit between the script's `is running` check and the event.
const PROCESS_NOT_FOUND_ERROR: &str = "(-600)";

enum Attempt {
    Focused,
    NotRunning,
    Missed(String),
}

/// Focuses the Ghostty terminal on `tty`, or brings Ghostty forward and says why that
/// terminal could not be reached. Never launches Ghostty.
pub(super) fn focus(tty: &str) -> anyhow::Result<JumpOutcome> {
    focus_with(tty, CommandLine::run_for_stdout)
}

fn focus_with(
    tty: &str,
    mut run: impl FnMut(&CommandLine) -> anyhow::Result<String>,
) -> anyhow::Result<JumpOutcome> {
    let reason = match focus_terminal(tty, &mut run) {
        Ok(Attempt::Focused) => return Ok(JumpOutcome::Focused),
        Ok(Attempt::NotRunning) => bail!(NOT_RUNNING_MESSAGE),
        Ok(Attempt::Missed(reason)) => reason,
        Err(error) if format!("{error:#}").contains(PROCESS_NOT_FOUND_ERROR) => {
            return Err(error.context(NOT_RUNNING_MESSAGE));
        }
        Err(error) => script_failure_reason(&error),
    };
    run(&command::activate_app(BUNDLE_ID))
        .with_context(|| format!("bringing Ghostty forward ({reason})"))?;
    Ok(JumpOutcome::AppActivatedBecause(reason))
}

fn focus_terminal(
    tty: &str,
    run: &mut impl FnMut(&CommandLine) -> anyhow::Result<String>,
) -> anyhow::Result<Attempt> {
    let version = run(&version_command())?;
    let version = version.trim();
    if version == NOT_RUNNING {
        return Ok(Attempt::NotRunning);
    }
    if is_too_old(version) {
        return Ok(Attempt::Missed(format!(
            "update Ghostty {version} to 1.4 or newer to jump to the tab"
        )));
    }
    Ok(match run(&focus_command(tty))?.trim() {
        FOUND => Attempt::Focused,
        NOT_RUNNING => Attempt::NotRunning,
        NO_TERMINALS => Attempt::Missed(
            "Ghostty lists no terminals; remove macos-applescript = false from its config".into(),
        ),
        NOT_FOUND => Attempt::Missed(format!("no Ghostty terminal uses {tty}")),
        other => bail!("unexpected reply {other:?}"),
    })
}

/// Tip builds report a commit hash instead of a number, so only a readable older
/// version counts as too old.
fn is_too_old(version: &str) -> bool {
    let mut parts = version.split('.').map(str::parse::<u32>);
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor) < FIRST_VERSION_WITH_TTY,
        _ => false,
    }
}

fn script_failure_reason(error: &anyhow::Error) -> String {
    let message = format!("{error:#}");
    if message.contains(NOT_PERMITTED_ERROR) {
        return "allow control of Ghostty in System Settings > Privacy & Security > Automation"
            .into();
    }
    format!("Ghostty AppleScript failed: {message}")
}

/// Separate from [`focus_command`], which does not compile against a Ghostty that has
/// no scripting dictionary.
fn version_command() -> CommandLine {
    osascript(format!(
        r#"if application "Ghostty" is running then
  return version of application "Ghostty"
end if
return "{NOT_RUNNING}""#
    ))
}

fn focus_command(tty: &str) -> CommandLine {
    let tty = applescript_string(tty);
    osascript(format!(
        r#"if application "Ghostty" is running then
  tell application "Ghostty"
    if (count of terminals) is 0 then return "{NO_TERMINALS}"
    repeat with candidate in terminals
      if tty of candidate is {tty} then
        focus candidate
        activate
        return "{FOUND}"
      end if
    end repeat
  end tell
  return "{NOT_FOUND}"
end if
return "{NOT_RUNNING}""#
    ))
}

fn osascript(script: String) -> CommandLine {
    CommandLine::new("osascript", ["-e".to_string(), script])
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;

    const TTY: &str = "/dev/ttys007";
    const RUNNING_GUARD: &str = r#"if application "Ghostty" is running then"#;

    fn activate() -> CommandLine {
        CommandLine::new("open", ["-b", "com.mitchellh.ghostty"])
    }

    fn focus_replying(
        replies: Vec<anyhow::Result<&str>>,
    ) -> (anyhow::Result<JumpOutcome>, Vec<CommandLine>) {
        let mut replies = replies.into_iter();
        let mut commands = Vec::new();
        let outcome = focus_with(TTY, |command| {
            commands.push(command.clone());
            replies
                .next()
                .expect("a reply per command")
                .map(String::from)
        });
        (outcome, commands)
    }

    fn reason_for(replies: Vec<anyhow::Result<&str>>) -> String {
        let (outcome, commands) = focus_replying(replies);
        assert_eq!(commands.last(), Some(&activate()));
        match outcome.expect("jump succeeds") {
            JumpOutcome::AppActivatedBecause(reason) => reason,
            other => panic!("expected a reason, got {other:?}"),
        }
    }

    #[test]
    fn focus_selects_the_terminal_on_the_tty() {
        let (outcome, commands) = focus_replying(vec![Ok("1.4.0\n"), Ok("FOUND\n")]);

        assert_eq!(outcome.expect("jump succeeds"), JumpOutcome::Focused);
        assert_eq!(commands, [version_command(), focus_command(TTY)]);
    }

    #[test]
    fn version_command_asks_only_a_running_ghostty() {
        let command = version_command();

        assert_eq!(command.program, "osascript");
        assert_eq!(command.args[0], "-e");
        assert!(command.args[1].starts_with(RUNNING_GUARD));
        assert!(command.args[1].contains(r#"return version of application "Ghostty""#));
    }

    #[test]
    fn focus_command_matches_the_terminal_by_tty_without_launching_ghostty() {
        let command = focus_command(TTY);

        assert_eq!(command.program, "osascript");
        assert_eq!(command.args[0], "-e");
        assert!(command.args[1].starts_with(RUNNING_GUARD));
        assert!(command.args[1].contains(r#"if tty of candidate is "/dev/ttys007" then"#));
        assert!(command.args[1].contains("focus candidate"));
    }

    #[test]
    fn focus_fails_without_launching_a_ghostty_that_is_not_running() {
        let (outcome, commands) = focus_replying(vec![Ok("NOTRUNNING\n")]);

        assert_eq!(
            outcome.expect_err("nothing to focus").to_string(),
            "Ghostty is not running"
        );
        assert_eq!(commands, [version_command()]);
    }

    #[test]
    fn focus_fails_without_launching_a_ghostty_that_quit_before_the_focus_script() {
        let (outcome, commands) = focus_replying(vec![Ok("1.4.0"), Ok("NOTRUNNING\n")]);

        assert_eq!(
            outcome.expect_err("nothing to focus").to_string(),
            "Ghostty is not running"
        );
        assert_eq!(commands, [version_command(), focus_command(TTY)]);
    }

    #[test]
    fn focus_fails_without_launching_a_ghostty_that_quit_during_the_focus_script() {
        let quit = anyhow!(
            "osascript failed (exit status: 1): Ghostty got an error: Application isn\u{2019}t running. (-600)"
        );

        let (outcome, commands) = focus_replying(vec![Ok("1.4.0"), Err(quit)]);

        assert_eq!(
            outcome.expect_err("nothing to focus").to_string(),
            "Ghostty is not running"
        );
        assert_eq!(commands, [version_command(), focus_command(TTY)]);
    }

    #[test]
    fn focus_reports_a_reply_the_script_does_not_give() {
        assert_eq!(
            reason_for(vec![Ok("1.4.0"), Ok("MAYBE\n"), Ok("")]),
            "Ghostty AppleScript failed: unexpected reply \"MAYBE\""
        );
    }

    #[test]
    fn focus_asks_to_update_a_ghostty_without_terminal_ttys() {
        assert_eq!(
            reason_for(vec![Ok("1.3.1\n"), Ok("")]),
            "update Ghostty 1.3.1 to 1.4 or newer to jump to the tab"
        );
    }

    #[test]
    fn only_readable_older_versions_are_too_old() {
        assert!(is_too_old("1.2.3"));
        assert!(!is_too_old("1.4.0"));
        assert!(!is_too_old("2.0"));
        assert!(!is_too_old("332b2aefc"));
    }

    #[test]
    fn focus_points_at_the_config_when_scripting_shows_no_terminals() {
        let reason = reason_for(vec![Ok("1.4.0"), Ok("NOTERMINALS\n"), Ok("")]);

        assert!(reason.contains("macos-applescript = false"), "{reason}");
    }

    #[test]
    fn focus_reports_a_tty_no_terminal_uses() {
        assert_eq!(
            reason_for(vec![Ok("1.4.0"), Ok("NOTFOUND\n"), Ok("")]),
            "no Ghostty terminal uses /dev/ttys007"
        );
    }

    #[test]
    fn focus_points_at_the_automation_permission_when_refused() {
        let refusal = anyhow!(
            "osascript failed (exit status: 1): Not authorized to send Apple events to Ghostty. (-1743)"
        );

        let reason = reason_for(vec![Ok("1.4.0"), Err(refusal), Ok("")]);

        assert!(
            reason.contains("Privacy & Security > Automation"),
            "{reason}"
        );
    }

    #[test]
    fn focus_passes_on_any_other_script_failure() {
        let reason = reason_for(vec![Err(anyhow!("running osascript")), Ok("")]);

        assert_eq!(reason, "Ghostty AppleScript failed: running osascript");
    }

    #[test]
    fn focus_fails_with_the_reason_when_ghostty_cannot_be_brought_forward() {
        let (outcome, _) = focus_replying(vec![
            Ok("1.4.0"),
            Ok("NOTFOUND"),
            Err(anyhow!("open failed")),
        ]);

        assert_eq!(
            format!("{:#}", outcome.expect_err("nothing came forward")),
            "bringing Ghostty forward (no Ghostty terminal uses /dev/ttys007): open failed"
        );
    }
}
