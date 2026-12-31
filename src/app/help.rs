//! The help popup's tabs, and scrolling them on terminals too short to show one.

use super::keymap::Movement;
use super::{App, Viewport};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum HelpTab {
    #[default]
    Keys,
    Glossary,
}

#[derive(Debug, Default)]
pub(super) struct HelpState {
    tab: HelpTab,
    offset: u16,
    viewport: Viewport,
}

impl App {
    pub(crate) fn help_tab(&self) -> HelpTab {
        self.help.tab
    }

    pub fn help_scroll_offset(&self) -> u16 {
        self.help.offset
    }

    /// Clamps the offset to help content that may have changed size since the last draw.
    pub fn set_help_viewport(&mut self, viewport: Viewport) {
        self.help.viewport = viewport;
        self.scroll_help_to(self.help.offset);
    }

    pub(super) fn open_help(&mut self) {
        self.help = HelpState::default();
        self.open_overlay(super::mode::Overlay::Help);
    }

    pub(super) fn switch_help_tab(&mut self) {
        self.help.tab = match self.help.tab {
            HelpTab::Keys => HelpTab::Glossary,
            HelpTab::Glossary => HelpTab::Keys,
        };
        self.help.offset = 0;
    }

    pub(super) fn scroll_help(&mut self, movement: Movement) {
        let viewport = self.help.viewport;
        let page_height = i32::from(viewport.page_height.max(1));
        let current = i32::from(self.help.offset);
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
        self.help.offset = offset.min(self.help.viewport.max_scroll_offset);
    }
}

#[cfg(test)]
mod tests;
