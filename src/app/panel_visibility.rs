use crate::named_choice::NamedChoice;

/// A dashboard panel the user can show or hide with its number key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Usage,
    Context,
    Detail,
}

impl NamedChoice for Panel {
    const ALL: &'static [Self] = &[Panel::Usage, Panel::Context, Panel::Detail];

    /// The name used in the config file and the footer.
    fn name(self) -> &'static str {
        match self {
            Panel::Usage => "usage",
            Panel::Context => "context",
            Panel::Detail => "detail",
        }
    }
}

impl Panel {
    pub fn digit(self) -> char {
        match self {
            Panel::Usage => '1',
            Panel::Context => '2',
            Panel::Detail => '3',
        }
    }

    pub fn superscript_digit(self) -> char {
        match self {
            Panel::Usage => '¹',
            Panel::Context => '²',
            Panel::Detail => '³',
        }
    }

    pub fn from_digit(digit: char) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|panel| panel.digit() == digit)
    }
}

/// Which dashboard panels the user has hidden; every panel starts visible.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PanelVisibility {
    hidden: [bool; Panel::ALL.len()],
}

impl PanelVisibility {
    pub fn with_hidden(hidden_panels: &[Panel]) -> Self {
        let mut visibility = Self::default();
        for &panel in hidden_panels {
            visibility.hide(panel);
        }
        visibility
    }

    pub fn is_visible(self, panel: Panel) -> bool {
        !self.hidden[panel as usize]
    }

    pub fn hide(&mut self, panel: Panel) {
        self.hidden[panel as usize] = true;
    }

    pub fn toggle(&mut self, panel: Panel) {
        self.hidden[panel as usize] = !self.hidden[panel as usize];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_panel_round_trips_through_its_name_and_digit() {
        for &panel in Panel::ALL {
            assert_eq!(Panel::from_name(panel.name()), Some(panel));
            assert_eq!(Panel::from_digit(panel.digit()), Some(panel));
        }
    }

    #[test]
    fn unknown_names_and_digits_are_rejected() {
        assert_eq!(Panel::from_name("Usage"), None);
        assert_eq!(Panel::from_digit('4'), None);
        assert_eq!(Panel::from_digit('u'), None);
    }

    #[test]
    fn every_panel_starts_visible() {
        let visibility = PanelVisibility::default();

        assert!(
            Panel::ALL
                .iter()
                .copied()
                .all(|panel| visibility.is_visible(panel))
        );
    }

    #[test]
    fn toggling_a_panel_twice_shows_it_again() {
        let mut visibility = PanelVisibility::default();

        visibility.toggle(Panel::Context);
        assert!(!visibility.is_visible(Panel::Context));
        assert!(visibility.is_visible(Panel::Usage));

        visibility.toggle(Panel::Context);
        assert!(visibility.is_visible(Panel::Context));
    }

    #[test]
    fn with_hidden_hides_only_the_listed_panels() {
        let visibility = PanelVisibility::with_hidden(&[Panel::Usage, Panel::Detail]);

        assert!(!visibility.is_visible(Panel::Usage));
        assert!(visibility.is_visible(Panel::Context));
        assert!(!visibility.is_visible(Panel::Detail));
    }
}
