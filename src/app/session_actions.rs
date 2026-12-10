//! Actions on the selected session: open its directory or pull request, copy.

use super::App;
use super::mode::Overlay;
use crate::actions::{ActionRequest, ActionTask, CopyTarget, open_in_browser_command};

pub(super) const NO_LIVE_SESSION_MESSAGE: &str = "select a live session first";

impl App {
    pub(super) fn open_selected_directory(&mut self) {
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

    pub(super) fn open_selected_pull_request(&mut self) {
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

    pub(super) fn open_copy_menu(&mut self) {
        if self.selected_live_session().is_none() {
            return self.fail(NO_LIVE_SESSION_MESSAGE);
        }
        self.open_overlay(Overlay::CopyMenu);
    }

    pub(super) fn copy_selected(&mut self, target: CopyTarget) {
        let Some(text) = self
            .selected_live_session()
            .and_then(|session| target.text_for(session))
        else {
            return;
        };
        self.close_overlay();
        self.request_action(ActionRequest {
            task: ActionTask::Copy(text),
            success_message: format!("copied {}", target.noun()),
        });
    }

    pub fn has_live_selection(&self) -> bool {
        self.selected_live_session().is_some()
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
