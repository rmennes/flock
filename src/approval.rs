//! Answering a permission prompt from the dashboard, and the guards that decide when doing so
//! is safe.

use std::fmt;

use crate::jump::{PlanChoice, PromptKey, approve_plan, cancel_plan, send_prompt_key};
use crate::model::{Agent, Attention, Location, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
    /// Picks the plan dialog option that matches the choice, wherever the host numbers it.
    ApprovePlan(PlanChoice),
    /// Escape on the plan dialog: the agent stays in plan mode.
    CancelPlan,
}

impl Decision {
    pub fn send(self, agent: Agent, location: &Location) -> anyhow::Result<()> {
        match agent {
            Agent::Claude => self.send_to_claude_dialog(location),
            Agent::OpenCode => anyhow::bail!("can't answer prompts of an OpenCode session"),
        }
    }

    fn send_to_claude_dialog(self, location: &Location) -> anyhow::Result<()> {
        match self {
            Self::Allow => send_prompt_key(location, PromptKey::AllowOnce),
            Self::Deny => send_prompt_key(location, PromptKey::Deny),
            Self::ApprovePlan(choice) => approve_plan(location, choice),
            Self::CancelPlan => cancel_plan(location),
        }
    }

    pub fn verb(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
            Self::ApprovePlan(_) => "approve plan",
            Self::CancelPlan => "cancel plan",
        }
    }

    pub fn past_tense(self) -> &'static str {
        match self {
            Self::Allow => "allowed",
            Self::Deny => "denied",
            Self::ApprovePlan(_) => "approved the plan of",
            Self::CancelPlan => "cancelled the plan of",
        }
    }
}

/// How much of the pending request the user can currently read on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RequestVisibility {
    Hidden(Reveal),
    Visible(Reveal),
    FullDetail,
}

/// How the user brings a request that is not in full view onto the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reveal {
    OpenDetailView,
    ScrollToTop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    NoSessionRowSelected,
    NotWaitingForPermission,
    UnsupportedTerminal,
    UnsupportedAgent,
    RequestUnknown,
    RequestNotOnScreen(Reveal),
    RequestCutOff(Reveal),
    RequestChanged,
}

impl Refusal {
    /// Whether the selected row is simply not something a prompt answer applies to.
    pub(crate) fn is_irrelevant(self) -> bool {
        matches!(
            self,
            Self::NoSessionRowSelected | Self::NotWaitingForPermission
        )
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::NoSessionRowSelected => "select a session row first",
            Self::NotWaitingForPermission => "not waiting for a permission prompt",
            Self::UnsupportedTerminal => "can't answer prompts in this terminal · enter to jump",
            Self::UnsupportedAgent => "can't answer prompts for this agent",
            Self::RequestUnknown => "can't read request · enter to jump",
            Self::RequestNotOnScreen(Reveal::OpenDetailView) => {
                "request not on screen · show the detail panel or press tab"
            }
            Self::RequestNotOnScreen(Reveal::ScrollToTop) => {
                "request not on screen · g scrolls to it"
            }
            Self::RequestCutOff(Reveal::OpenDetailView) => {
                "request is cut off · tab to see it all before allowing"
            }
            Self::RequestCutOff(Reveal::ScrollToTop) => {
                "request is cut off · g scrolls to it before allowing"
            }
            Self::RequestChanged => "request changed — review it",
        };
        formatter.write_str(message)
    }
}

/// The request the user was looking at when they decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DisplayedRequest {
    pub session_id: String,
    pub tool_use_id: String,
    pub attention: Attention,
}

impl DisplayedRequest {
    pub(crate) fn is_plan(&self) -> bool {
        self.attention == Attention::NeedsPlan
    }
}

/// The keys sent are specific to Claude's dialogs, so each agent is admitted explicitly.
pub(crate) fn answers_prompts_of(agent: Agent) -> bool {
    match agent {
        Agent::Claude => true,
        Agent::OpenCode => false,
    }
}

