use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Deserialize;

use super::command::{self, Platform};
use super::{JumpOutcome, PromptKey};
use crate::command_line::CommandLine;

const REX_APP_BUNDLE_ID: &str = "com.superlogical.rex";
const REMOTE_CONTROL_OFF_ERROR: &str = "is not accepting actions";
const REMOTE_CONTROL_HINT: &str = "enable Rex Remote Control to switch sessions";

/// Focuses the block and its tab, brings the Rex app to the front, then asks the app
/// to show the block's session. That last step is a client action, which Rex refuses
/// unless Remote Control is on in its settings, so it runs after the parts that
/// always work.
pub(super) fn focus(block_id: &str) -> anyhow::Result<JumpOutcome> {
    let rex = rex_program();
    let placement = inspect_placement(&rex, block_id)?;
    command::run_all(&focus_commands(
        &rex,
        block_id,
        &placement,
        Platform::current(),
    ))?;
    match select_session_command(&rex, &placement).run_and_wait() {
        Ok(()) => Ok(JumpOutcome::Focused),
        Err(error) if is_remote_control_off(&error) => {
            Ok(JumpOutcome::FocusedWithHint(REMOTE_CONTROL_HINT))
        }
        Err(error) => {
            Err(error
                .context("focused the Rex pane, but the Rex app did not switch to its session"))
        }
    }
}

/// The session scope comes from inspecting the block first, as focusing does.
pub(super) fn send_key(block_id: &str, key: PromptKey) -> anyhow::Result<()> {
    let rex = rex_program();
    let placement = inspect_placement(&rex, block_id)?;
    send_key_command(&rex, block_id, &placement, key)
        .run_and_wait()
        .context("sending the key through Rex")
}

/// Scrollback is included, so the caller reads only the bottom of the text.
pub(super) fn capture_screen(block_id: &str) -> anyhow::Result<String> {
    let rex = rex_program();
    let placement = inspect_placement(&rex, block_id)?;
    capture_command(&rex, block_id, &placement)
        .run_for_stdout()
        .context("capturing the screen through Rex")
}

fn capture_command(rex: &str, block_id: &str, placement: &BlockPlacement) -> CommandLine {
    rex_command(
        rex,
        &[
            "block",
            "capture",
            "-b",
            block_id,
            "-s",
            placement.session_id.as_str(),
            "--trim",
        ],
    )
}

fn send_key_command(
    rex: &str,
    block_id: &str,
    placement: &BlockPlacement,
    key: PromptKey,
) -> CommandLine {
    rex_command(
        rex,
        &[
            "block",
            "send-key",
            "-b",
            block_id,
            "-s",
            placement.session_id.as_str(),
            key.name(),
        ],
    )
}

