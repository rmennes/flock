//! The whole conversation of the session in the detail view, loaded in the background while
//! the view is open and dropped when it closes.

use std::path::PathBuf;

use super::App;
use super::mode::Mode;
use crate::model::{Agent, ChatLog};
use crate::provider;

/// How many of the latest messages the detail view shows after the prompt until the user
/// expands the rest.
pub(crate) const COLLAPSED_CHAT_TAIL_LEN: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatHistory {
    /// The session's transcript is unknown, so only the live tail can be shown.
    TailOnly,
    Loading,
    Loaded(ChatLog),
    Failed(String),
}

impl ChatHistory {
    pub fn loaded(&self) -> Option<&ChatLog> {
        match self {
            Self::Loaded(log) => Some(log),
            Self::TailOnly | Self::Loading | Self::Failed(_) => None,
        }
    }
}

/// A transcript the event loop should read off the UI thread, then report with
/// [`App::finish_chat_history`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatHistoryRequest {
    pub session_id: String,
    pub agent: Agent,
    pub transcript_path: PathBuf,
}

impl ChatHistoryRequest {
    pub fn read(&self) -> anyhow::Result<ChatLog> {
        provider::read_full_chat(self.agent, &self.transcript_path)
    }
}

impl App {
    /// Asks for the history when the open detail view of a session has none yet, or has one
    /// that no longer matches the live tail's count. Only one read runs at a time.
    pub(super) fn request_chat_history_if_needed(&mut self) {
        if self.in_flight.chat_history_session_id.is_some() || self.selected_subagent().is_some() {
            return;
        }
        let (Some(view), Some(session)) = (self.detail_view(), self.selected_session()) else {
            return;
        };
        let Some(transcript_path) = session.transcript_path.clone() else {
            return;
        };
        let is_needed = match view.chat_history() {
            ChatHistory::TailOnly | ChatHistory::Loading => true,
            ChatHistory::Loaded(log) => log.total() != session.recent_chat.total(),
            ChatHistory::Failed(_) => false,
        };
        if !is_needed {
            return;
        }
        let session_id = view.session_id().to_owned();
        let agent = session.agent;
        if let Mode::Detail(view) = &mut self.mode
            && *view.chat_history() == ChatHistory::TailOnly
        {
            view.set_chat_history(ChatHistory::Loading);
        }
        self.in_flight.chat_history_session_id = Some(session_id.clone());
        self.requested_chat_history = Some(ChatHistoryRequest {
            session_id,
            agent,
            transcript_path,
        });
    }

    /// Hands the event loop the transcript to read, if any.
    pub fn take_chat_history_request(&mut self) -> Option<ChatHistoryRequest> {
        self.requested_chat_history.take()
    }

    pub fn finish_chat_history(
        &mut self,
        request: &ChatHistoryRequest,
        result: anyhow::Result<ChatLog>,
    ) {
        self.in_flight.chat_history_session_id = None;
        if let Mode::Detail(view) = &mut self.mode
            && view.session_id() == request.session_id
        {
            view.set_chat_history(match result {
                Ok(log) => ChatHistory::Loaded(log),
                Err(error) => ChatHistory::Failed(format!("{error:#}")),
            });
        }
        self.request_chat_history_if_needed();
    }

    /// Whether the loaded history has messages beyond the prompt and the collapsed tail.
    pub fn can_toggle_chat_history(&self) -> bool {
        self.selected_subagent().is_none()
            && self
                .detail_view()
                .and_then(|view| view.chat_history().loaded())
                .is_some_and(|log| log.total() > 1 + COLLAPSED_CHAT_TAIL_LEN)
    }

    pub fn is_chat_history_expanded(&self) -> bool {
        self.detail_view()
            .is_some_and(|view| view.is_chat_expanded())
    }

    pub(super) fn toggle_chat_history(&mut self) {
        if !self.can_toggle_chat_history() {
            return;
        }
        if let Mode::Detail(view) = &mut self.mode {
            view.toggle_chat_expanded();
        }
    }
}

#[cfg(test)]
mod tests;
