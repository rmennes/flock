use super::PromptKey;
use super::command;
use crate::command_line::CommandLine;

/// Selects the pane's window and the pane itself. When flock runs inside tmux, its own
/// client also switches to the pane's session; otherwise whichever client shows that
/// session follows along.
pub(super) fn focus(pane: &str) -> anyhow::Result<()> {
    if std::env::var_os("TMUX").is_some() {
        switch_client_command(pane).run_and_wait()?;
    }
    command::run_all(&select_commands(pane))
}

pub(super) fn send_key(pane: &str, key: PromptKey) -> anyhow::Result<()> {
    send_key_command(pane, key).run_and_wait()
}

/// The visible screen only: the plan dialog is always on it while it waits.
pub(super) fn capture_screen(pane: &str) -> anyhow::Result<String> {
    capture_command(pane).run_for_stdout()
}

fn capture_command(pane: &str) -> CommandLine {
    CommandLine::new("tmux", ["capture-pane", "-p", "-t", pane])
}

fn send_key_command(pane: &str, key: PromptKey) -> CommandLine {
    CommandLine::new("tmux", ["send-keys", "-t", pane, key.tmux_name()])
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
    fn send_key_command_types_the_allow_key_into_the_pane() {
        assert_eq!(
            send_key_command("%3", PromptKey::AllowOnce).to_string(),
            "tmux send-keys -t %3 1"
        );
    }

    #[test]
    fn send_key_command_presses_escape_to_deny() {
        assert_eq!(
            send_key_command("%3", PromptKey::Deny).to_string(),
            "tmux send-keys -t %3 Escape"
        );
    }

    #[test]
    fn capture_command_prints_the_panes_screen() {
        assert_eq!(
            capture_command("%3").to_string(),
            "tmux capture-pane -p -t %3"
        );
    }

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

    #[test]
    fn allow_and_deny_are_separate_arguments_of_one_send_keys_call() {
        assert_eq!(
            send_key_command("%3", PromptKey::AllowOnce),
            CommandLine::new("tmux", ["send-keys", "-t", "%3", "1"])
        );
        assert_eq!(
            send_key_command("%3", PromptKey::Deny),
            CommandLine::new("tmux", ["send-keys", "-t", "%3", "Escape"])
        );
    }
}
