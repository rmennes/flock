//! The full-screen view of the selected session.

use super::App;
use super::chat_history::ChatHistory;
use super::keymap::Movement;
use super::mode::Mode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailView {
    session_id: String,
    scroll_offset: u16,
    chat_history: ChatHistory,
    is_chat_expanded: bool,
}

impl DetailView {
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn chat_history(&self) -> &ChatHistory {
        &self.chat_history
    }

    pub fn is_chat_expanded(&self) -> bool {
        self.is_chat_expanded
    }

    pub(super) fn set_chat_history(&mut self, chat_history: ChatHistory) {
        self.chat_history = chat_history;
    }

    pub(super) fn toggle_chat_expanded(&mut self) {
        self.is_chat_expanded = !self.is_chat_expanded;
    }

    pub fn scroll_offset(&self) -> u16 {
        self.scroll_offset
    }
}

/// How the screen's scrollable content fits, measured by the UI after each draw so key
/// handling can page by the visible height and the detail view can clamp its scrolling.
/// `page_height` is the detail view's lines, or the visible table rows elsewhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Viewport {
    pub page_height: u16,
    pub max_scroll_offset: u16,
}

impl App {
    /// Clamps the scroll position to content that may have shrunk since the last draw.
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.viewport = viewport;
        if let Mode::Detail(view) = &mut self.mode {
            view.scroll_offset = view.scroll_offset.min(viewport.max_scroll_offset);
        }
    }

    pub(super) fn scroll_detail_view(&mut self, movement: Movement) {
        let page_height = i32::from(self.viewport.page_height.max(1));
        match movement {
            Movement::Down => self.scroll_detail_view_by(1),
            Movement::Up => self.scroll_detail_view_by(-1),
            Movement::PageDown => self.scroll_detail_view_by(page_height),
            Movement::PageUp => self.scroll_detail_view_by(-page_height),
            Movement::Start => self.scroll_detail_view_to(0),
            Movement::End => self.scroll_detail_view_to(self.viewport.max_scroll_offset),
        }
    }

    pub(super) fn open_detail_view(&mut self) {
        let Some(session_id) = self.selected_session_id() else {
            return self.fail("select a single session to open its detail");
        };
        self.enter_mode(Mode::Detail(DetailView {
            session_id,
            scroll_offset: 0,
            chat_history: ChatHistory::TailOnly,
            is_chat_expanded: false,
        }));
        self.request_chat_history_if_needed();
    }

    pub(super) fn close_detail_view_if_its_session_ended(&mut self) {
        let selected_session_id = self.selected_session_id();
        let has_session_ended = self
            .detail_view()
            .is_some_and(|view| Some(&view.session_id) != selected_session_id.as_ref());
        if has_session_ended {
            self.enter_mode(Mode::Browse);
        }
    }

    fn scroll_detail_view_by(&mut self, lines: i32) {
        let Some(view) = self.detail_view() else {
            return;
        };
        let target = (i32::from(view.scroll_offset) + lines).max(0);
        self.scroll_detail_view_to(u16::try_from(target).unwrap_or(u16::MAX));
    }

    fn scroll_detail_view_to(&mut self, offset: u16) {
        let max_scroll_offset = self.viewport.max_scroll_offset;
        if let Mode::Detail(view) = &mut self.mode {
            view.scroll_offset = offset.min(max_scroll_offset);
        }
    }
}

#[cfg(test)]
mod tests;
