use super::PromptKey;
use super::command::{self, Platform};
use crate::command_line::CommandLine;

const CMUX_APP_BUNDLE_ID: &str = "com.cmuxterm.app";

pub(super) fn focus(workspace_id: &str) -> anyhow::Result<()> {
    command::run_all(&focus_commands(workspace_id, Platform::current()))
}

pub(super) fn send_key(workspace_id: &str, key: PromptKey) -> anyhow::Result<()> {
    send_key_command(workspace_id, key).run_and_wait()
}

pub(super) fn capture_screen(workspace_id: &str) -> anyhow::Result<String> {
    capture_command(workspace_id).run_for_stdout()
}

fn capture_command(workspace_id: &str) -> CommandLine {
    CommandLine::new("cmux", ["read-screen", "--workspace", workspace_id])
}

fn send_key_command(workspace_id: &str, key: PromptKey) -> CommandLine {
    CommandLine::new(
        "cmux",
        ["send-key", "--workspace", workspace_id, key.name()],
    )
}

fn focus_commands(workspace_id: &str, platform: Platform) -> Vec<CommandLine> {
    [
        Some(CommandLine::new(
            "cmux",
            ["workspace", "select", workspace_id],
        )),
        command::activate_app_on(CMUX_APP_BUNDLE_ID, platform),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_key_command_targets_the_workspace() {
        assert_eq!(
            send_key_command("ws-1", PromptKey::Deny).to_string(),
            "cmux send-key --workspace ws-1 escape"
        );
    }

    #[test]
    fn capture_command_reads_the_workspaces_screen() {
        assert_eq!(
            capture_command("ws-1").to_string(),
            "cmux read-screen --workspace ws-1"
        );
    }

    #[test]
    fn focus_commands_select_the_workspace_and_raise_the_app_on_macos() {
        let commands: Vec<String> = focus_commands("ws-1", Platform::MacOs)
            .iter()
            .map(ToString::to_string)
            .collect();

        assert_eq!(
            commands,
            ["cmux workspace select ws-1", "open -b com.cmuxterm.app"]
        );
    }

    #[test]
    fn focus_commands_only_select_the_workspace_on_other_platforms() {
        let commands: Vec<String> = focus_commands("ws-1", Platform::Other)
            .iter()
            .map(ToString::to_string)
            .collect();

        assert_eq!(commands, ["cmux workspace select ws-1"]);
    }

    #[test]
    fn send_key_command_types_the_allow_key_into_the_workspace() {
        assert_eq!(
            send_key_command("ws-1", PromptKey::AllowOnce),
            CommandLine::new("cmux", ["send-key", "--workspace", "ws-1", "1"])
        );
    }
}
