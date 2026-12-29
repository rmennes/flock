use std::io;

use anyhow::{Context, anyhow, bail};

use super::JumpOutcome;
use super::command::{self, Platform};
use super::locate::Environment;
use crate::command_line::CommandLine;
use crate::model::Location;

// `action focus-pane-id` first shipped in this release.
const MINIMUM_VERSION: [u32; 3] = [0, 44, 1];
const SEVERAL_TERMINALS_HINT: &str = "only the most recently used Zellij terminal moved";

pub(super) fn location(environment: &Environment) -> Option<Location> {
    environment.get("ZELLIJ")?;
    Some(Location::Zellij {
        session: environment.get("ZELLIJ_SESSION_NAME")?.to_string(),
        pane_id: environment.get("ZELLIJ_PANE_ID")?.to_string(),
        host_bundle_id: environment.get("__CFBundleIdentifier").map(str::to_string),
    })
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Target<'a> {
    pub(super) session: &'a str,
    pub(super) pane_id: &'a str,
    pub(super) host_bundle_id: Option<&'a str>,
}

/// Where flock itself runs.
#[derive(Debug, Clone, Copy)]
struct Viewer<'a> {
    session: Option<&'a str>,
    platform: Platform,
}

pub(super) fn focus(target: Target<'_>) -> anyhow::Result<JumpOutcome> {
    let own_session = std::env::var_os("ZELLIJ")
        .and_then(|_| std::env::var("ZELLIJ_SESSION_NAME").ok())
        .filter(|session| !session.is_empty());
    let viewer = Viewer {
        session: own_session.as_deref(),
        platform: Platform::current(),
    };
    focus_with(target, viewer, CommandLine::run_for_stdout)
}

fn focus_with(
    target: Target<'_>,
    viewer: Viewer<'_>,
    mut run: impl FnMut(&CommandLine) -> anyhow::Result<String>,
) -> anyhow::Result<JumpOutcome> {
    // Inside Zellij, the terminal that moves is the one the user is already looking at.
    let activate_host = target
        .host_bundle_id
        .filter(|_| viewer.session.is_none())
        .and_then(|bundle_id| command::activate_app_on(bundle_id, viewer.platform));

    let client_count = match run(&list_clients_command(target.session)) {
        Ok(client_list) => attached_client_count(&client_list),
        Err(error) => {
            let reason = failure_reason(&error, target.session, &mut run);
            return activate_instead(activate_host, reason, run);
        }
    };
    // Outside Zellij only the host named by the environment could show the session, and
    // that is the app that created it, which may be long gone once all have detached.
    if client_count == 0 && viewer.session.is_none() {
        bail!(
            "no terminal shows this Zellij session; run `zellij attach {}`",
            target.session
        );
    }
    if let Err(error) = run(&focus_command(target, viewer.session))
        && !is_already_focused(&error)
    {
        let reason = failure_reason(&error, target.session, &mut run);
        return activate_instead(activate_host, reason, run);
    }
    if let Some(activate_host) = activate_host {
        run(&activate_host)?;
    }
    Ok(if viewer.session.is_none() && client_count > 1 {
        JumpOutcome::FocusedWithHint(SEVERAL_TERMINALS_HINT)
    } else {
        JumpOutcome::Focused
    })
}

fn activate_instead(
    activate_host: Option<CommandLine>,
    reason: String,
    mut run: impl FnMut(&CommandLine) -> anyhow::Result<String>,
) -> anyhow::Result<JumpOutcome> {
    let Some(activate_host) = activate_host else {
        return Err(anyhow!(reason));
    };
    run(&activate_host).with_context(|| format!("bringing the app forward ({reason})"))?;
    Ok(JumpOutcome::AppActivatedBecause(reason))
}

fn list_clients_command(session: &str) -> CommandLine {
    CommandLine::new("zellij", ["--session", session, "action", "list-clients"])
}

/// `focus-pane-id` cannot leave its session, so a flock in another Zellij session moves
/// its own terminal over to the agent's.
fn focus_command(target: Target<'_>, own_session: Option<&str>) -> CommandLine {
    match own_session {
        Some(own_session) if own_session != target.session => CommandLine::new(
            "zellij",
            [
                "--session",
                own_session,
                "action",
                "switch-session",
                target.session,
                "--pane-id",
                target.pane_id,
            ],
        ),
        _ => CommandLine::new(
            "zellij",
            [
                "--session",
                target.session,
                "action",
                "focus-pane-id",
                target.pane_id,
            ],
        ),
    }
}