/// Checks that `decision` may be sent for what `session` shows right now.
pub(crate) fn check_displayed(
    session: &Session,
    visibility: RequestVisibility,
    decision: Decision,
) -> Result<DisplayedRequest, Refusal> {
    if !matches!(
        session.attention,
        Attention::NeedsPermission | Attention::NeedsPlan
    ) {
        return Err(Refusal::NotWaitingForPermission);
    }
    if !answers_prompts_of(session.agent) {
        return Err(Refusal::UnsupportedAgent);
    }
    if !session.location.supports_prompt_keys() {
        return Err(Refusal::UnsupportedTerminal);
    }
    let request = session
        .pending_requests
        .single()
        .ok_or(Refusal::RequestUnknown)?;
    match visibility {
        RequestVisibility::Hidden(reveal) => return Err(Refusal::RequestNotOnScreen(reveal)),
        RequestVisibility::Visible(reveal)
            if decision == Decision::Allow && request.is_truncated =>
        {
            return Err(Refusal::RequestCutOff(reveal));
        }
        RequestVisibility::Visible(_) | RequestVisibility::FullDetail => {}
    }
    Ok(DisplayedRequest {
        session_id: session.session_id.clone(),
        tool_use_id: request.tool_use_id.clone(),
        attention: session.attention,
    })
}

/// Checks, against a fresh read, that the session still waits on the request the user saw.
/// `session` is `None` when it has ended since.
pub(crate) fn check_unchanged(
    session: Option<&Session>,
    displayed: &DisplayedRequest,
) -> Result<(), Refusal> {
    let still_waiting_on_it = session.is_some_and(|session| {
        session.attention == displayed.attention
            && session
                .pending_requests
                .single()
                .is_some_and(|request| request.tool_use_id == displayed.tool_use_id)
    });
    if still_waiting_on_it {
        Ok(())
    } else {
        Err(Refusal::RequestChanged)
    }
}

/// The footer text for the answers currently possible, `None` when the selected row has no
/// prompt to answer.
pub(crate) fn footer_hints(
    allow: Result<DisplayedRequest, Refusal>,
    deny: Result<DisplayedRequest, Refusal>,
) -> Option<String> {
    match (allow, deny) {
        (Ok(allow), Ok(_)) => Some(format!("{}  {}", allow_hint(&allow), deny_hint(&allow))),
        (Ok(allow), Err(refusal)) => Some(format!("{}  {refusal}", allow_hint(&allow))),
        (Err(refusal), Ok(deny)) => Some(format!("{}  {refusal}", deny_hint(&deny))),
        (Err(refusal), Err(_)) if refusal.is_irrelevant() => None,
        (Err(refusal), Err(_)) => Some(refusal.to_string()),
    }
}

fn allow_hint(displayed: &DisplayedRequest) -> &'static str {
    if displayed.is_plan() {
        "a approve plan"
    } else {
        "a allow"
    }
}