fn is_remote_control_off(select_error: &anyhow::Error) -> bool {
    select_error.to_string().contains(REMOTE_CONTROL_OFF_ERROR)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockPlacement {
    session_id: String,
    window_id: Option<String>,
}

#[derive(Deserialize)]
struct InspectedBlock {
    session_id: String,
    block: InspectedBlockDetails,
}

#[derive(Deserialize)]
struct InspectedBlockDetails {
    window_id: Option<String>,
}

fn inspect_placement(rex: &str, block_id: &str) -> anyhow::Result<BlockPlacement> {
    let inspect_output = inspect_command(rex, block_id)
        .run_for_stdout()
        .context("finding the Rex block")?;
    parse_placement(&inspect_output)
}

fn parse_placement(inspect_json: &str) -> anyhow::Result<BlockPlacement> {
    let inspected: InspectedBlock =
        serde_json::from_str(inspect_json).context("parsing `rex block inspect` output")?;
    Ok(BlockPlacement {
        session_id: inspected.session_id,
        window_id: inspected.block.window_id,
    })
}

/// Rex puts its CLI on `PATH` only inside its own panes, so flock running in another
/// terminal finds it in the app's install location.
fn rex_program() -> String {
    let candidates = [
        std::env::var_os("REX_BIN_DIR").map(|bin_dir| PathBuf::from(bin_dir).join("rex")),
        dirs::data_dir().map(|data_dir| default_install_path(&data_dir)),
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
        .map_or_else(|| "rex".to_string(), |path| path.display().to_string())
}

fn default_install_path(data_dir: &Path) -> PathBuf {
    data_dir
        .join("com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex")
}

/// `--autostart=false` keeps a jump from starting a fresh, empty Rex server.
fn rex_command(rex: &str, args: &[&str]) -> CommandLine {
    CommandLine::new(rex, ["--autostart=false"].iter().chain(args).copied())
}

fn inspect_command(rex: &str, block_id: &str) -> CommandLine {
    rex_command(rex, &["block", "inspect", block_id, "--json"])
}

fn focus_commands(
    rex: &str,
    block_id: &str,
    placement: &BlockPlacement,
    platform: Platform,
) -> Vec<CommandLine> {
    let session_id = placement.session_id.as_str();
    let focus_window = placement
        .window_id
        .as_deref()
        .map(|window_id| rex_command(rex, &["window", "focus", window_id, "-s", session_id]));
    let focus_block = rex_command(rex, &["block", "focus", block_id, "-s", session_id]);
    focus_window
        .into_iter()
        .chain([focus_block])
        .chain(command::activate_app_on(REX_APP_BUNDLE_ID, platform))
        .collect()
}

fn select_session_command(rex: &str, placement: &BlockPlacement) -> CommandLine {
    let session_argument = format!("session_id={}", placement.session_id);
    let window_argument = placement
        .window_id
        .as_ref()
        .map(|window_id| format!("window_id={window_id}"));
    let args: Vec<&str> = ["do", "session.select", session_argument.as_str()]
        .into_iter()
        .chain(window_argument.as_deref())
        .collect();
    rex_command(rex, &args)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSPECT_OUTPUT: &str = r#"{
        "session_id": "session:01a1",
        "block": {
            "block_id": "block:01a2",
            "placement": "placed",
            "window_id": "window:01a3"
        },
        "api": {}
    }"#;

    fn placed_block() -> BlockPlacement {
        BlockPlacement {
            session_id: "session:01a1".into(),
            window_id: Some("window:01a3".into()),
        }
    }

    fn unplaced_block() -> BlockPlacement {
        BlockPlacement {
            session_id: "session:01a1".into(),
            window_id: None,
        }
    }

    fn command_texts(commands: &[CommandLine]) -> Vec<String> {
        commands.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn parse_placement_reads_session_and_window() {
        let placement = parse_placement(INSPECT_OUTPUT).expect("valid inspect output");

        assert_eq!(placement, placed_block());
    }

    #[test]
    fn parse_placement_accepts_a_block_without_a_window() {
        let placement = parse_placement(r#"{"session_id": "session:01a1", "block": {}}"#)
            .expect("valid inspect output");

        assert_eq!(placement, unplaced_block());
    }

    #[test]
    fn parse_placement_rejects_unexpected_output() {
        assert!(parse_placement("block not found").is_err());
    }

    #[test]
    fn inspect_command_asks_for_json_without_starting_a_server() {
        assert_eq!(
            inspect_command("rex", "block:01a2").to_string(),
            "rex --autostart=false block inspect block:01a2 --json"
        );
    }

    #[test]
    fn focus_commands_focus_the_tab_then_the_block_then_raise_the_app() {
        let commands = focus_commands("rex", "block:01a2", &placed_block(), Platform::MacOs);

        assert_eq!(
            command_texts(&commands),
            [
                "rex --autostart=false window focus window:01a3 -s session:01a1",
                "rex --autostart=false block focus block:01a2 -s session:01a1",
                "open -b com.superlogical.rex",
            ]
        );
    }

    #[test]
    fn focus_commands_do_not_raise_the_app_on_other_platforms() {
        let commands = focus_commands("rex", "block:01a2", &placed_block(), Platform::Other);

        assert_eq!(
            command_texts(&commands),
            [
                "rex --autostart=false window focus window:01a3 -s session:01a1",
                "rex --autostart=false block focus block:01a2 -s session:01a1",
            ]
        );
    }

    #[test]
    fn focus_commands_skip_the_tab_when_the_block_has_no_window() {
        let commands = focus_commands("rex", "block:01a2", &unplaced_block(), Platform::MacOs);

        assert_eq!(
            command_texts(&commands),
            [
                "rex --autostart=false block focus block:01a2 -s session:01a1",
                "open -b com.superlogical.rex",
            ]
        );
    }

    #[test]
    fn send_key_command_targets_the_block_in_its_session() {
        assert_eq!(
            send_key_command("rex", "block:01a2", &placed_block(), PromptKey::AllowOnce)
                .to_string(),
            "rex --autostart=false block send-key -b block:01a2 -s session:01a1 1"
        );
    }

    #[test]
    fn select_session_command_shows_the_blocks_tab() {
        assert_eq!(
            select_session_command("rex", &placed_block()).to_string(),
            "rex --autostart=false do session.select session_id=session:01a1 window_id=window:01a3"
        );
    }

    #[test]
    fn select_session_command_without_a_window_shows_only_the_session() {
        assert_eq!(
            select_session_command("rex", &unplaced_block()).to_string(),
            "rex --autostart=false do session.select session_id=session:01a1"
        );
    }

    #[test]
    fn refused_client_action_means_remote_control_is_off() {
        let refusal = anyhow::anyhow!(
            "rex failed (exit status: 1): Error: Rex.app is not accepting actions. \
             Turn on Remote Control in its Settings under General."
        );

        assert!(is_remote_control_off(&refusal));
    }

    #[test]
    fn other_select_failures_are_not_mistaken_for_remote_control() {
        let failure = anyhow::anyhow!("rex failed (exit status: 1): Error: unknown session");

        assert!(!is_remote_control_off(&failure));
    }

    #[test]
    fn default_install_path_points_into_the_rex_server_app() {
        assert_eq!(
            default_install_path(Path::new("/Users/me/Library/Application Support")),
            PathBuf::from(
                "/Users/me/Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex"
            )
        );
    }

    #[test]
    fn rex_commands_never_start_a_server() {
        assert_eq!(
            rex_command("/opt/rex", &["block", "focus", "b1"]),
            CommandLine::new("/opt/rex", ["--autostart=false", "block", "focus", "b1"])
        );
    }

    #[test]
    fn send_key_command_presses_escape_to_deny() {
        assert_eq!(
            send_key_command("rex", "block:01a2", &placed_block(), PromptKey::Deny),
            CommandLine::new(
                "rex",
                [
                    "--autostart=false",
                    "block",
                    "send-key",
                    "-b",
                    "block:01a2",
                    "-s",
                    "session:01a1",
                    "escape",
                ]
            )
        );
    }

    #[test]
    fn send_key_command_ignores_the_blocks_window() {
        assert_eq!(
            send_key_command("rex", "block:01a2", &unplaced_block(), PromptKey::AllowOnce),
            send_key_command("rex", "block:01a2", &placed_block(), PromptKey::AllowOnce)
        );
    }

    #[test]
    fn capture_command_reads_the_blocks_trimmed_screen_in_its_session() {
        assert_eq!(
            capture_command("rex", "block:01a2", &placed_block()).to_string(),
            "rex --autostart=false block capture -b block:01a2 -s session:01a1 --trim"
        );
    }

    #[test]
    fn send_key_command_presses_the_chosen_option_number() {
        assert_eq!(
            send_key_command("rex", "block:01a2", &placed_block(), PromptKey::Option(2))
                .to_string(),
            "rex --autostart=false block send-key -b block:01a2 -s session:01a1 2"
        );
    }
}
