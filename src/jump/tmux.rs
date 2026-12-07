use super::command::{self, CommandLine};

/// Selects the pane's window and the pane itself. When flock runs inside tmux, its own
/// client also switches to the pane's session; otherwise whichever client shows that
/// session follows along.
pub fn focus(pane: &str) -> anyhow::Result<()> {
    if std::env::var_os("TMUX").is_some() {
        switch_client_command(pane).run()?;
    }
    command::run_all(&select_commands(pane))
}

fn switch_client_command(pane: &str) -> CommandLine {
    CommandLine::new("tmux", ["switch-client", "-t", pane])
}

fn select_commands(pane: &str) -> Vec<CommandLine> {
    vec![
        CommandLine::new("tmux", ["select-window", "-t", pane]),
        CommandLine::new("tmux", ["select-pane", "-t", pane]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_client_targets_the_pane() {
        assert_eq!(
            switch_client_command("%3").to_string(),
            "tmux switch-client -t %3"
        );
    }

    #[test]
    fn select_commands_select_window_then_pane() {
        let commands: Vec<String> = select_commands("%3")
            .iter()
            .map(ToString::to_string)
            .collect();

        assert_eq!(
            commands,
            ["tmux select-window -t %3", "tmux select-pane -t %3"]
        );
    }
}
