use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, bail};
use serde::Deserialize;

use super::JumpOutcome;
use super::command::{self, Platform};
use super::locate::Environment;
use crate::command_line::CommandLine;
use crate::model::Location;

pub(super) const TERM_PROGRAM: &str = "WezTerm";
const BUNDLE_ID: &str = "com.github.wez.wezterm";
const MACOS_APP_PROGRAM: &str = "/Applications/WezTerm.app/Contents/MacOS/wezterm";
/// Terminals that set `TERM` but no `TERM_PROGRAM`, so one started from a WezTerm pane
/// still carries WezTerm's. Rejecting them here lets their own location claim them.
const TERMS_OF_OTHER_TERMINALS: [&str; 2] = ["xterm-kitty", "alacritty"];
const OLD_RELEASE_ERRORS: [&str; 3] = [
    "unrecognized subcommand",
    "wasn't recognized",
    "missing field `tty_name`",
];

const SWITCH_WINDOW_HINT: &str = "switch to the WezTerm window to see it";
const OTHER_WINDOW_HINT: &str = "if another WezTerm window came forward, switch to the right one";
const SWITCH_WORKSPACE_HINT: &str = "switch WezTerm to the pane's workspace to see it";

/// The pane the environment names, unless its markers were only inherited from WezTerm.
pub(super) fn location(environment: &Environment, tty: String) -> Option<Location> {
    let is_hosted_elsewhere = environment.get("TERMINAL_EMULATOR").is_some()
        || environment
            .get("TERM")
            .is_some_and(|term| TERMS_OF_OTHER_TERMINALS.contains(&term));
    if is_hosted_elsewhere {
        return None;
    }
    let pane_id = environment.get("WEZTERM_PANE")?.parse().ok()?;
    Some(Location::WezTerm {
        pane_id,
        socket: environment.get("WEZTERM_UNIX_SOCKET").map(str::to_owned),
        tty,
    })
}

/// Selects the pane and its tab, unless the pane runs on another terminal than the agent.
/// WezTerm's CLI can neither raise a window nor switch
/// workspaces, so the outcome says what is left for the user to do.
pub(super) fn focus(pane_id: u64, tty: &str, socket: Option<&str>) -> anyhow::Result<JumpOutcome> {
    let host = Host {
        program: find_program(Path::new(MACOS_APP_PROGRAM)),
        socket: socket.map(str::to_owned),
        platform: Platform::current(),
    };
    focus_with(
        &host,
        AgentPane { pane_id, tty },
        CommandLine::run_for_stdout,
    )
}

/// The WezTerm instance that holds the agent's pane.
struct Host {
    program: String,
    socket: Option<String>,
    platform: Platform,
}

impl Host {
    /// Without `--no-auto-start`, a stale socket would start an empty mux server.
    fn cli(&self, args: &[&str]) -> CommandLine {
        let cli_args = ["cli", "--no-auto-start"].iter().chain(args).copied();
        let command = CommandLine::new(&self.program, cli_args);
        match &self.socket {
            Some(socket) => command.with_env("WEZTERM_UNIX_SOCKET", socket),
            None => command,
        }
    }
}

#[derive(Clone, Copy)]
struct AgentPane<'a> {
    pane_id: u64,
    tty: &'a str,
}

enum PaneView {
    OnScreen { has_other_windows: bool },
    InHiddenWorkspace(String),
}

#[derive(Deserialize)]
struct ListedPane {
    pane_id: u64,
    window_id: u64,
    workspace: String,
    /// `null` for panes of a remote mux. Releases before 20230408 omit the field, which
    /// must fail rather than skip the check.
    #[serde(deserialize_with = "Option::deserialize")]
    tty_name: Option<String>,
}

#[derive(Deserialize)]
struct ListedClient {
    workspace: String,
}

/// The macOS app bundle is not on `PATH`. The agent's environment is never consulted:
/// it must not choose which program flock runs.
fn find_program(app_program: &Path) -> String {
    if app_program.is_file() {
        app_program.display().to_string()
    } else {
        "wezterm".to_owned()
    }
}

