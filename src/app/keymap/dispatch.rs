use crossterm::event::{KeyCode, KeyEvent};

use super::super::mode::Mode;
use super::super::{App, Panel};
use super::{Action, KeyContext, SettingsAction, action_for};
use crate::actions::CopyTarget;
use crate::approval::Decision;
use crate::search::QueryInput;

/// A cursor movement, which scrolls the detail view and moves the selection elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Movement {
    Down,
    Up,
    PageDown,
    PageUp,
    Start,
    End,
}

impl App {
    pub(in crate::app) fn dispatch_key(&mut self, key: KeyEvent) {
        let context = self.key_context();
        match action_for(context, key, self) {
            Some(action) => self.perform(action, key),
            None => self.handle_unbound_key(context, key),
        }
    }

    fn perform(&mut self, action: Action, key: KeyEvent) {
        match action {
            Action::Quit => self.should_quit = true,
            Action::ShowHelp => self.open_help(),
            Action::ScrollHelp(movement) => self.scroll_help(movement),
            Action::SwitchHelpTab => self.switch_help_tab(),
            Action::CloseOverlay => self.close_overlay(),
            Action::ConfirmKill => self.confirm_kill(),
            Action::ChoosePlanOption(option) => self.choose_plan_option(option),
            Action::ConfirmPlanSelection => self.confirm_plan_selection(),
            Action::MovePlanSelectionDown => self.move_plan_selection(1),
            Action::MovePlanSelectionUp => self.move_plan_selection(-1),
            Action::MoveDown => self.move_cursor(Movement::Down),
            Action::MoveUp => self.move_cursor(Movement::Up),
            Action::PageDown => self.move_cursor(Movement::PageDown),
            Action::PageUp => self.move_cursor(Movement::PageUp),
            Action::MoveToStart => self.move_cursor(Movement::Start),
            Action::MoveToEnd => self.move_cursor(Movement::End),
            Action::SelectNextWaiting => self.select_next_needing_you(),
            Action::SelectPreviousWaiting => self.select_previous_needing_you(),
            Action::StartSearch => self.enter_mode(Mode::Search(QueryInput::default())),
            Action::CloseSearch => self.close_search(),
            Action::JumpFromSearch => self.jump_from_search(),
            Action::StartRename => self.start_rename(),
            Action::FinishRename => self.finish_rename(),
            Action::CancelRename | Action::CloseDetail => self.enter_mode(Mode::Browse),
            Action::Activate => self.activate_selected(),
            Action::JumpToSession => self.request_jump_to_selected(),
            Action::OpenDetail => self.open_detail_view(),
            Action::ToggleChatHistory => self.toggle_chat_history(),
            Action::ToggleFollow => self.toggle_following(),
            Action::OpenHistory => self.open_history(),
            Action::CloseHistory => self.close_history(),
            Action::StartHistoryFilter => self.start_history_filter(),
            Action::KeepHistoryFilter => self.keep_history_filter(),
            Action::ClearHistoryFilter => self.clear_history_filter(),
            Action::CopyResumeCommand => self.copy_resume_command(),
            Action::TogglePin => self.handle_pin_key(),
            Action::Dismiss => self.dismiss_selected_if_unread(),
            Action::CycleSort => self.change_sort_order(self.sort_order.with_next_column()),
            Action::ReverseSort => self.change_sort_order(self.sort_order.reversed()),
            Action::CycleView => self.change_view(self.view.next()),
            Action::ToggleFold => self.toggle_selected_fold(),
            Action::ExpandSelected => self.expand_selected(),
            Action::CollapseSelected => self.collapse_selected_or_select_parent(),
            Action::ExpandAll => self.expand_all_folds(),
            Action::CollapseAll => self.collapse_all_folds(),
            Action::TogglePanel => self.toggle_panel_for_digit_key(key),
            Action::AllowPrompt => self.answer_selected(Decision::Allow),
            Action::DenyPrompt => self.answer_selected(Decision::Deny),
            Action::AskToKill => self.ask_to_kill_selected(),
            Action::OpenDirectory => self.open_selected_directory(),
            Action::OpenPullRequest => self.open_selected_pull_request(),
            Action::OpenCopyMenu => self.open_copy_menu(),
            Action::Settings(settings_action) => self.perform_settings_action(settings_action),
        }
    }

    fn perform_settings_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::OpenSettings => self.open_settings(),
            SettingsAction::MoveSettingDown => self.move_in_settings(1),
            SettingsAction::MoveSettingUp => self.move_in_settings(-1),
            SettingsAction::DecreaseSetting => self.decrease_setting(),
            SettingsAction::IncreaseSetting => self.increase_setting(),
            SettingsAction::ToggleSetting => self.toggle_setting(),
            SettingsAction::ActivateSetting => self.activate_setting(),
            SettingsAction::SaveSettings => self.save_settings(),
            SettingsAction::CopySessionIntoSettings => self.copy_session_state_into_settings(),
            SettingsAction::CloseSettings => self.close_overlay(),
            SettingsAction::ReturnToSettingRows => self.return_to_setting_rows(),
            SettingsAction::CancelSettingText => self.cancel_setting_text(),
            SettingsAction::ConfirmAllowFromDashboard => self.confirm_allow_from_dashboard(),
        }
    }

    /// The keys no table binds: text for the three inputs, the menu's copy targets, and
    /// "any other key" for the kill confirmation.
    fn handle_unbound_key(&mut self, context: KeyContext, key: KeyEvent) {
        match context {
            KeyContext::Search => self.edit_query(key),
            KeyContext::Rename => self.edit_nickname(key),
            KeyContext::HistoryQuery => self.edit_history_query(key),
            KeyContext::KillConfirmation => self.close_overlay(),
            KeyContext::SettingsText => self.edit_setting_text(key),
            KeyContext::CopyMenu => {
                if let KeyCode::Char(typed) = key.code
                    && let Some(target) = CopyTarget::from_key(typed)
                {
                    self.copy_selected(target);
                }
            }
            KeyContext::Browse
            | KeyContext::Detail
            | KeyContext::History
            | KeyContext::Help
            | KeyContext::PlanApproval
            | KeyContext::SettingsRows
            | KeyContext::SettingsChecklist
            | KeyContext::SettingsConfirmation => {}
        }
    }

    fn move_cursor(&mut self, movement: Movement) {
        match self.mode {
            Mode::Detail(_) => self.scroll_detail_view(movement),
            Mode::History(_) => self.move_history_selection(movement),
            _ => self.move_table_selection(movement),
        }
    }

    /// No table binding moves to the start or end, so those do not arrive here.
    fn move_table_selection(&mut self, movement: Movement) {
        match movement {
            Movement::Down => self.select_next(),
            Movement::Up => self.select_previous(),
            Movement::PageDown => self.select_page_down(),
            Movement::PageUp => self.select_page_up(),
            Movement::Start | Movement::End => {}
        }
    }

    fn toggle_panel_for_digit_key(&mut self, key: KeyEvent) {
        if let KeyCode::Char(digit) = key.code
            && let Some(panel) = Panel::from_digit(digit)
        {
            self.toggle_panel(panel);
        }
    }
}
