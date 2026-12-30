//! Answering the selected session's permission prompt from the dashboard.

use std::time::Instant;

use super::mode::Overlay;
use super::plan_approval::PlanApprovalPrompt;
use super::{ActionStatusKind, App, FooterMessage, Panel, TableRow};
use crate::approval::{self, Decision, DisplayedRequest, Refusal, RequestVisibility, Reveal};
use crate::model::{Agent, Location, Session};

/// An answer the event loop should send off the UI thread, then report with
/// [`App::finish_decision`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionRequest {
    pub session_name: String,
    pub agent: Agent,
    pub location: Location,
    pub decision: Decision,
}

impl App {
    pub fn can_answer_prompts(&self) -> bool {
        self.can_answer_prompts
    }

    /// Hands the event loop the answer that passed every guard, if any.
    pub fn take_decision_request(&mut self) -> Option<DecisionRequest> {
        self.requested_decision.take()
    }

    pub fn finish_decision(&mut self, request: &DecisionRequest, result: anyhow::Result<()>) {
        self.in_flight.is_sending_decision = false;
        let (kind, message) = match result {
            Ok(()) => (
                ActionStatusKind::Succeeded,
                format!("{} {}", request.decision.past_tense(), request.session_name),
            ),
            Err(error) => (
                ActionStatusKind::Failed,
                format!(
                    "{} {} failed: {error:#}",
                    request.decision.verb(),
                    request.session_name
                ),
            ),
        };
        self.show_action_status(kind, message);
    }

    /// The footer hints for answering the selected session's prompt; `None` when the option
    /// is off or the selected row has no prompt.
    pub fn approval_hints(&self, now: Instant) -> Option<String> {
        if !self.can_answer_prompts {
            return None;
        }
        approval::footer_hints(
            self.check_selected_request(Decision::Allow, now),
            self.check_selected_request(Decision::Deny, now),
        )
    }

    pub(super) fn answer_selected(&mut self, decision: Decision) {
        if self.in_flight.is_sending_decision {
            return;
        }
        let displayed = match self.check_selected_request(decision, Instant::now()) {
            Ok(displayed) => displayed,
            Err(refusal) => return self.fail(refusal.to_string()),
        };
        match (displayed.is_plan(), decision) {
            (true, Decision::Allow) => {
                self.open_overlay(Overlay::PlanApproval(PlanApprovalPrompt::new(displayed)));
            }
            (true, _) => self.send_after_reread(Decision::CancelPlan, &displayed),
            (false, _) => self.send_after_reread(decision, &displayed),
        }
    }

    pub(super) fn send_after_reread(&mut self, decision: Decision, displayed: &DisplayedRequest) {
        match self.reread_session_for(displayed) {
            Ok(session) => self.send_decision(decision, session),
            Err(message) => self.fail(message),
        }
    }

    fn check_selected_request(
        &self,
        decision: Decision,
        now: Instant,
    ) -> Result<DisplayedRequest, Refusal> {
        let Some(TableRow::Session(_)) = self.selected_row() else {
            return Err(Refusal::NoSessionRowSelected);
        };
        let session = self
            .selected_session()
            .ok_or(Refusal::NoSessionRowSelected)?;
        approval::check_displayed(session, self.request_visibility(now), decision)
    }

    fn request_visibility(&self, now: Instant) -> RequestVisibility {
        let reveal = if self.detail_view().is_some() {
            Reveal::ScrollToTop
        } else {
            Reveal::OpenDetailView
        };
        if self.is_request_left_to_footer() {
            match self.footer_message(now) {
                None | Some(FooterMessage::PartialFailure(_)) => RequestVisibility::Visible(reveal),
                Some(_) => RequestVisibility::Hidden(reveal),
            }
        } else if self.detail_view().is_some() {
            RequestVisibility::FullDetail
        } else {
            RequestVisibility::Visible(reveal)
        }
    }

