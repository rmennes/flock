use super::command::{self, CommandLine};

const CMUX_APP_BUNDLE_ID: &str = "com.cmuxterm.app";

pub fn focus(workspace_id: &str) -> anyhow::Result<()> {
    command::run_all(&focus_commands(workspace_id))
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
}
