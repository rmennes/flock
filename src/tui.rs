use std::time::{Duration, Instant};

use anyhow::Context;
use crossterm::event::{self, Event};
use ratatui::DefaultTerminal;

use crate::app::App;
use crate::ui;

const TICK: Duration = Duration::from_secs(1);

/// Runs the interactive dashboard until the user quits. The terminal is restored on return,
/// on error and on panic.
pub fn run(app: &mut App) -> anyhow::Result<()> {
    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(error) => {
            ratatui::restore();
            return Err(error).context("initializing terminal");
        }
    };
    let result = run_event_loop(&mut terminal, app);
    ratatui::restore();
    result
}

fn run_event_loop(terminal: &mut DefaultTerminal, app: &mut App) -> anyhow::Result<()> {
    app.refresh();
    let mut last_tick = Instant::now();
    while !app.should_quit() {
        terminal
            .draw(|frame| ui::render(frame, app))
            .context("drawing frame")?;
        let until_next_tick = TICK.saturating_sub(last_tick.elapsed());
        if event::poll(until_next_tick).context("polling terminal events")?
            && let Event::Key(key) = event::read().context("reading terminal event")?
        {
            app.handle_key(key);
        }
        if last_tick.elapsed() >= TICK {
            app.refresh();
            last_tick = Instant::now();
        }
    }
    Ok(())
}
