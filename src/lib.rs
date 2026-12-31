mod actions;
mod app;
mod approval;
mod civil_date;
mod command_line;
mod config;
mod config_writer;
mod cost_ledger;
#[cfg(any(test, feature = "demo-support"))]
mod demo;
#[cfg(feature = "demo-support")]
mod demo_app;
mod fs_util;
mod history;
mod jump;
mod kill;
mod marks;
mod model;
mod named_choice;
mod notify;
mod pending_request;
mod provider;
mod search;
mod seen;
mod state_file;
mod terminal_palette;
mod tui;
mod ui;
mod xdg;

pub mod api {
    pub use crate::app::{App, ViewMode};
    pub use crate::marks::MarksStore;
    pub use crate::model::Session;
    pub use crate::notify::Notifier;
    pub use crate::provider::Provider;

    pub mod config {
        pub use crate::config::{Config, load, parse_view};
    }
    pub mod cost_ledger {
        pub use crate::cost_ledger::state_path;
    }
    pub mod marks {
        pub use crate::marks::state_path;
    }
    pub mod provider {
        pub use crate::provider::{collect_all, default_providers};
    }
    pub mod seen {
        pub use crate::seen::state_path;
    }
    pub mod tui {
        pub use crate::tui::run;
    }

    #[cfg(feature = "demo-support")]
    pub mod demo {
        pub use crate::demo_app::{app, story_app};
    }
}