/// `list-clients` prints a header line, then one line per attached client.
fn attached_client_count(client_list: &str) -> usize {
    client_list
        .lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .count()
}

/// Zellij exits non-zero when asked to focus the pane that already has focus.
fn is_already_focused(focus_error: &anyhow::Error) -> bool {
    focus_error.to_string().contains("is already focused")
}

fn failure_reason(
    error: &anyhow::Error,
    session: &str,
    run: &mut impl FnMut(&CommandLine) -> anyhow::Result<String>,
) -> String {
    let is_cli_missing = error
        .downcast_ref::<io::Error>()
        .is_some_and(|cause| cause.kind() == io::ErrorKind::NotFound);
    if is_cli_missing {
        return "add the zellij command to flock's PATH to reach the pane".to_string();
    }
    // A failed version query leaves the original error to explain the jump.
    let is_outdated = run(&CommandLine::new("zellij", ["--version"]))
        .is_ok_and(|version_output| is_older_than_minimum(&version_output));
    if is_outdated {
        return "upgrade Zellij to 0.44.1 or later to reach the exact pane".to_string();
    }
    let message = error.to_string();
    if message.contains("Pane with id") {
        return "the agent's Zellij pane no longer exists".to_string();
    }
    if message.contains("There is no active session")
        || (message.contains("Session '") && message.contains("' not found"))
    {
        return format!("no Zellij session named {session}; was it renamed or closed?");
    }
    let summary = message.lines().next().unwrap_or_default();
    format!("Zellij did not focus the pane: {summary}")
}

fn is_older_than_minimum(version_output: &str) -> bool {
    let Some(number) = version_output.split_whitespace().last() else {
        return false;
    };
    let parts: Result<Vec<u32>, _> = number.split('.').map(str::parse).collect();
    parts.is_ok_and(|parts| parts.as_slice() < MINIMUM_VERSION.as_slice())
}

#[cfg(test)]
mod tests {
    use anyhow::Context;

    use super::*;

    const ONE_CLIENT: &str =
        "CLIENT_ID  ZELLIJ_PANE_ID RUNNING_COMMAND\n1          terminal_0     vim\n";
    const TWO_CLIENTS: &str = "CLIENT_ID  ZELLIJ_PANE_ID RUNNING_COMMAND\n1          terminal_0     vim\n2          terminal_1     zsh\n";
    const NO_CLIENTS: &str = "CLIENT_ID  ZELLIJ_PANE_ID RUNNING_COMMAND\n";