fn focus_with(
    host: &Host,
    agent: AgentPane,
    mut run: impl FnMut(&CommandLine) -> anyhow::Result<String>,
) -> anyhow::Result<JumpOutcome> {
    let selected = select_pane(host, agent, &mut run);
    let activation = command::activate_app_on(BUNDLE_ID, host.platform);
    match (selected, activation) {
        (Ok(None), _) => bail!(
            "this agent is not on the terminal of WezTerm pane {}; another program hosts it",
            agent.pane_id
        ),
        (Ok(Some(view)), activation) => {
            if let Some(activate) = activation {
                run(&activate).context("focused the WezTerm pane, but could not raise WezTerm")?;
            }
            Ok(outcome(view, host.platform))
        }
        (Err(error), Some(activate)) => {
            let reason = failure_reason(&error);
            run(&activate).with_context(|| reason.clone())?;
            Ok(JumpOutcome::AppActivatedBecause(reason))
        }
        (Err(error), None) => bail!(failure_reason(&error)),
    }
}

fn select_pane(
    host: &Host,
    agent: AgentPane,
    run: &mut impl FnMut(&CommandLine) -> anyhow::Result<String>,
) -> anyhow::Result<Option<PaneView>> {
    let listing = run(&host.cli(&["list", "--format", "json"]))?;
    let panes: Vec<ListedPane> =
        serde_json::from_str(&listing).context("parsing `wezterm cli list` output")?;
    let pane_id = agent.pane_id;
    let Some(target) = panes.iter().find(|pane| pane.pane_id == pane_id) else {
        bail!("WezTerm has no pane {pane_id}; it may belong to another WezTerm instance");
    };
    if target
        .tty_name
        .as_deref()
        .is_some_and(|pane_tty| pane_tty != agent.tty)
    {
        return Ok(None);
    }
    let listing = run(&host.cli(&["list-clients", "--format", "json"]))?;
    let clients: Vec<ListedClient> =
        serde_json::from_str(&listing).context("parsing `wezterm cli list-clients` output")?;
    run(&host.cli(&["activate-pane", "--pane-id", &pane_id.to_string()]))?;

    // The CLI's own connection is listed too, with no workspace.
    let shown: HashSet<&str> = clients
        .iter()
        .map(|client| client.workspace.as_str())
        .filter(|workspace| !workspace.is_empty())
        .collect();
    if !shown.is_empty() && !shown.contains(target.workspace.as_str()) {
        return Ok(Some(PaneView::InHiddenWorkspace(target.workspace.clone())));
    }
    let has_other_windows = panes
        .iter()
        .any(|pane| pane.workspace == target.workspace && pane.window_id != target.window_id);
    Ok(Some(PaneView::OnScreen { has_other_windows }))
}

fn outcome(view: PaneView, platform: Platform) -> JumpOutcome {
    match (view, platform) {
        (PaneView::InHiddenWorkspace(workspace), Platform::MacOs) => {
            JumpOutcome::AppActivatedBecause(format!("switch WezTerm to workspace {workspace}"))
        }
        (PaneView::InHiddenWorkspace(_), Platform::Other) => {
            JumpOutcome::FocusedWithHint(SWITCH_WORKSPACE_HINT)
        }
        (PaneView::OnScreen { .. }, Platform::Other) => {
            JumpOutcome::FocusedWithHint(SWITCH_WINDOW_HINT)
        }
        (
            PaneView::OnScreen {
                has_other_windows: true,
            },
            Platform::MacOs,
        ) => JumpOutcome::FocusedWithHint(OTHER_WINDOW_HINT),
        (PaneView::OnScreen { .. }, Platform::MacOs) => JumpOutcome::Focused,
    }
}

