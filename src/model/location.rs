use serde::Serialize;

/// Where the agent's window lives, so a jump adapter can bring it to the front.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Location {
    Rex {
        block_id: String,
    },
    Cmux {
        workspace_id: String,
    },
    Tmux {
        pane: String,
    },
    Zellij {
        session: String,
        pane_id: String,
        /// The app the session was first started from, on macOS.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host_bundle_id: Option<String>,
    },
    #[serde(rename = "jetbrains")]
    JetBrains {
        bundle_id: String,
    },
    #[serde(rename = "vscode")]
    VsCode {
        bundle_id: String,
    },
    #[serde(rename = "iterm")]
    ITerm {
        tty: String,
    },
    Ghostty {
        tty: String,
    },
    Kitty {
        window_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        listen_on: Option<String>,
    },
    #[serde(rename = "wezterm")]
    WezTerm {
        pane_id: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        socket: Option<String>,
        /// The agent's terminal, which tells the pane's own process from an app
        /// that merely inherited the pane's markers.
        tty: String,
    },
    App {
        bundle_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Several windows could be the session's, and lek does not guess between them.
    Ambiguous {
        window_count: usize,
    },
    #[default]
    Unknown,
}

impl Location {
    /// Whether a prompt answer can be sent as a key press to the agent's window.
    pub(crate) fn supports_prompt_keys(&self) -> bool {
        match self {
            Location::Rex { .. } | Location::Cmux { .. } | Location::Tmux { .. } => true,
            Location::Zellij { .. }
            | Location::JetBrains { .. }
            | Location::VsCode { .. }
            | Location::ITerm { .. }
            | Location::Ghostty { .. }
            | Location::Kitty { .. }
            | Location::WezTerm { .. }
            | Location::App { .. }
            | Location::Ambiguous { .. }
            | Location::Unknown => false,
        }
    }
}