fn deny_hint(displayed: &DisplayedRequest) -> &'static str {
    if displayed.is_plan() {
        "D cancel plan"
    } else {
        "D deny"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pending_request::{PendingRequest, PendingRequests, RequestDetail, RequestOrigin};

    const ON_SCREEN: RequestVisibility = RequestVisibility::Visible(Reveal::OpenDetailView);

    fn request(tool_use_id: &str, is_truncated: bool) -> PendingRequest {
        PendingRequest {
            tool_use_id: tool_use_id.into(),
            tool_name: "Bash".into(),
            origin: RequestOrigin::MainThread,
            detail: RequestDetail::Arguments(String::new()),
            is_truncated,
        }
    }

    fn waiting_session(pending_requests: PendingRequests) -> Session {
        Session {
            session_id: "s1".into(),
            attention: Attention::NeedsPermission,
            location: Location::Tmux { pane: "%1".into() },
            pending_requests,
            ..Session::default()
        }
    }

    fn session_waiting_on(tool_use_id: &str) -> Session {
        waiting_session(PendingRequests::One(request(tool_use_id, false)))
    }

    fn displayed(tool_use_id: &str) -> DisplayedRequest {
        DisplayedRequest {
            session_id: "s1".into(),
            tool_use_id: tool_use_id.into(),
            attention: Attention::NeedsPermission,
        }
    }

    #[test]
    fn a_single_readable_request_on_screen_can_be_allowed_and_denied() {
        let session = session_waiting_on("t1");

        assert_eq!(
            check_displayed(&session, ON_SCREEN, Decision::Allow),
            Ok(displayed("t1"))
        );
        assert_eq!(
            check_displayed(&session, ON_SCREEN, Decision::Deny),
            Ok(displayed("t1"))
        );
    }

    #[test]
    fn a_session_not_waiting_for_permission_is_refused() {
        let session = Session {
            attention: Attention::NeedsAnswer,
            ..session_waiting_on("t1")
        };

        assert_eq!(
            check_displayed(&session, ON_SCREEN, Decision::Deny),
            Err(Refusal::NotWaitingForPermission)
        );
    }

    fn plan_session() -> Session {
        Session {
            attention: Attention::NeedsPlan,
            ..session_waiting_on("t1")
        }
    }

    #[test]
    fn a_plan_can_be_approved_and_cancelled_like_a_prompt() {
        let session = plan_session();

        for decision in [Decision::Allow, Decision::Deny] {
            let displayed = check_displayed(&session, ON_SCREEN, decision).expect("answerable");
            assert!(displayed.is_plan());
        }
    }

    #[test]
    fn a_plan_in_an_unsupported_terminal_is_refused() {
        let session = Session {
            location: Location::ITerm {
                tty: "/dev/ttys001".into(),
            },
            ..plan_session()
        };

        assert_eq!(
            check_displayed(&session, ON_SCREEN, Decision::Allow),
            Err(Refusal::UnsupportedTerminal)
        );
    }

    #[test]
    fn a_plan_that_became_a_permission_prompt_is_not_the_one_displayed() {
        let displayed =
            check_displayed(&plan_session(), ON_SCREEN, Decision::Allow).expect("answerable");
        let now_a_prompt = Session {
            attention: Attention::NeedsPermission,
            ..session_waiting_on("t1")
        };

        assert_eq!(
            check_unchanged(Some(&now_a_prompt), &displayed),
            Err(Refusal::RequestChanged)
        );
        assert_eq!(check_unchanged(Some(&plan_session()), &displayed), Ok(()));
    }

    #[test]
    fn the_footer_names_the_plan_answers() {
        let displayed =
            check_displayed(&plan_session(), ON_SCREEN, Decision::Allow).expect("answerable");

        assert_eq!(
            footer_hints(Ok(displayed.clone()), Ok(displayed)).as_deref(),
            Some("a approve plan  D cancel plan")
        );
    }

    #[test]
    fn several_pending_calls_are_refused_for_both_decisions() {
        let session = waiting_session(PendingRequests::Several { count: 2 });

        for decision in [Decision::Allow, Decision::Deny] {
            assert_eq!(
                check_displayed(&session, ON_SCREEN, decision),
                Err(Refusal::RequestUnknown)
            );
        }
    }

    #[test]
    fn an_unreadable_request_is_refused() {
        let session = waiting_session(PendingRequests::None);

        assert_eq!(
            check_displayed(&session, ON_SCREEN, Decision::Allow),
            Err(Refusal::RequestUnknown)
        );
    }

    #[test]
    fn a_terminal_without_key_support_is_refused() {
        let session = Session {
            location: Location::ITerm {
                tty: "/dev/ttys001".into(),
            },
            ..session_waiting_on("t1")
        };

        assert_eq!(
            check_displayed(&session, ON_SCREEN, Decision::Deny),
            Err(Refusal::UnsupportedTerminal)
        );
    }

    #[test]
    fn a_request_not_on_screen_is_refused() {
        let hidden = RequestVisibility::Hidden(Reveal::OpenDetailView);

        assert_eq!(
            check_displayed(&session_waiting_on("t1"), hidden, Decision::Deny),
            Err(Refusal::RequestNotOnScreen(Reveal::OpenDetailView))
        );
    }

    fn truncated_session() -> Session {
        waiting_session(PendingRequests::One(request("t1", true)))
    }

    #[test]
    fn a_truncated_request_cannot_be_allowed_from_the_dashboard() {
        assert_eq!(
            check_displayed(&truncated_session(), ON_SCREEN, Decision::Allow),
            Err(Refusal::RequestCutOff(Reveal::OpenDetailView))
        );
    }

    #[test]
    fn a_truncated_request_can_still_be_denied() {
        assert_eq!(
            check_displayed(&truncated_session(), ON_SCREEN, Decision::Deny),
            Ok(displayed("t1"))
        );
    }

    #[test]
    fn a_truncated_request_can_be_allowed_from_the_full_detail_view() {
        let full_detail_view = RequestVisibility::FullDetail;

        assert_eq!(
            check_displayed(&truncated_session(), full_detail_view, Decision::Allow),
            Ok(displayed("t1"))
        );
    }

    #[test]
    fn the_same_request_still_pending_is_unchanged() {
        assert_eq!(
            check_unchanged(Some(&session_waiting_on("t1")), &displayed("t1")),
            Ok(())
        );
    }

    #[test]
    fn a_different_pending_request_counts_as_changed() {
        assert_eq!(
            check_unchanged(Some(&session_waiting_on("t2")), &displayed("t1")),
            Err(Refusal::RequestChanged)
        );
    }

    #[test]
    fn a_session_no_longer_waiting_counts_as_changed() {
        let session = Session {
            attention: Attention::Working,
            ..session_waiting_on("t1")
        };

        assert_eq!(
            check_unchanged(Some(&session), &displayed("t1")),
            Err(Refusal::RequestChanged)
        );
    }

    #[test]
    fn several_pending_calls_after_the_fresh_read_count_as_changed() {
        let session = waiting_session(PendingRequests::Several { count: 2 });

        assert_eq!(
            check_unchanged(Some(&session), &displayed("t1")),
            Err(Refusal::RequestChanged)
        );
    }

    #[test]
    fn an_ended_session_counts_as_changed() {
        assert_eq!(
            check_unchanged(None, &displayed("t1")),
            Err(Refusal::RequestChanged)
        );
    }

    #[test]
    fn hints_offer_both_answers_when_both_are_possible() {
        let hints = footer_hints(Ok(displayed("t1")), Ok(displayed("t1")));

        assert_eq!(hints.as_deref(), Some("a allow  D deny"));
    }

    #[test]
    fn hints_explain_why_allow_is_missing_while_deny_stays() {
        let hints = footer_hints(
            Err(Refusal::RequestCutOff(Reveal::OpenDetailView)),
            Ok(displayed("t1")),
        );

        assert_eq!(
            hints.as_deref(),
            Some("D deny  request is cut off · tab to see it all before allowing")
        );
    }

    #[test]
    fn hints_say_why_neither_answer_works() {
        let hints = footer_hints(Err(Refusal::RequestUnknown), Err(Refusal::RequestUnknown));

        assert_eq!(hints.as_deref(), Some("can't read request · enter to jump"));
    }

    #[test]
    fn hints_stay_silent_for_a_row_with_no_prompt() {
        let hints = footer_hints(
            Err(Refusal::NotWaitingForPermission),
            Err(Refusal::NotWaitingForPermission),
        );

        assert_eq!(hints, None);
    }

    #[test]
    fn hints_explain_why_deny_is_missing_while_allow_stays() {
        let hints = footer_hints(Ok(displayed("t1")), Err(Refusal::RequestChanged));

        assert_eq!(
            hints.as_deref(),
            Some("a allow  request changed — review it")
        );
    }

    #[test]
    fn only_rows_without_a_prompt_are_irrelevant_refusals() {
        assert!(Refusal::NoSessionRowSelected.is_irrelevant());
        assert!(Refusal::NotWaitingForPermission.is_irrelevant());
        assert!(!Refusal::RequestCutOff(Reveal::OpenDetailView).is_irrelevant());
        assert!(!Refusal::UnsupportedTerminal.is_irrelevant());
    }

    #[test]
    fn each_decision_has_its_wording() {
        assert_eq!(
            (
                Decision::ApprovePlan(PlanChoice::UseAutoMode).verb(),
                Decision::CancelPlan.past_tense()
            ),
            ("approve plan", "cancelled the plan of")
        );
        assert_eq!(
            (Decision::Allow.verb(), Decision::Allow.past_tense()),
            ("allow", "allowed")
        );
        assert_eq!(
            (Decision::Deny.verb(), Decision::Deny.past_tense()),
            ("deny", "denied")
        );
    }
}
