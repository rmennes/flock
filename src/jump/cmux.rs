use super::PromptKey;
use super::command::{self, CommandLine};

const CMUX_APP_BUNDLE_ID: &str = "com.cmuxterm.app";

pub(super) fn focus(workspace_id: &str) -> anyhow::Result<()> {
    command::run_all(&focus_commands(workspace_id))
}

pub(super) fn send_key(workspace_id: &str, key: PromptKey) -> anyhow::Result<()> {
    send_key_command(workspace_id, key).run()?;
    Ok(())
}

fn send_key_command(workspace_id: &str, key: PromptKey) -> CommandLine {
    CommandLine::new(
        "cmux",
        ["send-key", "--workspace", workspace_id, key.name()],
    )
}

fn focus_commands(workspace_id: &str) -> Vec<CommandLine> {
    vec![
        CommandLine::new("cmux", ["workspace", "select", workspace_id]),
        CommandLine::activate_app(CMUX_APP_BUNDLE_ID),
    ]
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
    fn focus_commands_select_the_workspace_and_raise_the_app() {
        let commands: Vec<String> = focus_commands("ws-1")
            .iter()
            .map(ToString::to_string)
            .collect();

        assert_eq!(
            commands,
            ["cmux workspace select ws-1", "open -b com.cmuxterm.app"]
        );
    }

    #[test]
    fn send_key_command_types_the_allow_key_into_the_workspace() {
        assert_eq!(
            send_key_command("ws-1", PromptKey::AllowOnce),
            CommandLine::new("cmux", ["send-key", "--workspace", "ws-1", "1"])
        );
    }
}