    /// Whether only the footer summary can show the request: the detail panel is hidden, or
    /// the full view is scrolled below the start of the request at its top.
    pub(crate) fn is_request_left_to_footer(&self) -> bool {
        match self.detail_view() {
            Some(view) => view.scroll_offset() > 0 && self.selected_subagent().is_none(),
            None => !self.panel_visibility.is_visible(Panel::Detail),
        }
    }

    /// Reads the session again, so a prompt replaced a moment before the key press is
    /// caught, and returns the session as it is now.
    fn reread_session_for(&mut self, displayed: &DisplayedRequest) -> Result<Session, String> {
        let session = self
            .read_again(&displayed.session_id)
            .map_err(|error| format!("can't re-read the session: {error:#}"))?;
        approval::check_unchanged(session.as_ref(), displayed)
            .map_err(|refusal| refusal.to_string())?;
        session.ok_or_else(|| Refusal::RequestChanged.to_string())
    }

    fn send_decision(&mut self, decision: Decision, session: Session) {
        self.show_action_status(
            ActionStatusKind::Running,
            format!("sending {} to {}…", decision.verb(), session.name),
        );
        self.in_flight.is_sending_decision = true;
        self.requested_decision = Some(DecisionRequest {
            session_name: session.name,
            agent: session.agent,
            location: session.location,
            decision,
        });
    }
}

#[cfg(test)]
mod tests {

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Duration;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::*;
    use crate::app::scripted_provider::ScriptedProvider;
    use crate::app::{PanelVisibility, PlanOption, Viewport};
    use crate::jump::PlanChoice;
    use crate::model::Attention;
    use crate::pending_request::{PendingRequest, PendingRequests, RequestDetail, RequestOrigin};
    use crate::provider::{FixedProvider, Provider};