    const TARGET: Target<'static> = Target {
        session: "work",
        pane_id: "3",
        host_bundle_id: Some("com.example.term"),
    };

    const OUTSIDE_ON_MACOS: Viewer<'static> = Viewer {
        session: None,
        platform: Platform::MacOs,
    };

    fn inside(session: &str) -> Viewer<'_> {
        Viewer {
            session: Some(session),
            platform: Platform::MacOs,
        }
    }

    fn failure(stderr: &str) -> anyhow::Result<String> {
        Err(anyhow!("zellij failed (exit status: 1): {stderr}"))
    }

    struct Run {
        outcome: anyhow::Result<JumpOutcome>,
        commands: Vec<String>,
    }

    fn run_focus(
        target: Target<'_>,
        viewer: Viewer<'_>,
        mut respond: impl FnMut(&str) -> anyhow::Result<String>,
    ) -> Run {
        let mut commands = Vec::new();
        let outcome = focus_with(target, viewer, |command| {
            let command = command.to_string();
            commands.push(command.clone());
            respond(&command)
        });
        Run { outcome, commands }
    }

    fn zellij_with_clients(client_list: &str) -> impl FnMut(&str) -> anyhow::Result<String> {
        move |command| {
            Ok(if command.ends_with("list-clients") {
                client_list.to_string()
            } else {
                String::new()
            })
        }
    }

    fn zellij_failing_to_focus(
        stderr: &'static str,
        version: &'static str,
    ) -> impl FnMut(&str) -> anyhow::Result<String> {
        move |command| {
            if command.ends_with("list-clients") {
                Ok(ONE_CLIENT.to_string())
            } else if command.ends_with("--version") {
                Ok(version.to_string())
            } else if command.starts_with("zellij") {
                failure(stderr)
            } else {
                Ok(String::new())
            }
        }
    }

    fn activated_because(reason: &str) -> JumpOutcome {
        JumpOutcome::AppActivatedBecause(reason.to_string())
    }

    #[test]
    fn location_reads_the_session_pane_and_host() {
        let environment = Environment::from_entries([
            "ZELLIJ=0",
            "ZELLIJ_SESSION_NAME=work",
            "ZELLIJ_PANE_ID=3",
            "__CFBundleIdentifier=com.example.term",
        ]);

        assert_eq!(
            location(&environment),
            Some(Location::Zellij {
                session: "work".into(),
                pane_id: "3".into(),
                host_bundle_id: Some("com.example.term".into()),
            })
        );
    }

    #[test]
    fn location_needs_all_the_zellij_markers() {
        for entries in [
            ["ZELLIJ_SESSION_NAME=work", "ZELLIJ_PANE_ID=3"],
            ["ZELLIJ=0", "ZELLIJ_PANE_ID=3"],
            ["ZELLIJ=0", "ZELLIJ_SESSION_NAME=work"],
        ] {
            assert_eq!(location(&Environment::from_entries(entries)), None);
        }
    }

    #[test]
    fn jump_from_outside_focuses_the_pane_then_raises_the_host() {
        let run = run_focus(TARGET, OUTSIDE_ON_MACOS, zellij_with_clients(ONE_CLIENT));

        assert_eq!(run.outcome.expect("jumps"), JumpOutcome::Focused);
        assert_eq!(
            run.commands,
            [
                "zellij --session work action list-clients",
                "zellij --session work action focus-pane-id 3",
                "open -b com.example.term",
            ]
        );
    }

    #[test]
    fn jump_within_the_same_session_leaves_the_host_alone() {
        let run = run_focus(TARGET, inside("work"), zellij_with_clients(TWO_CLIENTS));

        assert_eq!(run.outcome.expect("jumps"), JumpOutcome::Focused);
        assert_eq!(
            run.commands,
            [
                "zellij --session work action list-clients",
                "zellij --session work action focus-pane-id 3",
            ]
        );
    }

    #[test]
    fn jump_from_another_session_switches_flocks_terminal_to_the_pane() {
        let run = run_focus(TARGET, inside("home"), zellij_with_clients(ONE_CLIENT));

        assert_eq!(run.outcome.expect("jumps"), JumpOutcome::Focused);
        assert_eq!(
            run.commands,
            [
                "zellij --session work action list-clients",
                "zellij --session home action switch-session work --pane-id 3",
            ]
        );
    }

    #[test]
    fn jump_from_outside_with_several_terminals_says_only_one_moved() {
        let run = run_focus(TARGET, OUTSIDE_ON_MACOS, zellij_with_clients(TWO_CLIENTS));

        assert_eq!(
            run.outcome.expect("jumps"),
            JumpOutcome::FocusedWithHint(SEVERAL_TERMINALS_HINT)
        );
    }

    #[test]
    fn jump_to_an_already_focused_pane_succeeds() {
        let run = run_focus(
            TARGET,
            OUTSIDE_ON_MACOS,
            zellij_failing_to_focus("Pane Terminal(3) is already focused", "zellij 0.44.1"),
        );

        assert_eq!(run.outcome.expect("jumps"), JumpOutcome::Focused);
    }

    #[test]
    fn jump_to_a_detached_session_says_how_to_attach_and_raises_nothing() {
        let run = run_focus(TARGET, OUTSIDE_ON_MACOS, zellij_with_clients(NO_CLIENTS));

        assert_eq!(
            run.outcome.expect_err("nothing to show").to_string(),
            "no terminal shows this Zellij session; run `zellij attach work`"
        );
        assert_eq!(run.commands, ["zellij --session work action list-clients"]);
    }

    #[test]
    fn jump_from_another_session_reaches_a_detached_one() {
        let run = run_focus(TARGET, inside("home"), zellij_with_clients(NO_CLIENTS));

        assert_eq!(run.outcome.expect("jumps"), JumpOutcome::Focused);
        assert_eq!(
            run.commands,
            [
                "zellij --session work action list-clients",
                "zellij --session home action switch-session work --pane-id 3",
            ]
        );
    }

    #[test]
    fn jump_from_another_session_to_a_missing_one_does_not_switch() {
        let run = run_focus(TARGET, inside("home"), |command| {
            if command.ends_with("list-clients") {
                failure("Session 'work' not found. The following sessions are active:\nhome")
            } else {
                Ok("zellij 0.46.2".to_string())
            }
        });

        assert_eq!(
            run.outcome.expect_err("nothing to raise").to_string(),
            "no Zellij session named work; was it renamed or closed?"
        );
        assert!(
            !run.commands
                .iter()
                .any(|command| command.contains("switch-session"))
        );
    }

    #[test]
    fn jump_with_an_old_zellij_raises_the_host_and_asks_for_an_upgrade() {
        let run = run_focus(
            TARGET,
            OUTSIDE_ON_MACOS,
            zellij_failing_to_focus("unrecognized subcommand", "zellij 0.44.0\n"),
        );

        assert_eq!(
            run.outcome.expect("host comes forward"),
            activated_because("upgrade Zellij to 0.44.1 or later to reach the exact pane")
        );
        assert_eq!(
            run.commands.last().map(String::as_str),
            Some("open -b com.example.term")
        );
    }

    #[test]
    fn jump_to_a_closed_pane_says_it_is_gone() {
        let run = run_focus(
            TARGET,
            OUTSIDE_ON_MACOS,
            zellij_failing_to_focus("Pane with id Terminal(3) not found", "zellij 0.46.2"),
        );

        assert_eq!(
            run.outcome.expect("host comes forward"),
            activated_because("the agent's Zellij pane no longer exists")
        );
    }

    #[test]
    fn jump_to_a_renamed_session_says_so_without_switching() {
        let run = run_focus(TARGET, OUTSIDE_ON_MACOS, |command| {
            if command.ends_with("list-clients") {
                failure("Session 'work' not found. The following sessions are active:\nhome")
            } else {
                Ok("zellij 0.46.2".to_string())
            }
        });

        assert_eq!(
            run.outcome.expect("host comes forward"),
            activated_because("no Zellij session named work; was it renamed or closed?")
        );
        assert!(
            !run.commands
                .iter()
                .any(|command| command.contains("focus-pane-id"))
        );
    }

    #[test]
    fn jump_without_the_zellij_command_says_to_add_it_to_the_path() {
        let run = run_focus(TARGET, OUTSIDE_ON_MACOS, |command| {
            if command.starts_with("zellij") {
                Err(io::Error::from(io::ErrorKind::NotFound)).context("running zellij")
            } else {
                Ok(String::new())
            }
        });

        assert_eq!(
            run.outcome.expect("host comes forward"),
            activated_because("add the zellij command to flock's PATH to reach the pane")
        );
    }

    #[test]
    fn jump_failure_without_a_host_is_an_error() {
        let target = Target {
            host_bundle_id: None,
            ..TARGET
        };

        let run = run_focus(
            target,
            OUTSIDE_ON_MACOS,
            zellij_failing_to_focus("server is busy\ndetails", "zellij 0.46.2"),
        );

        assert_eq!(
            run.outcome.expect_err("nothing to raise").to_string(),
            "Zellij did not focus the pane: zellij failed (exit status: 1): server is busy"
        );
    }

    #[test]
    fn jump_on_other_platforms_raises_no_app() {
        let viewer = Viewer {
            session: None,
            platform: Platform::Other,
        };

        let run = run_focus(TARGET, viewer, zellij_with_clients(ONE_CLIENT));

        assert_eq!(run.outcome.expect("jumps"), JumpOutcome::Focused);
        assert_eq!(run.commands.len(), 2);
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(is_older_than_minimum("zellij 0.9.0"));
        assert!(is_older_than_minimum("zellij 0.44.0"));
        assert!(!is_older_than_minimum("zellij 0.44.1"));
        assert!(!is_older_than_minimum("zellij 0.100.0"));
        assert!(!is_older_than_minimum("unexpected"));
    }
}
