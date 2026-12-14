//! Answering a permission prompt from the dashboard, and the guards that decide when doing so
//! is safe.

use std::fmt;

use crate::jump::PromptKey;
use crate::model::{Attention, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
}

impl Decision {
    pub fn prompt_key(self) -> PromptKey {
        match self {
            Self::Allow => PromptKey::AllowOnce,
            Self::Deny => PromptKey::Deny,
        }
    }

    pub fn verb(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
        }
    }

    pub fn past_tense(self) -> &'static str {
        match self {
            Self::Allow => "allowed",
            Self::Deny => "denied",
        }
    }
}

/// How much of the pending request the user can currently read on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RequestVisibility {
    Hidden,
    Visible,
    FullDetail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    NoSessionRowSelected,
    NotWaitingForPermission,
    PlanNeedsTerminal,
    UnsupportedTerminal,
    RequestUnknown,
    RequestNotOnScreen,
    RequestCutOff,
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
            Self::PlanNeedsTerminal => "plan approval needs the terminal · enter to jump",
            Self::UnsupportedTerminal => "can't answer prompts in this terminal · enter to jump",
            Self::RequestUnknown => "can't read request · enter to jump",
            Self::RequestNotOnScreen => {
                "request not on screen · show the detail panel or press tab"
            }
            Self::RequestCutOff => "request is cut off · tab to see it all before allowing",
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
}

/// Checks that `decision` may be sent for what `session` shows right now.
pub(crate) fn check_displayed(
    session: &Session,
    visibility: RequestVisibility,
    decision: Decision,
) -> Result<DisplayedRequest, Refusal> {
    if session.attention == Attention::NeedsPlan {
        return Err(Refusal::PlanNeedsTerminal);
    }
    if session.attention != Attention::NeedsPermission {
        return Err(Refusal::NotWaitingForPermission);
    }
    if !session.location.supports_prompt_keys() {
        return Err(Refusal::UnsupportedTerminal);
    }
    let request = session
        .pending_requests
        .single()
        .ok_or(Refusal::RequestUnknown)?;
    if visibility == RequestVisibility::Hidden {
        return Err(Refusal::RequestNotOnScreen);
    }
    if decision == Decision::Allow
        && request.is_truncated
        && visibility != RequestVisibility::FullDetail
    {
        return Err(Refusal::RequestCutOff);
    }
    Ok(DisplayedRequest {
        session_id: session.session_id.clone(),
        tool_use_id: request.tool_use_id.clone(),
    })
}

/// Checks, against a fresh read, that the session still waits on the request the user saw.
/// `session` is `None` when it has ended since.
pub(crate) fn check_unchanged(
    session: Option<&Session>,
    displayed: &DisplayedRequest,
) -> Result<(), Refusal> {
    let still_waiting_on_it = session.is_some_and(|session| {
        session.attention == Attention::NeedsPermission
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
        (Ok(_), Ok(_)) => Some("a allow  D deny".to_owned()),
        (Ok(_), Err(refusal)) => Some(format!("a allow  {refusal}")),
        (Err(refusal), Ok(_)) => Some(format!("D deny  {refusal}")),
        (Err(refusal), Err(_)) if refusal.is_irrelevant() => None,
        (Err(refusal), Err(_)) => Some(refusal.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Location;
    use crate::pending_request::{PendingRequest, PendingRequests, RequestDetail, RequestOrigin};

    const ON_SCREEN: RequestVisibility = RequestVisibility::Visible;

    fn request(tool_use_id: &str, is_truncated: bool) -> PendingRequest {
        PendingRequest {
            tool_use_id: tool_use_id.into(),
            tool_name: "Bash".into(),
            origin: RequestOrigin::MainThread,
            detail: RequestDetail::Raw(String::new()),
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

    #[test]
    fn a_plan_is_refused_for_both_decisions_so_no_key_is_sent() {
        let session = Session {
            attention: Attention::NeedsPlan,
            ..session_waiting_on("t1")
        };

        for decision in [Decision::Allow, Decision::Deny] {
            assert_eq!(
                check_displayed(&session, ON_SCREEN, decision),
                Err(Refusal::PlanNeedsTerminal)
            );
        }
    }

    #[test]
    fn the_footer_says_a_plan_needs_the_terminal() {
        assert_eq!(
            footer_hints(
                Err(Refusal::PlanNeedsTerminal),
                Err(Refusal::PlanNeedsTerminal)
            )
            .as_deref(),
            Some("plan approval needs the terminal · enter to jump")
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
        let hidden = RequestVisibility::Hidden;

        assert_eq!(
            check_displayed(&session_waiting_on("t1"), hidden, Decision::Deny),
            Err(Refusal::RequestNotOnScreen)
        );
    }

    fn truncated_session() -> Session {
        waiting_session(PendingRequests::One(request("t1", true)))
    }

    #[test]
    fn a_truncated_request_cannot_be_allowed_from_the_dashboard() {
        assert_eq!(
            check_displayed(&truncated_session(), ON_SCREEN, Decision::Allow),
            Err(Refusal::RequestCutOff)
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
        let hints = footer_hints(Err(Refusal::RequestCutOff), Ok(displayed("t1")));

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
        assert!(!Refusal::RequestCutOff.is_irrelevant());
        assert!(!Refusal::UnsupportedTerminal.is_irrelevant());
    }

    #[test]
    fn each_decision_maps_to_its_prompt_key_and_wording() {
        assert_eq!(Decision::Allow.prompt_key(), PromptKey::AllowOnce);
        assert_eq!(Decision::Deny.prompt_key(), PromptKey::Deny);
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
