/// How the session table arranges its rows, cycled at runtime like htop's tree mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ViewMode {
    Flat,
    /// Sessions fold out the subagents they spawned.
    #[default]
    Tree,
    /// Sessions grouped under their repository.
    Project,
    /// Sessions grouped by the app, terminal or multiplexer they run in.
    Host,
}

impl ViewMode {
    pub const ALL: [ViewMode; 4] = [
        ViewMode::Flat,
        ViewMode::Tree,
        ViewMode::Project,
        ViewMode::Host,
    ];

    pub fn next(self) -> Self {
        match self {
            ViewMode::Flat => ViewMode::Tree,
            ViewMode::Tree => ViewMode::Project,
            ViewMode::Project => ViewMode::Host,
            ViewMode::Host => ViewMode::Flat,
        }
    }

    /// The name used in the header, the config file and `--view`.
    pub fn name(self) -> &'static str {
        match self {
            ViewMode::Flat => "flat",
            ViewMode::Tree => "tree",
            ViewMode::Project => "project",
            ViewMode::Host => "host",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_round_trips_through_its_name() {
        for view in ViewMode::ALL {
            assert_eq!(ViewMode::from_name(view.name()), Some(view));
        }
    }

    #[test]
    fn unknown_names_are_rejected() {
        assert_eq!(ViewMode::from_name("Tree"), None);
        assert_eq!(ViewMode::from_name("forest"), None);
    }
}
