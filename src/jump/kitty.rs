use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};

use super::JumpOutcome;
use super::command::{self, Platform};
use super::locate::Environment;
use crate::command_line::CommandLine;
use crate::model::Location;

const KITTY_APP_BUNDLE_ID: &str = "net.kovidgoyal.kitty";
const KITTY_TERM: &str = "xterm-kitty";
const MACOS_APP_KITTEN: &str = "kitty.app/Contents/MacOS/kitten";
const LINUX_INSTALLER_KITTEN: &str = ".local/kitty.app/bin/kitten";

const REMOTE_CONTROL_OFF_REASON: &str =
    "to reach the tab, set up kitty remote control (see flock's README) and restart kitty";
const PERMISSION_REASON: &str =
    "kitty refused: allow focus-window in kitty.conf (see flock's README)";
const NOT_RAISED_HINT: &str = "switch to kitty: its window is focused but could not be raised";
const KITTEN_MISSING_REASON: &str = "kitten not found: add kitty's kitten to your PATH";

#[derive(Clone, Copy)]
struct KittyWindow<'a> {
    id: &'a str,
    listen_on: Option<&'a str>,
}

/// Requiring kitty's `TERM` rules out most terminals started from kitty, which set their
/// own. Zellij keeps it, so multiplexers must be checked first. The caller must also require
/// a controlling terminal, which an app launched from kitty does not have.
pub(super) fn location(environment: &Environment) -> Option<Location> {
    if environment.get("TERM") != Some(KITTY_TERM) {
        return None;
    }
    let window_id = environment
        .get("KITTY_WINDOW_ID")
        .filter(|id| id.bytes().all(|byte| byte.is_ascii_digit()))?;
    // An `fd:` address is a descriptor only the window's own processes hold.
    let listen_on = environment
        .get("KITTY_LISTEN_ON")
        .filter(|address| !address.starts_with("fd:"));
    Some(Location::Kitty {
        window_id: window_id.to_string(),
        listen_on: listen_on.map(str::to_string),
    })
}

pub(super) fn focus(window_id: &str, listen_on: Option<&str>) -> anyhow::Result<JumpOutcome> {
    let kitten = find_kitten(
        std::env::var_os("PATH").as_deref(),
        dirs::home_dir().as_deref(),
        Path::is_file,
    );
    focus_with(
        KittyWindow {
            id: window_id,
            listen_on,
        },
        kitten.as_deref(),
        Platform::current(),
        CommandLine::run_and_wait,
    )
}

fn focus_with(
    window: KittyWindow,
    kitten: Option<&Path>,
    platform: Platform,
    run: impl Fn(&CommandLine) -> anyhow::Result<()>,
) -> anyhow::Result<JumpOutcome> {
    let focused = match (window.listen_on, kitten) {
        (None, _) => Err(REMOTE_CONTROL_OFF_REASON.to_string()),
        (Some(_), None) => Err(KITTEN_MISSING_REASON.to_string()),
        (Some(listen_on), Some(kitten)) => run(&focus_command(kitten, listen_on, window.id))
            .map_err(|error| failure_reason(window.id, &error)),
    };
    // kitty raises its own window, but newer macOS may refuse an app activating itself.
    let activation = command::activate_app_on(KITTY_APP_BUNDLE_ID, platform);
    match (focused, activation) {
        (Ok(()), activation) => Ok(match activation.map(|activation| run(&activation)) {
            Some(Err(_)) => JumpOutcome::FocusedWithHint(NOT_RAISED_HINT),
            Some(Ok(())) | None => JumpOutcome::Focused,
        }),
        (Err(reason), Some(activation)) => {
            run(&activation).with_context(|| reason.clone())?;
            Ok(JumpOutcome::AppActivatedBecause(reason))
        }
        (Err(reason), None) => bail!(reason),
    }
}

/// `--use-password never` because a password kitty does not know makes it ask the user
/// in a kitty window, and `kitten` waits two minutes for the answer.
fn focus_command(kitten: &Path, listen_on: &str, window_id: &str) -> CommandLine {
    CommandLine::new(
        kitten.display().to_string(),
        [
            "@",
            "--to",
            listen_on,
            "--use-password",
            "never",
            "focus-window",
            "--match",
            &format!("id:{window_id}"),
        ],
    )
}

