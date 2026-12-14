//! The popup that answers a plan: three options, one highlighted, nothing sent until one is
//! picked.

use super::App;
use super::mode::Overlay;
use crate::approval::{Decision, DisplayedRequest};
use crate::jump::PlanChoice;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanOption {
    ApproveManually,
    ApproveWithAutoMode,
    Decline,
}

impl PlanOption {
    pub const ALL: [Self; 3] = [
        Self::ApproveManually,
        Self::ApproveWithAutoMode,
        Self::Decline,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ApproveManually => "approve, manually approve edits",
            Self::ApproveWithAutoMode => "approve, use auto mode",
            Self::Decline => "decline, keep planning",
        }
    }

    fn decision(self) -> Decision {
        match self {
            Self::ApproveManually => Decision::ApprovePlan(PlanChoice::ManuallyApproveEdits),
            Self::ApproveWithAutoMode => Decision::ApprovePlan(PlanChoice::UseAutoMode),
            Self::Decline => Decision::CancelPlan,
        }
    }

    fn position(self) -> usize {
        Self::ALL
            .iter()
            .position(|&option| option == self)
            .unwrap_or_default()
    }

    fn shifted_by(self, step: isize) -> Self {
        let count = Self::ALL.len().cast_signed();
        let shifted = (self.position().cast_signed() + step).rem_euclid(count);
        Self::ALL[shifted.cast_unsigned()]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlanApprovalPrompt {
    displayed: DisplayedRequest,
    selected: PlanOption,
}

impl PlanApprovalPrompt {
    pub(super) fn new(displayed: DisplayedRequest) -> Self {
        Self {
            displayed,
            selected: PlanOption::ApproveManually,
        }
    }
}

impl App {
    pub fn plan_option_selected(&self) -> Option<PlanOption> {
        match &self.overlay {
            Some(Overlay::PlanApproval(prompt)) => Some(prompt.selected),
            _ => None,
        }
    }

    pub(super) fn move_plan_selection(&mut self, step: isize) {
        if let Some(Overlay::PlanApproval(prompt)) = &mut self.overlay {
            prompt.selected = prompt.selected.shifted_by(step);
        }
    }

    pub(super) fn confirm_plan_selection(&mut self) {
        if let Some(option) = self.plan_option_selected() {
            self.choose_plan_option(option);
        }
    }

    pub(super) fn choose_plan_option(&mut self, option: PlanOption) {
        let Some(Overlay::PlanApproval(prompt)) = self.overlay.take() else {
            return;
        };
        if self.in_flight.is_sending_decision {
            return;
        }
        self.send_after_reread(option.decision(), &prompt.displayed);
    }
}
