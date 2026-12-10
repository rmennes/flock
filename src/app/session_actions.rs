//! Keys that act on the selected session: open its directory or pull request, copy, answer.

use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use crate::actions::{ActionRequest, ActionTask, CopyTarget, open_in_browser_command};
use crate::approval::Decision;

pub(super) const NO_LIVE_SESSION_MESSAGE: &str = "select a live session first";

impl App {
    /// Handles the keys that act on the selected session in both the table and the detail
    /// view; returns whether it consumed the key.
    pub(super) fn handle_session_action_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('?') => self.is_help_open = true,
            KeyCode::Char('x') => self.ask_to_kill_selected(),
            KeyCode::Char('a') if self.can_answer_prompts => self.answer_selected(Decision::Allow),
            KeyCode::Char('D') if self.can_answer_prompts => self.answer_selected(Decision::Deny),
            KeyCode::Char('o') => self.open_selected_directory(),
            KeyCode::Char('O') => self.open_selected_pull_request(),
            KeyCode::Char('y') => self.open_copy_menu(),
            _ => return false,
        }
        true
    }

    fn open_selected_directory(&mut self) {
        let Some(session) = self.selected_live_session() else {
            return self.fail(NO_LIVE_SESSION_MESSAGE);
        };
        let Some(template) = &self.open_command else {
            return self.fail(
                "o needs [actions] open_command in config.toml, e.g. open_command = \"goland {dir}\"",
            );
        };
        let request = ActionRequest {
            task: ActionTask::Launch(template.command_for(&session.cwd)),
            success_message: format!("opened {}", session.cwd.display()),
        };
        self.request_action(request);
    }

    fn open_selected_pull_request(&mut self) {
        let Some(session) = self.selected_live_session() else {
            return self.fail(NO_LIVE_SESSION_MESSAGE);
        };
        let Some(url) = &session.pr_url else {
            let message = format!("{} has no pull request", session.name);
            return self.fail(message);
        };
        match open_in_browser_command(url) {
            Ok(command) => {
                self.request_action(ActionRequest {
                    task: ActionTask::Launch(command),
                    success_message: format!("opened {url}"),
                });
            }
            Err(error) => {
                let message = format!("couldn't open the pull request: {error:#}");
                self.fail(message);
            }
        }
    }

    fn open_copy_menu(&mut self) {
        if self.selected_live_session().is_none() {
            return self.fail(NO_LIVE_SESSION_MESSAGE);
        }
        self.is_copy_menu_open = true;
    }

    pub(super) fn handle_copy_menu_key(&mut self, key: KeyEvent) {
        let KeyCode::Char(typed) = key.code else {
            if key.code == KeyCode::Esc {
                self.is_copy_menu_open = false;
            }
            return;
        };
        if typed == 'q' || typed == 'y' {
            self.is_copy_menu_open = false;
        } else if let Some(target) = CopyTarget::from_key(typed) {
            self.copy_selected(target);
        }
    }

    fn copy_selected(&mut self, target: CopyTarget) {
        let Some(text) = self
            .selected_live_session()
            .and_then(|session| target.text_for(session))
        else {
            return;
        };
        self.is_copy_menu_open = false;
        self.request_action(ActionRequest {
            task: ActionTask::Copy(text),
            success_message: format!("copied {}", target.noun()),
        });
    }

    pub fn has_live_selection(&self) -> bool {
        self.selected_live_session().is_some()
    }

    pub fn is_copy_menu_open(&self) -> bool {
        self.is_copy_menu_open
    }

    pub fn can_open_selected_pull_request(&self) -> bool {
        self.selected_live_session()
            .is_some_and(|session| session.pr_url.is_some())
    }

    pub fn can_copy(&self, target: CopyTarget) -> bool {
        self.selected_live_session()
            .is_some_and(|session| target.text_for(session).is_some())
    }
}

#[cfg(test)]
mod tests;