fn failure_reason(window_id: &str, error: &anyhow::Error) -> String {
    let message = format!("{error:#}");
    if message.contains("Remote control is") {
        return PERMISSION_REASON.to_string();
    }
    if message.contains("No matching windows") {
        return format!("kitty has no window {window_id}: it may have been closed");
    }
    format!("kitty remote control failed: {message}")
}

/// `PATH` first, then where kitty's macOS app and Linux installer put it.
fn find_kitten(
    path_variable: Option<&OsStr>,
    home: Option<&Path>,
    is_file: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let on_path = path_variable
        .into_iter()
        .flat_map(std::env::split_paths)
        .map(|directory| directory.join("kitten"));
    let installed = [
        Some(Path::new("/Applications").join(MACOS_APP_KITTEN)),
        home.map(|home| home.join("Applications").join(MACOS_APP_KITTEN)),
        home.map(|home| home.join(LINUX_INSTALLER_KITTEN)),
    ];
    on_path
        .chain(installed.into_iter().flatten())
        .find(|candidate| is_file(candidate))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use anyhow::anyhow;

    use super::*;

    const SOCKET: &str = "unix:/tmp/kitty-501";

    fn kitty_location(entries: &[&str]) -> Option<Location> {
        location(&Environment::from_entries(entries))
    }

    struct Jump {
        outcome: anyhow::Result<JumpOutcome>,
        commands: Vec<String>,
    }

    fn jump_on(
        platform: Platform,
        listen_on: Option<&str>,
        kitten: Option<&str>,
        kitten_error: Option<&str>,
    ) -> Jump {
        let commands = RefCell::new(Vec::new());
        let outcome = focus_with(
            KittyWindow { id: "7", listen_on },
            kitten.map(Path::new),
            platform,
            |command| {
                commands.borrow_mut().push(command.to_string());
                match kitten_error {
                    Some(message) if command.program != "open" => Err(anyhow!("{message}")),
                    _ => Ok(()),
                }
            },
        );
        Jump {
            outcome,
            commands: commands.into_inner(),
        }
    }

    fn activated_because(jump: Jump) -> String {
        match jump.outcome.expect("kitty comes forward") {
            JumpOutcome::AppActivatedBecause(reason) => reason,
            other => panic!("expected a reason, got {other:?}"),
        }
    }

    #[test]
    fn location_reads_the_window_and_socket() {
        let found = kitty_location(&[
            "TERM=xterm-kitty",
            "KITTY_WINDOW_ID=7",
            "KITTY_LISTEN_ON=unix:/tmp/kitty-501",
        ]);

        assert_eq!(
            found,
            Some(Location::Kitty {
                window_id: "7".into(),
                listen_on: Some(SOCKET.into())
            })
        );
    }

    #[test]
    fn location_drops_a_descriptor_address_that_flock_cannot_use() {
        let found = kitty_location(&[
            "TERM=xterm-kitty",
            "KITTY_WINDOW_ID=7",
            "KITTY_LISTEN_ON=fd:11",
        ]);

        assert_eq!(
            found,
            Some(Location::Kitty {
                window_id: "7".into(),
                listen_on: None
            })
        );
    }

    #[test]
    fn location_ignores_kitty_variables_leaked_into_another_terminal() {
        let found = kitty_location(&["TERM=xterm-256color", "KITTY_WINDOW_ID=7"]);

        assert_eq!(found, None);
    }

    #[test]
    fn location_rejects_a_window_id_that_is_not_a_number() {
        assert_eq!(
            kitty_location(&["TERM=xterm-kitty", "KITTY_WINDOW_ID=7 or all"]),
            None
        );
    }

    #[test]
    fn focus_targets_the_window_without_a_password_then_raises_kitty() {
        let jump = jump_on(Platform::MacOs, Some(SOCKET), Some("/bin/kitten"), None);

        assert_eq!(jump.outcome.expect("jumps"), JumpOutcome::Focused);
        assert_eq!(
            jump.commands,
            [
                "/bin/kitten @ --to unix:/tmp/kitty-501 --use-password never focus-window --match id:7",
                "open -b net.kovidgoyal.kitty",
            ]
        );
    }

    #[test]
    fn focus_on_linux_leaves_raising_to_kitty() {
        let jump = jump_on(Platform::Other, Some(SOCKET), Some("/bin/kitten"), None);

        assert_eq!(jump.outcome.expect("jumps"), JumpOutcome::Focused);
        assert_eq!(jump.commands.len(), 1);
    }

    #[test]
    fn focus_without_a_socket_raises_kitty_and_says_how_to_enable_it() {
        let jump = jump_on(Platform::MacOs, None, Some("/bin/kitten"), None);

        assert_eq!(jump.commands, ["open -b net.kovidgoyal.kitty"]);
        assert_eq!(activated_because(jump), REMOTE_CONTROL_OFF_REASON);
    }

    #[test]
    fn focus_without_kitten_says_it_is_missing() {
        let jump = jump_on(Platform::MacOs, Some(SOCKET), None, None);

        assert_eq!(activated_because(jump), KITTEN_MISSING_REASON);
    }

    #[test]
    fn focus_refused_by_kitty_names_the_permission() {
        let jump = jump_on(
            Platform::MacOs,
            Some(SOCKET),
            Some("/bin/kitten"),
            Some("kitten failed: Error: Remote control is disabled"),
        );

        assert_eq!(activated_because(jump), PERMISSION_REASON);
    }

    #[test]
    fn focus_of_a_closed_window_says_so() {
        let jump = jump_on(
            Platform::MacOs,
            Some(SOCKET),
            Some("/bin/kitten"),
            Some("kitten failed: Error: No matching windows for expression: id:7"),
        );

        assert_eq!(
            activated_because(jump),
            "kitty has no window 7: it may have been closed"
        );
    }

    #[test]
    fn focus_reports_any_other_kitten_failure() {
        let jump = jump_on(
            Platform::MacOs,
            Some(SOCKET),
            Some("/bin/kitten"),
            Some("connection refused"),
        );

        assert_eq!(
            activated_because(jump),
            "kitty remote control failed: connection refused"
        );
    }

    #[test]
    fn focus_failure_on_linux_is_an_error_with_the_reason() {
        let jump = jump_on(Platform::Other, None, Some("/bin/kitten"), None);

        let error = jump.outcome.expect_err("nothing to bring forward");

        assert_eq!(error.to_string(), REMOTE_CONTROL_OFF_REASON);
        assert!(jump.commands.is_empty());
    }

    fn jump_with_failing_open(listen_on: Option<&str>) -> anyhow::Result<JumpOutcome> {
        focus_with(
            KittyWindow { id: "7", listen_on },
            Some(Path::new("/bin/kitten")),
            Platform::MacOs,
            |command| match command.program.as_str() {
                "open" => Err(anyhow!("open failed")),
                _ => Ok(()),
            },
        )
    }

    #[test]
    fn a_focused_window_that_cannot_be_raised_gets_a_hint() {
        let outcome = jump_with_failing_open(Some(SOCKET)).expect("the window has focus");

        assert_eq!(outcome, JumpOutcome::FocusedWithHint(NOT_RAISED_HINT));
    }

    #[test]
    fn a_failed_activation_keeps_the_setup_reason() {
        let error = jump_with_failing_open(None).expect_err("nothing came forward");

        assert_eq!(error.to_string(), REMOTE_CONTROL_OFF_REASON);
        assert_eq!(error.root_cause().to_string(), "open failed");
    }

    #[test]
    fn find_kitten_prefers_the_one_on_path() {
        let found = find_kitten(Some(OsStr::new("/a:/b")), None, |path| {
            path.starts_with("/b") || path.starts_with("/Applications")
        });

        assert_eq!(found, Some(PathBuf::from("/b/kitten")));
    }

    #[test]
    fn find_kitten_falls_back_to_the_install_locations() {
        let installed = Path::new("/home/me/.local/kitty.app/bin/kitten");

        let found = find_kitten(None, Some(Path::new("/home/me")), |path| path == installed);

        assert_eq!(found.as_deref(), Some(installed));
    }

    #[test]
    fn find_kitten_reports_none_when_it_is_nowhere() {
        assert_eq!(find_kitten(None, None, |_| false), None);
    }
}