    fn press(letter: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(letter), KeyModifiers::NONE)
    }

    fn pending(tool_use_id: &str, is_truncated: bool) -> PendingRequests {
        PendingRequests::One(PendingRequest {
            tool_use_id: tool_use_id.into(),
            tool_name: "Bash".into(),
            origin: RequestOrigin::MainThread,
            detail: RequestDetail::Arguments("ls".into()),
            is_truncated,
        })
    }

    fn waiting_session(pending_requests: PendingRequests) -> Session {
        Session {
            session_id: "s1".into(),
            name: "web".into(),
            attention: Attention::NeedsPermission,
            location: Location::Tmux { pane: "%1".into() },
            pending_requests,
            ..Session::default()
        }
    }

    fn app_showing(batches: Vec<Vec<Session>>) -> App {
        let mut app =
            App::new(vec![Box::new(ScriptedProvider(batches.into()))]).allow_answering_prompts();
        app.refresh();
        app
    }

    fn app_with_session(session: Session) -> App {
        app_showing(vec![vec![session]])
    }

    fn status_message(app: &App) -> String {
        app.action_status(Instant::now())
            .expect("a status is shown")
            .message
            .clone()
    }

    #[test]
    fn allow_hands_the_event_loop_an_allow_for_the_selected_session() {
        let mut app = app_with_session(waiting_session(pending("t1", false)));

        app.handle_key(press('a'));

        assert_eq!(
            app.take_decision_request(),
            Some(DecisionRequest {
                agent: Agent::Claude,
                session_name: "web".into(),
                location: Location::Tmux { pane: "%1".into() },
                decision: Decision::Allow,
            })
        );
    }

    #[test]
    fn capital_d_hands_the_event_loop_a_deny() {
        let mut app = app_with_session(waiting_session(pending("t1", false)));

        app.handle_key(press('D'));

        let request = app.take_decision_request().expect("deny is requested");
        assert_eq!(request.decision, Decision::Deny);
    }

    fn plan_session() -> Session {
        Session {
            attention: Attention::NeedsPlan,
            ..waiting_session(pending("t1", false))
        }
    }

    fn plan_request(decision: Decision) -> DecisionRequest {
        DecisionRequest {
            agent: Agent::Claude,
            session_name: "web".into(),
            location: Location::Tmux { pane: "%1".into() },
            decision,
        }
    }

    #[test]
    fn allow_on_a_plan_opens_the_choice_and_sends_nothing() {
        let mut app = app_with_session(plan_session());

        app.handle_key(press('a'));

        assert!(app.is_plan_approval_open());
        assert_eq!(app.take_decision_request(), None);
    }

    #[test]
    fn choosing_manual_approval_requests_that_option() {
        let mut app = app_with_session(plan_session());
        app.handle_key(press('a'));

        app.handle_key(press('1'));

        assert!(!app.is_plan_approval_open());
        assert_eq!(
            app.take_decision_request(),
            Some(plan_request(Decision::ApprovePlan(
                PlanChoice::ManuallyApproveEdits
            )))
        );
    }

    #[test]
    fn choosing_auto_mode_requests_that_option() {
        let mut app = app_with_session(plan_session());
        app.handle_key(press('a'));

        app.handle_key(press('2'));

        assert_eq!(
            app.take_decision_request(),
            Some(plan_request(Decision::ApprovePlan(PlanChoice::UseAutoMode)))
        );
    }

    #[test]
    fn escape_closes_the_plan_choice_without_sending() {
        let mut app = app_with_session(plan_session());
        app.handle_key(press('a'));

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

        assert!(!app.is_plan_approval_open());
        assert_eq!(app.take_decision_request(), None);
    }

    #[test]
    fn other_keys_leave_the_plan_choice_open_and_send_nothing() {
        let mut app = app_with_session(plan_session());
        app.handle_key(press('a'));

        app.handle_key(press('y'));
        app.handle_key(press('x'));

        assert!(app.is_plan_approval_open());
        assert_eq!(app.take_decision_request(), None);
    }

    fn open_plan_choice() -> App {
        let mut app = app_with_session(plan_session());
        app.handle_key(press('a'));
        app
    }

    fn arrow(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn the_choice_opens_on_manual_approval() {
        let app = open_plan_choice();

        assert_eq!(
            app.plan_option_selected(),
            Some(PlanOption::ApproveManually)
        );
    }

    #[test]
    fn down_and_j_move_the_highlight_and_wrap_at_the_end() {
        let mut app = open_plan_choice();

        app.handle_key(arrow(KeyCode::Down));
        assert_eq!(
            app.plan_option_selected(),
            Some(PlanOption::ApproveWithAutoMode)
        );
        app.handle_key(press('j'));
        assert_eq!(app.plan_option_selected(), Some(PlanOption::Decline));
        app.handle_key(press('j'));
        assert_eq!(
            app.plan_option_selected(),
            Some(PlanOption::ApproveManually)
        );
    }

    #[test]
    fn up_and_k_move_the_highlight_and_wrap_at_the_start() {
        let mut app = open_plan_choice();

        app.handle_key(arrow(KeyCode::Up));
        assert_eq!(app.plan_option_selected(), Some(PlanOption::Decline));
        app.handle_key(press('k'));
        assert_eq!(
            app.plan_option_selected(),
            Some(PlanOption::ApproveWithAutoMode)
        );
    }

    #[test]
    fn enter_picks_the_highlighted_option() {
        let cases = [
            (0, Decision::ApprovePlan(PlanChoice::ManuallyApproveEdits)),
            (1, Decision::ApprovePlan(PlanChoice::UseAutoMode)),
            (2, Decision::CancelPlan),
        ];

        for (moves_down, expected) in cases {
            let mut app = open_plan_choice();
            for _ in 0..moves_down {
                app.handle_key(press('j'));
            }

            app.handle_key(arrow(KeyCode::Enter));

            assert_eq!(
                app.take_decision_request(),
                Some(plan_request(expected)),
                "{moves_down} moves down"
            );
            assert!(!app.is_plan_approval_open());
        }
    }

    #[test]
    fn three_declines_the_plan_directly() {
        let mut app = open_plan_choice();

        app.handle_key(press('3'));

        assert_eq!(
            app.take_decision_request(),
            Some(plan_request(Decision::CancelPlan))
        );
    }

    #[test]
    fn a_digit_picks_its_option_whatever_is_highlighted() {
        let mut app = open_plan_choice();
        app.handle_key(press('j'));

        app.handle_key(press('1'));

        assert_eq!(
            app.take_decision_request(),
            Some(plan_request(Decision::ApprovePlan(
                PlanChoice::ManuallyApproveEdits
            )))
        );
    }

    #[test]
    fn deny_on_a_plan_cancels_the_dialog() {
        let mut app = app_with_session(plan_session());

        app.handle_key(press('D'));

        assert_eq!(
            app.take_decision_request(),
            Some(plan_request(Decision::CancelPlan))
        );
    }

    #[test]
    fn a_plan_that_changed_while_the_choice_was_open_is_not_approved() {
        let moved_on = Session {
            attention: Attention::Working,
            ..waiting_session(PendingRequests::None)
        };
        let mut app = app_showing(vec![vec![plan_session()], vec![moved_on]]);
        app.handle_key(press('a'));

        app.handle_key(press('2'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(status_message(&app), "request changed — review it");
    }

    #[test]
    fn a_plan_in_an_unsupported_terminal_opens_no_choice() {
        let in_iterm = Session {
            location: Location::ITerm {
                tty: "/dev/ttys001".into(),
            },
            ..plan_session()
        };
        let mut app = app_with_session(in_iterm);

        app.handle_key(press('a'));

        assert!(!app.is_plan_approval_open());
        assert_eq!(
            status_message(&app),
            "can't answer prompts in this terminal · enter to jump"
        );
    }

    #[test]
    fn lowercase_d_does_not_deny() {
        let mut app = app_with_session(waiting_session(pending("t1", false)));

        app.handle_key(press('d'));

        assert_eq!(app.take_decision_request(), None);
    }

    #[test]
    fn the_keys_do_nothing_unless_the_option_is_on() {
        let mut app = App::new(vec![Box::new(ScriptedProvider(
            vec![vec![waiting_session(pending("t1", false))]].into(),
        ))]);
        app.refresh();

        app.handle_key(press('a'));
        app.handle_key(press('D'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(app.action_status(Instant::now()), None);
        assert_eq!(app.approval_hints(Instant::now()), None);
    }

    #[test]
    fn a_request_replaced_since_it_was_displayed_is_not_answered() {
        let mut app = app_showing(vec![
            vec![waiting_session(pending("t1", false))],
            vec![waiting_session(pending("t2", false))],
        ]);

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(status_message(&app), "request changed — review it");
    }

    #[test]
    fn a_session_that_stopped_waiting_since_it_was_displayed_is_not_answered() {
        let moved_on = Session {
            attention: Attention::Working,
            ..waiting_session(PendingRequests::None)
        };
        let mut app = app_showing(vec![
            vec![waiting_session(pending("t1", false))],
            vec![moved_on],
        ]);

        app.handle_key(press('D'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(status_message(&app), "request changed — review it");
    }

    #[test]
    fn several_pending_calls_are_not_answered() {
        let mut app = app_with_session(waiting_session(PendingRequests::Several { count: 2 }));

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(status_message(&app), "can't read request · enter to jump");
    }

    #[test]
    fn an_unreadable_request_is_not_answered() {
        let mut app = app_with_session(waiting_session(PendingRequests::None));

        app.handle_key(press('D'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(status_message(&app), "can't read request · enter to jump");
    }

    #[test]
    fn a_terminal_without_key_support_is_not_answered() {
        let session = Session {
            location: Location::ITerm {
                tty: "/dev/ttys001".into(),
            },
            ..waiting_session(pending("t1", false))
        };
        let mut app = app_with_session(session);

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(
            status_message(&app),
            "can't answer prompts in this terminal · enter to jump"
        );
    }

    #[test]
    fn a_truncated_request_cannot_be_allowed_from_the_dashboard() {
        let mut app = app_with_session(waiting_session(pending("t1", true)));

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(
            status_message(&app),
            "request is cut off · tab to see it all before allowing"
        );
    }

    #[test]
    fn a_truncated_request_can_be_denied_from_the_dashboard() {
        let mut app = app_with_session(waiting_session(pending("t1", true)));

        app.handle_key(press('D'));

        assert!(app.take_decision_request().is_some());
    }

    #[test]
    fn a_truncated_request_can_be_allowed_from_the_full_detail_view() {
        let mut app = app_with_session(waiting_session(pending("t1", true)));
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));

        app.handle_key(press('a'));

        assert!(app.take_decision_request().is_some());
    }

    #[test]
    fn a_hidden_panel_still_allows_while_the_footer_summary_shows_the_request() {
        let mut app = app_with_session(waiting_session(pending("t1", false)))
            .with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Detail]));

        app.handle_key(press('a'));

        assert!(app.take_decision_request().is_some());
    }

    #[test]
    fn a_hidden_panel_refuses_while_a_footer_message_covers_the_summary() {
        let mut app = app_with_session(waiting_session(pending("t1", false)))
            .with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Detail]));
        app.report_watch_error(&anyhow::anyhow!("boom"));

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(
            status_message(&app),
            "request not on screen · show the detail panel or press tab"
        );
    }

    #[test]
    fn a_hidden_panel_refuses_while_a_marks_error_covers_the_summary() {
        let mut app = app_with_session(waiting_session(pending("t1", false)))
            .with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Detail]))
            .track_marks(None);
        app.handle_key(press('p'));
        assert!(app.marks_error().is_some());
        app.refresh();

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
    }

    #[test]
    fn a_second_answer_waits_until_the_first_one_finished() {
        let mut app = app_with_session(waiting_session(pending("t1", false)));
        app.handle_key(press('a'));
        let first = app.take_decision_request().expect("first answer");

        app.handle_key(press('D'));
        assert_eq!(app.take_decision_request(), None);
        app.finish_decision(&first, Ok(()));
        app.handle_key(press('D'));

        assert!(app.take_decision_request().is_some());
    }

    #[test]
    fn a_selected_subagent_row_is_not_answered() {
        let mut session = waiting_session(pending("t1", false));
        session.subagents = vec![crate::model::Subagent::default()];
        let mut app = app_with_session(session);
        app.handle_key(press('l'));
        app.handle_key(press('j'));
        assert!(app.selected_subagent().is_some());

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
    }

    #[test]
    fn a_sent_answer_is_reported_in_the_footer() {
        let mut app = app_with_session(waiting_session(pending("t1", false)));
        app.handle_key(press('a'));
        let request = app.take_decision_request().expect("allow is requested");

        app.finish_decision(&request, Ok(()));

        assert_eq!(status_message(&app), "allowed web");
    }

    #[test]
    fn an_adapter_failure_is_reported_in_the_footer() {
        let mut app = app_with_session(waiting_session(pending("t1", false)));
        app.handle_key(press('D'));
        let request = app.take_decision_request().expect("deny is requested");

        app.finish_decision(&request, Err(anyhow::anyhow!("tmux failed")));

        assert_eq!(status_message(&app), "deny web failed: tmux failed");
    }

    #[test]
    fn hints_offer_both_answers_when_the_guards_pass() {
        let app = app_with_session(waiting_session(pending("t1", false)));

        assert_eq!(
            app.approval_hints(Instant::now()).as_deref(),
            Some("a allow  D deny")
        );
    }

    #[test]
    fn hints_offer_only_deny_for_a_truncated_request() {
        let app = app_with_session(waiting_session(pending("t1", true)));

        let hints = app.approval_hints(Instant::now()).expect("hints");

        assert!(hints.starts_with("D deny"), "{hints}");
        assert!(!hints.contains("a allow"), "{hints}");
    }

    #[test]
    fn hints_are_absent_for_a_session_that_is_not_waiting_for_permission() {
        let working = Session {
            attention: Attention::Working,
            ..waiting_session(PendingRequests::None)
        };
        let app = app_with_session(working);

        assert_eq!(app.approval_hints(Instant::now()), None);
    }

    struct FailsAfterFirstRead {
        first_read: Option<Vec<Session>>,
    }

    impl Provider for FailsAfterFirstRead {
        fn name(&self) -> &'static str {
            "fails-after-first-read"
        }

        fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
            self.first_read
                .take()
                .ok_or_else(|| anyhow::anyhow!("boom"))
        }
    }

    /// Another agent's provider, slow to answer from its second read on.
    struct SlowProvider {
        reads: usize,
        entered: Sender<()>,
        release: Receiver<()>,
        was_waited_for: Arc<AtomicBool>,
    }

    impl Provider for SlowProvider {
        fn name(&self) -> &'static str {
            "slow"
        }

        fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
            self.reads += 1;
            if self.reads > 1 {
                self.entered.send(()).expect("the test listens");
                if self.release.recv_timeout(Duration::from_secs(2)).is_err() {
                    self.was_waited_for.store(true, Ordering::SeqCst);
                }
            }
            Ok(Vec::new())
        }
    }

    #[test]
    fn answering_does_not_wait_for_another_providers_collection() {
        let (entered, is_collecting) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let was_waited_for = Arc::new(AtomicBool::new(false));
        let slow = SlowProvider {
            reads: 0,
            entered,
            release: released,
            was_waited_for: Arc::clone(&was_waited_for),
        };
        let owner = FixedProvider(vec![waiting_session(pending("t1", false))]);
        let mut app = App::new(vec![Box::new(owner), Box::new(slow)]).allow_answering_prompts();
        app.refresh();
        app.request_refresh();
        let background = app.take_collection_request().expect("a collection to run");
        let collection = std::thread::spawn(move || background.collect());
        is_collecting.recv().expect("the slow provider is reached");

        app.handle_key(press('a'));

        assert!(app.take_decision_request().is_some());
        assert!(!was_waited_for.load(Ordering::SeqCst));
        release.send(()).expect("the slow provider still waits");
        collection.join().expect("the collection finishes");
    }

    #[test]
    fn answering_without_any_session_row_is_refused() {
        let mut app = app_showing(vec![vec![]]);

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(status_message(&app), "select a session row first");
    }

    #[test]
    fn a_session_that_is_not_waiting_for_permission_is_not_answered() {
        let working = Session {
            attention: Attention::Working,
            ..waiting_session(PendingRequests::None)
        };
        let mut app = app_with_session(working);

        app.handle_key(press('D'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(status_message(&app), "not waiting for a permission prompt");
    }

    #[test]
    fn a_session_that_ended_since_it_was_displayed_is_not_answered() {
        let mut app = app_showing(vec![vec![waiting_session(pending("t1", false))], vec![]]);

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(status_message(&app), "request changed — review it");
    }

    #[test]
    fn a_failed_reread_of_the_sessions_is_reported_and_nothing_is_sent() {
        let provider = FailsAfterFirstRead {
            first_read: Some(vec![waiting_session(pending("t1", false))]),
        };
        let mut app = App::new(vec![Box::new(provider)]).allow_answering_prompts();
        app.refresh();

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(
            app.action_status(Instant::now()).map(|status| status.kind),
            Some(ActionStatusKind::Failed)
        );
        assert_eq!(
            status_message(&app),
            "can't re-read the session: collecting fails-after-first-read sessions: boom"
        );
    }

    #[test]
    fn another_providers_failure_does_not_block_answering() {
        let failing = FailsAfterFirstRead { first_read: None };
        let healthy = FixedProvider(vec![waiting_session(pending("t1", false))]);
        let mut app =
            App::new(vec![Box::new(failing), Box::new(healthy)]).allow_answering_prompts();
        app.refresh();

        app.handle_key(press('a'));

        assert!(app.take_decision_request().is_some());
    }

    #[test]
    fn another_providers_failure_does_not_block_answering_with_the_panel_hidden() {
        let failing = FailsAfterFirstRead { first_read: None };
        let healthy = FixedProvider(vec![waiting_session(pending("t1", false))]);
        let mut app = App::new(vec![Box::new(failing), Box::new(healthy)])
            .allow_answering_prompts()
            .with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Detail]));
        app.refresh();

        app.handle_key(press('a'));

        assert!(app.take_decision_request().is_some());
    }

    #[test]
    fn a_session_kept_from_a_failing_provider_is_not_answered() {
        let failing = FailsAfterFirstRead {
            first_read: Some(vec![waiting_session(pending("t1", false))]),
        };
        let healthy = FixedProvider(Vec::new());
        let mut app =
            App::new(vec![Box::new(failing), Box::new(healthy)]).allow_answering_prompts();
        app.refresh();

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(
            status_message(&app),
            "can't re-read the session: collecting fails-after-first-read sessions: boom"
        );
    }

    #[test]
    fn a_refusal_is_shown_as_a_failure() {
        let mut app = app_with_session(waiting_session(PendingRequests::None));

        app.handle_key(press('a'));

        let status = app.action_status(Instant::now()).expect("a status");
        assert_eq!(status.kind, ActionStatusKind::Failed);
    }

    #[test]
    fn a_requested_answer_is_shown_as_running_until_it_finishes() {
        let mut app = app_with_session(waiting_session(pending("t1", false)));

        app.handle_key(press('D'));

        let status = app.action_status(Instant::now()).expect("a status");
        assert_eq!(status.kind, ActionStatusKind::Running);
        assert_eq!(status.message, "sending deny to web…");
    }

    fn following_below_the_request(session: Session) -> App {
        let mut app = app_with_session(session);
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        app.set_viewport(Viewport {
            page_height: 10,
            max_scroll_offset: 25,
        });
        app.handle_key(press('f'));
        app
    }

    #[test]
    fn a_truncated_request_scrolled_away_by_following_cannot_be_allowed() {
        let mut app = following_below_the_request(waiting_session(pending("t1", true)));

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(
            status_message(&app),
            "request is cut off · g scrolls to it before allowing"
        );
    }

    #[test]
    fn a_truncated_request_scrolled_off_by_hand_cannot_be_allowed() {
        let mut app = following_below_the_request(waiting_session(pending("t1", true)));
        app.handle_key(press('k'));

        app.handle_key(press('a'));

        assert_eq!(app.take_decision_request(), None);
        assert_eq!(
            status_message(&app),
            "request is cut off · g scrolls to it before allowing"
        );
    }

    #[test]
    fn scrolling_back_to_a_truncated_request_allows_it() {
        let mut app = following_below_the_request(waiting_session(pending("t1", true)));

        app.handle_key(press('g'));
        app.handle_key(press('a'));

        assert!(app.take_decision_request().is_some());
    }

    #[test]
    fn a_request_summarised_in_the_footer_while_following_can_be_answered() {
        for (key, decision) in [('a', Decision::Allow), ('D', Decision::Deny)] {
            let mut app = following_below_the_request(waiting_session(pending("t1", false)));

            app.handle_key(press(key));

            let request = app.take_decision_request().expect("an answer");
            assert_eq!(request.decision, decision);
        }
    }

    #[test]
    fn following_refuses_while_a_footer_message_covers_the_summary() {
        for key in ['a', 'D'] {
            let mut app = following_below_the_request(waiting_session(pending("t1", false)));
            app.report_watch_error(&anyhow::anyhow!("boom"));

            app.handle_key(press(key));

            assert_eq!(app.take_decision_request(), None);
            assert_eq!(
                status_message(&app),
                "request not on screen · g scrolls to it"
            );
        }
    }

    #[test]
    fn following_content_that_fits_keeps_the_full_view_rules() {
        let mut app = app_with_session(waiting_session(pending("t1", true)));
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        app.set_viewport(Viewport {
            page_height: 40,
            max_scroll_offset: 0,
        });
        app.handle_key(press('f'));

        app.handle_key(press('a'));

        assert!(app.take_decision_request().is_some());
    }
}
