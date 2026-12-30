//! What a session is waiting on, as far as its transcripts say.

#[derive(Debug, Clone, PartialEq)]
pub struct PendingRequest {
    pub tool_use_id: String,
    pub tool_name: String,
    pub origin: RequestOrigin,
    pub detail: RequestDetail,
    /// The size cap cut the captured text, so what is shown is not everything being asked.
    pub is_truncated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RequestOrigin {
    MainThread,
    Subagent { name: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RequestDetail {
    Command {
        text: String,
        cwd: Option<String>,
    },
    Path {
        path: String,
        /// `None` for tools that do not edit lines.
        changes: Option<LineChanges>,
    },
    Url(String),
    /// One `name: value` line per argument of a tool lek has no special view for.
    Arguments(String),
    Question {
        text: String,
        options: Vec<String>,
    },
    /// The markdown plan of an `ExitPlanMode` call.
    Plan {
        text: String,
    },
    /// A plan that is waiting, whose text could not be found.
    PlanUnavailable {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineChanges {
    pub added: usize,
    pub removed: usize,
}

/// The unanswered tool calls of a session that could be what it waits on. The terminal shows
/// one prompt at a time and the transcript does not say which, so several candidates are
/// never narrowed down by guessing.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum PendingRequests {
    #[default]
    None,
    One(PendingRequest),
    Several {
        count: usize,
    },
}

pub(crate) const EXIT_PLAN_MODE_TOOL: &str = "ExitPlanMode";

const MCP_PREFIX: &str = "mcp__";
const MCP_PLUGIN_PREFIX: &str = "plugin_";

/// A tool's name as shown to people: `server › tool` for an MCP tool, else the name itself.
pub(crate) fn tool_label(tool_name: &str) -> String {
    match mcp_server_and_tool(tool_name) {
        Some((server, tool)) => format!("{} › {tool}", server_label(server)),
        None => tool_name.to_owned(),
    }
}

pub(crate) fn is_mcp_tool(tool_name: &str) -> bool {
    mcp_server_and_tool(tool_name).is_some()
}

fn mcp_server_and_tool(tool_name: &str) -> Option<(&str, &str)> {
    tool_name.strip_prefix(MCP_PREFIX)?.split_once("__")
}

/// Claude Code names a plugin's server `plugin_<plugin>_<server>`, and the two are often equal.
fn server_label(server: &str) -> &str {
    let Some(plugin_and_server) = server.strip_prefix(MCP_PLUGIN_PREFIX) else {
        return server;
    };
    plugin_and_server
        .match_indices('_')
        .map(|(at, _)| (&plugin_and_server[..at], &plugin_and_server[at + 1..]))
        .find(|(plugin, name)| plugin == name)
        .map_or(plugin_and_server, |(_, name)| name)
}

/// The first heading of a markdown plan, or else its first line of text.
pub(crate) fn plan_title(text: &str) -> &str {
    text.lines()
        .find_map(heading_text)
        .or_else(|| text.lines().map(str::trim).find(|line| !line.is_empty()))
        .unwrap_or_default()
}

pub(crate) fn heading_text(line: &str) -> Option<&str> {
    let text = line.trim_start_matches('#');
    let marker_length = line.len() - text.len();
    if marker_length == 0 || marker_length > 6 {
        return None;
    }
    text.strip_prefix(' ').map(str::trim)
}

impl PendingRequest {
    /// Whether the call hands a finished plan over for confirmation, whatever is known of
    /// the plan's text.
    pub fn is_plan(&self) -> bool {
        self.tool_name == EXIT_PLAN_MODE_TOOL
    }
}

impl PendingRequests {
    pub fn from_candidates(mut candidates: Vec<PendingRequest>) -> Self {
        match candidates.len() {
            0 => Self::None,
            1 => Self::One(candidates.remove(0)),
            count => Self::Several { count },
        }
    }

    pub fn single(&self) -> Option<&PendingRequest> {
        match self {
            Self::One(request) => Some(request),
            Self::None | Self::Several { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(tool_use_id: &str) -> PendingRequest {
        PendingRequest {
            tool_use_id: tool_use_id.into(),
            tool_name: "Bash".into(),
            origin: RequestOrigin::MainThread,
            detail: RequestDetail::Arguments(String::new()),
            is_truncated: false,
        }
    }

    #[test]
    fn no_candidates_is_none() {
        assert_eq!(
            PendingRequests::from_candidates(vec![]),
            PendingRequests::None
        );
    }

    #[test]
    fn one_candidate_is_the_request() {
        let requests = PendingRequests::from_candidates(vec![request("a")]);

        assert_eq!(requests.single(), Some(&request("a")));
    }

    #[test]
    fn only_an_exit_plan_mode_call_is_a_plan() {
        let plan = PendingRequest {
            tool_name: EXIT_PLAN_MODE_TOOL.into(),
            ..request("a")
        };

        assert!(plan.is_plan());
        assert!(!request("b").is_plan());
    }

    #[test]
    fn an_mcp_tool_reads_as_server_and_tool() {
        assert_eq!(tool_label("mcp__db__run_query"), "db › run_query");
    }

    #[test]
    fn a_plugin_server_drops_the_repeated_plugin_name() {
        assert_eq!(
            tool_label("mcp__plugin_atlassian_atlassian__getJiraIssue"),
            "atlassian › getJiraIssue"
        );
        assert_eq!(
            tool_label("mcp__plugin_data_dog_data_dog__search"),
            "data_dog › search"
        );
        assert_eq!(
            tool_label("mcp__plugin_datadog_mcp__search"),
            "datadog_mcp › search"
        );
    }

    #[test]
    fn other_tools_keep_their_name() {
        assert_eq!(tool_label("Bash"), "Bash");
        assert_eq!(tool_label("mcp__incomplete"), "mcp__incomplete");
    }

    #[test]
    fn several_candidates_are_counted_not_chosen() {
        let requests = PendingRequests::from_candidates(vec![request("a"), request("b")]);

        assert_eq!(requests, PendingRequests::Several { count: 2 });
        assert_eq!(requests.single(), None);
    }
}
