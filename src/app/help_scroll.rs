//! Scrolling of the help popup, for terminals too short to show every key.

use super::keymap::Movement;
use super::{App, Viewport};

#[derive(Debug, Default)]
pub(super) struct HelpScroll {
    offset: u16,
    viewport: Viewport,
}

impl App {
    pub fn help_scroll_offset(&self) -> u16 {
        self.help_scroll.offset
    }

    /// Clamps the offset to help content that may have changed size since the last draw.
    pub fn set_help_viewport(&mut self, viewport: Viewport) {
        self.help_scroll.viewport = viewport;
        self.scroll_help_to(self.help_scroll.offset);
    }

    pub(super) fn open_help(&mut self) {
        self.help_scroll.offset = 0;
        self.open_overlay(super::mode::Overlay::Help);
    }

    pub(super) fn scroll_help(&mut self, movement: Movement) {
        let viewport = self.help_scroll.viewport;
        let page_height = i32::from(viewport.page_height.max(1));
        let current = i32::from(self.help_scroll.offset);
        let target = match movement {
            Movement::Down => current + 1,
            Movement::Up => current - 1,
            Movement::PageDown => current + page_height,
            Movement::PageUp => current - page_height,
            Movement::Start => 0,
            Movement::End => i32::from(viewport.max_scroll_offset),
        };
        self.scroll_help_to(u16::try_from(target.max(0)).unwrap_or(u16::MAX));
    }

    fn scroll_help_to(&mut self, offset: u16) {
        self.help_scroll.offset = offset.min(self.help_scroll.viewport.max_scroll_offset);
    }
}

#[cfg(test)]
mod tests;