fn failure_reason(error: &anyhow::Error) -> String {
    let message = format!("{error:#}");
    let is_missing_program = error
        .root_cause()
        .downcast_ref::<std::io::Error>()
        .is_some_and(|cause| cause.kind() == std::io::ErrorKind::NotFound);
    if is_missing_program {
        return "wezterm CLI not found; put `wezterm` on your PATH".to_owned();
    }
    if OLD_RELEASE_ERRORS.iter().any(|old| message.contains(old)) {
        return "update WezTerm to 20230408 or later".to_owned();
    }
    message.lines().next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use anyhow::anyhow;

    use super::*;

    const PANES: &str = r#"[
        {"window_id": 0, "pane_id": 3, "workspace": "default", "tty_name": "/dev/ttys004"},
        {"window_id": 0, "pane_id": 4, "workspace": "default", "tty_name": "/dev/ttys005"}
    ]"#;
    const CLIENTS: &str = r#"[
        {"pid": 100, "workspace": "default"},
        {"pid": 200, "workspace": ""}
    ]"#;

    fn activate_app() -> CommandLine {
        CommandLine::new("open", ["-b", "com.github.wez.wezterm"])
    }

    fn cli(args: &[&str]) -> CommandLine {
        let cli_args = ["cli", "--no-auto-start"].iter().chain(args).copied();
        CommandLine::new("/opt/wezterm", cli_args)
            .with_env("WEZTERM_UNIX_SOCKET", "/run/gui-sock-7")
    }

    fn host(platform: Platform) -> Host {
        Host {
            program: "/opt/wezterm".into(),
            socket: Some("/run/gui-sock-7".into()),
            platform,
        }
    }

    struct FakeRun {
        panes: &'static str,
        clients: &'static str,
        failure: Option<(&'static str, &'static str)>,
        commands: Vec<CommandLine>,
    }

    impl Default for FakeRun {
        fn default() -> Self {
            Self {
                panes: PANES,
                clients: CLIENTS,
                failure: None,
                commands: Vec::new(),
            }
        }
    }

    impl FakeRun {
        fn failing(command_part: &'static str, message: &'static str) -> Self {
            Self {
                failure: Some((command_part, message)),
                ..Self::default()
            }
        }

        fn focus(&mut self, platform: Platform) -> anyhow::Result<JumpOutcome> {
            let agent = AgentPane {
                pane_id: 3,
                tty: "/dev/ttys004",
            };
            focus_with(&host(platform), agent, |command| {
                let line = command.to_string();
                self.commands.push(command.clone());
                if let Some((command_part, message)) = self.failure
                    && line.contains(command_part)
                {
                    return Err(anyhow!(message));
                }
                Ok(if line.contains("list-clients") {
                    self.clients.to_owned()
                } else {
                    self.panes.to_owned()
                })
            })
        }
    }

    fn environment(entries: &[&str]) -> Environment {
        Environment::from_entries(entries)
    }

    fn located(entries: &[&str]) -> Option<Location> {
        location(&environment(entries), "/dev/ttys004".into())
    }

    #[test]
    fn location_reads_the_pane_and_how_to_reach_its_instance() {
        let found = located(&[
            "WEZTERM_PANE=3",
            "WEZTERM_UNIX_SOCKET=/run/gui-sock-7",
            "TERM=xterm-256color",
        ]);

        assert_eq!(
            found,
            Some(Location::WezTerm {
                pane_id: 3,
                socket: Some("/run/gui-sock-7".into()),
                tty: "/dev/ttys004".into(),
            })
        );
    }

    #[test]
    fn location_needs_a_numeric_pane() {
        assert_eq!(located(&[]), None);
        assert_eq!(located(&["WEZTERM_PANE=--help"]), None);
    }

    #[test]
    fn location_ignores_markers_inherited_by_other_terminals() {
        for marker in [
            "TERM=xterm-kitty",
            "TERM=alacritty",
            "TERMINAL_EMULATOR=JetBrains-JediTerm",
        ] {
            assert_eq!(located(&["WEZTERM_PANE=3", marker]), None, "{marker}");
        }
    }

    #[test]
    fn focus_activates_the_pane_in_its_instance_then_raises_wezterm() {
        let mut run = FakeRun::default();

        let outcome = run.focus(Platform::MacOs).expect("focus succeeds");

        assert_eq!(outcome, JumpOutcome::Focused);
        assert_eq!(
            run.commands,
            [
                cli(&["list", "--format", "json"]),
                cli(&["list-clients", "--format", "json"]),
                cli(&["activate-pane", "--pane-id", "3"]),
                activate_app(),
            ]
        );
    }

    #[test]
    fn a_host_without_a_socket_lets_the_cli_find_the_instance() {
        let host = Host {
            socket: None,
            ..host(Platform::Other)
        };

        assert_eq!(
            host.cli(&["list"]),
            CommandLine::new("/opt/wezterm", ["cli", "--no-auto-start", "list"])
        );
    }

    #[test]
    fn focus_refuses_a_pane_on_another_terminal_and_raises_nothing() {
        let mut run = FakeRun {
            panes: r#"[{"window_id": 0, "pane_id": 3, "workspace": "default", "tty_name": "/dev/ttys099"}]"#,
            ..FakeRun::default()
        };

        let error = run.focus(Platform::MacOs).expect_err("hosted elsewhere");

        assert_eq!(
            error.to_string(),
            "this agent is not on the terminal of WezTerm pane 3; another program hosts it"
        );
        assert_eq!(run.commands, [cli(&["list", "--format", "json"])]);
    }

    #[test]
    fn a_release_without_pane_terminals_asks_for_an_update() {
        let run = FakeRun {
            panes: r#"[{"window_id": 0, "pane_id": 3, "workspace": "default"}]"#,
            ..FakeRun::default()
        };

        assert_eq!(fallback_reason(run), "update WezTerm to 20230408 or later");
    }

    #[test]
    fn focus_on_linux_asks_the_user_to_switch_windows() {
        let mut run = FakeRun::default();

        let outcome = run.focus(Platform::Other).expect("focus succeeds");

        assert_eq!(outcome, JumpOutcome::FocusedWithHint(SWITCH_WINDOW_HINT));
        assert!(!run.commands.contains(&activate_app()));
    }

    #[test]
    fn focus_warns_when_another_window_may_come_forward() {
        let mut run = FakeRun {
            panes: r#"[
                {"window_id": 0, "pane_id": 3, "workspace": "default", "tty_name": null},
                {"window_id": 1, "pane_id": 4, "workspace": "default", "tty_name": null}
            ]"#,
            ..FakeRun::default()
        };

        let outcome = run.focus(Platform::MacOs).expect("focus succeeds");

        assert_eq!(outcome, JumpOutcome::FocusedWithHint(OTHER_WINDOW_HINT));
    }

    #[test]
    fn focus_names_the_workspace_the_user_must_switch_to() {
        let mut run = FakeRun {
            panes: r#"[{"window_id": 0, "pane_id": 3, "workspace": "agents", "tty_name": null}]"#,
            ..FakeRun::default()
        };

        let outcome = run.focus(Platform::MacOs).expect("focus succeeds");

        assert_eq!(
            outcome,
            JumpOutcome::AppActivatedBecause("switch WezTerm to workspace agents".into())
        );
    }

    fn fallback_reason(mut run: FakeRun) -> String {
        let outcome = run.focus(Platform::MacOs).expect("falls back to the app");
        assert_eq!(run.commands.last(), Some(&activate_app()));
        match outcome {
            JumpOutcome::AppActivatedBecause(reason) => reason,
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn a_program_that_cannot_be_spawned_counts_as_missing() {
        let error = CommandLine::new("/nonexistent/wezterm", ["cli"])
            .run_for_stdout()
            .expect_err("program is missing");

        assert_eq!(
            failure_reason(&error),
            "wezterm CLI not found; put `wezterm` on your PATH"
        );
    }

    #[test]
    fn an_old_wezterm_asks_for_an_update() {
        let run = FakeRun::failing("activate-pane", "error: unrecognized subcommand");

        assert_eq!(fallback_reason(run), "update WezTerm to 20230408 or later");
    }

    #[test]
    fn a_vanished_pane_brings_wezterm_forward_and_says_so() {
        let run = FakeRun {
            panes: "[]",
            ..FakeRun::default()
        };

        assert_eq!(
            fallback_reason(run),
            "WezTerm has no pane 3; it may belong to another WezTerm instance"
        );
    }

    #[test]
    fn an_unreachable_instance_reports_the_first_line_of_the_error() {
        let run = FakeRun::failing(" list ", "failed to connect to socket\nbacktrace");

        assert_eq!(fallback_reason(run), "failed to connect to socket");
    }

    #[test]
    fn linux_reports_the_reason_as_an_error() {
        let mut run = FakeRun::failing(" list ", "failed to connect to socket");

        let error = run.focus(Platform::Other).expect_err("nothing to raise");

        assert_eq!(error.to_string(), "failed to connect to socket");
    }

    #[test]
    fn find_program_uses_the_app_bundle_then_the_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let app_program = temp.path().join("wezterm");

        assert_eq!(find_program(&app_program), "wezterm");

        fs::write(&app_program, "").expect("write program");
        assert_eq!(
            find_program(&app_program),
            app_program.display().to_string()
        );
    }
}
