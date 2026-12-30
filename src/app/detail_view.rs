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
    is_following: bool,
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

    pub fn is_following(&self) -> bool {
        self.is_following
    }
}

/// How the screen's scrollable content fits, measured by the UI for each draw so key
/// handling can page by the visible height and the detail view can clamp its scrolling.
/// `page_height` is the detail view's lines, or the visible table rows elsewhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Viewport {
    pub page_height: u16,
    pub max_scroll_offset: u16,
}

impl App {
    /// Keeps a following view at the bottom, and clamps any other to content that may have
    /// shrunk since the last draw.
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.viewport = viewport;
        if let Mode::Detail(view) = &mut self.mode {
            view.scroll_offset = if view.is_following {
                viewport.max_scroll_offset
            } else {
                view.scroll_offset.min(viewport.max_scroll_offset)
            };
        }
    }

    pub(super) fn scroll_detail_view(&mut self, movement: Movement) {
        let page_height = self.viewport.page_height.max(1);
        match movement {
            Movement::Down => self.scroll_detail_view_down(1),
            Movement::Up => self.scroll_detail_view_up(1),
            Movement::PageDown => self.scroll_detail_view_down(page_height),
            Movement::PageUp => self.scroll_detail_view_up(page_height),
            Movement::Start => self.scroll_detail_view_up(u16::MAX),
            Movement::End => self.scroll_detail_view_down(u16::MAX),
        }
    }

    pub(super) fn toggle_following(&mut self) {
        let max_scroll_offset = self.viewport.max_scroll_offset;
        if let Mode::Detail(view) = &mut self.mode {
            view.is_following = !view.is_following;
            if view.is_following {
                view.scroll_offset = max_scroll_offset;
            }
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
            is_following: self.follows_detail_on_open,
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

    fn scroll_detail_view_down(&mut self, lines: u16) {
        let max_scroll_offset = self.viewport.max_scroll_offset;
        if let Mode::Detail(view) = &mut self.mode {
            view.scroll_offset = view
                .scroll_offset
                .saturating_add(lines)
                .min(max_scroll_offset);
            view.is_following |= view.scroll_offset == max_scroll_offset;
        }
    }

    fn scroll_detail_view_up(&mut self, lines: u16) {
        if let Mode::Detail(view) = &mut self.mode {
            view.scroll_offset = view.scroll_offset.saturating_sub(lines);
            view.is_following = false;
        }
    }
}

#[cfg(test)]
mod tests;
