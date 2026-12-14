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
    /// Compact JSON of the input of a tool flock has no special view for.
    Raw(String),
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
            detail: RequestDetail::Raw(String::new()),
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
    fn several_candidates_are_counted_not_chosen() {
        let requests = PendingRequests::from_candidates(vec![request("a"), request("b")]);

        assert_eq!(requests, PendingRequests::Several { count: 2 });
        assert_eq!(requests.single(), None);
    }
}
