//! The full-screen view of the selected session.

use crossterm::event::{KeyCode, KeyEvent};

use super::App;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailView {
    session_id: String,
    scroll_offset: u16,
}

impl DetailView {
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
        if let Some(view) = self.detail_view.as_mut() {
            view.scroll_offset = view.scroll_offset.min(viewport.max_scroll_offset);
        }
    }

    pub fn detail_view(&self) -> Option<&DetailView> {
        self.detail_view.as_ref()
    }

    pub(super) fn handle_detail_view_key(&mut self, key: KeyEvent) {
        if self.handle_session_action_key(key) {
            return;
        }
        let page_height = i32::from(self.viewport.page_height.max(1));
        match key.code {
            KeyCode::Esc | KeyCode::Tab | KeyCode::Char('q') => self.detail_view = None,
            KeyCode::Enter => self.request_jump_to_selected(),
            KeyCode::Char('j') | KeyCode::Down => self.scroll_detail_view_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll_detail_view_by(-1),
            KeyCode::PageDown => self.scroll_detail_view_by(page_height),
            KeyCode::PageUp => self.scroll_detail_view_by(-page_height),
            KeyCode::Char('g') | KeyCode::Home => self.scroll_detail_view_to(0),
            KeyCode::Char('G') | KeyCode::End => {
                self.scroll_detail_view_to(self.viewport.max_scroll_offset);
            }
            _ => {}
        }
    }

    pub(super) fn open_detail_view(&mut self) {
        let Some(session_id) = self.selected_session_id() else {
            return self.fail("select a single session to open its detail");
        };
        self.detail_view = Some(DetailView {
            session_id,
            scroll_offset: 0,
        });
    }

    pub(super) fn close_detail_view_if_its_session_ended(&mut self) {
        let selected_session_id = self.selected_session_id();
        let has_session_ended = self
            .detail_view
            .as_ref()
            .is_some_and(|view| Some(&view.session_id) != selected_session_id.as_ref());
        if has_session_ended {
            self.detail_view = None;
        }
    }

    fn scroll_detail_view_by(&mut self, lines: i32) {
        let Some(view) = self.detail_view.as_ref() else {
            return;
        };
        let target = (i32::from(view.scroll_offset) + lines).max(0);
        self.scroll_detail_view_to(u16::try_from(target).unwrap_or(u16::MAX));
    }

    fn scroll_detail_view_to(&mut self, offset: u16) {
        let max_scroll_offset = self.viewport.max_scroll_offset;
        if let Some(view) = self.detail_view.as_mut() {
            view.scroll_offset = offset.min(max_scroll_offset);
        }
    }
}

#[cfg(test)]
mod tests;
