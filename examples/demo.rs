//! Runs lek on fictional sessions, for trying the UI without live agents and for
//! recording the README screenshots. The sessions have no recorded process start time,
//! so lek refuses to kill them, and their prompt answers go to terminals that do not exist.
//! With `story`, one session starts waiting a few seconds in.

use lek::api::{demo, tui};

fn main() -> anyhow::Result<()> {
    let is_story = std::env::args()
        .nth(1)
        .is_some_and(|argument| argument == "story");
    let mut app = if is_story {
        demo::story_app()
    } else {
        demo::app()
    };
    tui::run(&mut app)
}
