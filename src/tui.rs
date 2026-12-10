use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use crossterm::event::{self, DisableFocusChange, EnableFocusChange, Event};
use crossterm::execute;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use ratatui::DefaultTerminal;

use crate::app::{App, DecisionRequest, JumpRequest};
use crate::history::{self, ResolvedTranscript};
use crate::jump::{self, JumpOutcome};
use crate::kill;
use crate::notify::PendingNotification;
use crate::ui;

const TICK: Duration = Duration::from_secs(1);
/// Claude Code touches several files per state change; one refresh covers the burst.
const WATCH_DEBOUNCE: Duration = Duration::from_millis(50);

enum LoopEvent {
    Terminal(Event),
    TerminalFailed(std::io::Error),
    SessionsChanged,
    WatchFailed(notify::Error),
    JumpFinished(anyhow::Result<JumpOutcome>),
    NotificationFinished(anyhow::Result<()>),
    DecisionSent(DecisionRequest, anyhow::Result<()>),
    HistoryResolved(Vec<ResolvedTranscript>),
}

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
    let is_reporting_focus = app.is_notifying() && enable_focus_reporting().is_ok();
    if is_reporting_focus {
        disable_focus_reporting_on_panic();
    }
    let result = run_event_loop(&mut terminal, app);
    if is_reporting_focus {
        disable_focus_reporting().ok();
    }
    ratatui::restore();
    result
}

fn enable_focus_reporting() -> std::io::Result<()> {
    execute!(std::io::stdout(), EnableFocusChange)
}

fn disable_focus_reporting() -> std::io::Result<()> {
    execute!(std::io::stdout(), DisableFocusChange)
}

fn disable_focus_reporting_on_panic() {
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        disable_focus_reporting().ok();
        previous_hook(info);
    }));
}

fn run_event_loop(terminal: &mut DefaultTerminal, app: &mut App) -> anyhow::Result<()> {
    let (sender, events) = mpsc::channel();
    forward_terminal_events(sender.clone());
    let _watcher = match watch_sessions(app, sender.clone()) {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            app.report_watch_error(&error);
            None
        }
    };
    let mut next_refresh = Instant::now();
    while !app.should_quit() {
        if Instant::now() >= next_refresh {
            app.refresh();
            next_refresh = Instant::now() + TICK;
        }
        let frame_area = terminal
            .draw(|frame| ui::render(frame, app))
            .context("drawing frame")?
            .area;
        app.set_detail_viewport(ui::detail_viewport(app, frame_area));
        next_refresh = handle_next_event(app, &events, next_refresh)?;
        if let Some(request) = app.take_jump_request() {
            run_jump_in_background(request, sender.clone());
        }
        if let Some(pending) = app.take_pending_notification() {
            deliver_in_background(pending, sender.clone());
        }
        if let Some(request) = app.take_decision_request() {
            send_decision_in_background(request, sender.clone());
        }
        if let Some(load) = app.take_history_load() {
            let sender = sender.clone();
            history::loader::spawn(load, move |chunk| {
                sender.send(LoopEvent::HistoryResolved(chunk)).is_ok()
            });
        }
        if let Some(request) = app.take_kill_request() {
            let result = kill::terminate(request.pid, &request.process_start_time);
            app.finish_kill(&request, result);
        }
        if let Some(request) = app.take_action_request() {
            let result = request.task.run();
            app.finish_action(&request, result);
        }
    }
    Ok(())
}

/// Adapters run external commands, several for Rex, so the UI keeps drawing meanwhile.
fn run_jump_in_background(request: JumpRequest, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let outcome = jump::jump(&request.location, &request.cwd);
        sender.send(LoopEvent::JumpFinished(outcome)).ok();
    });
}

/// The command may take a while to start, so the UI keeps drawing meanwhile.
fn deliver_in_background(pending: PendingNotification, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let result = pending.delivery.deliver(&pending.notification);
        sender.send(LoopEvent::NotificationFinished(result)).ok();
    });
}

fn send_decision_in_background(request: DecisionRequest, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let result = jump::send_prompt_key(&request.location, request.decision.prompt_key());
        sender.send(LoopEvent::DecisionSent(request, result)).ok();
    });
}

/// Waits for one event or the refresh deadline, and returns the possibly earlier deadline.
fn handle_next_event(
    app: &mut App,
    events: &Receiver<LoopEvent>,
    next_refresh: Instant,
) -> anyhow::Result<Instant> {
    match events.recv_timeout(next_refresh.saturating_duration_since(Instant::now())) {
        Ok(LoopEvent::Terminal(Event::Key(key))) => app.handle_key(key),
        Ok(LoopEvent::Terminal(Event::FocusGained)) => app.set_terminal_focus(true),
        Ok(LoopEvent::Terminal(Event::FocusLost)) => app.set_terminal_focus(false),
        Ok(LoopEvent::Terminal(_)) | Err(RecvTimeoutError::Timeout) => {}
        Ok(LoopEvent::TerminalFailed(error)) => {
            return Err(error).context("reading terminal event");
        }
        Ok(LoopEvent::SessionsChanged) => {
            return Ok(next_refresh.min(Instant::now() + WATCH_DEBOUNCE));
        }
        Ok(LoopEvent::WatchFailed(error)) => app.report_watch_error(&error.into()),
        Ok(LoopEvent::JumpFinished(outcome)) => app.finish_jump(outcome),
        Ok(LoopEvent::NotificationFinished(result)) => app.finish_notification(result),
        Ok(LoopEvent::DecisionSent(request, result)) => app.finish_decision(&request, result),
        Ok(LoopEvent::HistoryResolved(chunk)) => app.apply_history_chunk(chunk),
        Err(RecvTimeoutError::Disconnected) => anyhow::bail!("terminal input stopped"),
    }
    Ok(next_refresh)
}

/// Sending only fails once the event loop has returned, so the senders then just stop.
fn forward_terminal_events(sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        loop {
            match event::read() {
                Ok(terminal_event) => {
                    if sender.send(LoopEvent::Terminal(terminal_event)).is_err() {
                        return;
                    }
                }
                Err(error) => {
                    sender.send(LoopEvent::TerminalFailed(error)).ok();
                    return;
                }
            }
        }
    });
}

fn watch_sessions(app: &App, sender: Sender<LoopEvent>) -> anyhow::Result<RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |change: notify::Result<notify::Event>| {
        let loop_event = match change {
            Ok(_) => LoopEvent::SessionsChanged,
            Err(error) => LoopEvent::WatchFailed(error),
        };
        sender.send(loop_event).ok();
    })
    .context("starting file watcher")?;
    for path in app.watch_paths()? {
        watcher
            .watch(&path, RecursiveMode::NonRecursive)
            .with_context(|| format!("watching {}", path.display()))?;
    }
    Ok(watcher)
}
