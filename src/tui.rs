use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use crossterm::event::{self, DisableFocusChange, EnableFocusChange, Event};
use crossterm::execute;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use ratatui::{DefaultTerminal, Frame};

use crate::actions::ActionRequest;
use crate::app::{
    App, ChatHistoryRequest, CollectionRequest, DecisionRequest, JumpRequest, KillRequest,
};
use crate::history::{self, ResolvedTranscript};
use crate::jump::{self, JumpOutcome};
use crate::kill;
use crate::model::ChatLog;
use crate::notify::PendingNotification;
use crate::provider::Collection;
use crate::terminal_palette;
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
    KillFinished(KillRequest, anyhow::Result<()>),
    ActionFinished(ActionRequest, anyhow::Result<()>),
    ChatHistoryRead(ChatHistoryRequest, anyhow::Result<ChatLog>),
    HistoryResolved(Vec<ResolvedTranscript>),
    SessionsCollected(Collection),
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
    let focus_restored = if is_reporting_focus {
        disable_focus_reporting().context("disabling focus reporting")
    } else {
        Ok(())
    };
    ratatui::restore();
    result.and(focus_restored)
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
        #[expect(
            clippy::unused_result_ok,
            reason = "a panic hook has no caller to report to, and the panic message follows"
        )]
        disable_focus_reporting().ok();
        previous_hook(info);
    }));
}

fn run_event_loop(terminal: &mut DefaultTerminal, app: &mut App) -> anyhow::Result<()> {
    let terminal_palette = terminal_palette::query().context("asking the terminal its colours")?;
    app.use_terminal_palette(terminal_palette);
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
            app.request_refresh();
            dispatch_requests(app, &sender);
            next_refresh = Instant::now() + TICK;
        }
        terminal
            .draw(|frame| draw(frame, app))
            .context("drawing frame")?;
        next_refresh = handle_next_event(app, &events, next_refresh)?;
        dispatch_requests(app, &sender);
    }
    Ok(())
}

/// Measures before rendering, so content that grew is already scrolled to in this frame.
fn draw(frame: &mut Frame, app: &mut App) {
    let frame_area = frame.area();
    app.set_viewport(ui::viewport(app, frame_area));
    app.set_help_viewport(ui::help_viewport(app, frame_area));
    ui::render(frame, app);
}

fn dispatch_requests(app: &mut App, sender: &Sender<LoopEvent>) {
    if let Some(request) = app.take_collection_request() {
        collect_in_background(request, sender.clone());
    }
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
    if let Some(request) = app.take_chat_history_request() {
        read_chat_history_in_background(request, sender.clone());
    }
    if let Some(request) = app.take_kill_request() {
        kill_in_background(request, sender.clone());
    }
    if let Some(request) = app.take_action_request() {
        run_action_in_background(request, sender.clone());
    }
}

/// Reading processes and transcripts takes a while, so the UI keeps drawing meanwhile.
fn collect_in_background(request: CollectionRequest, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        send_to_loop(&sender, LoopEvent::SessionsCollected(request.collect()));
    });
}

/// Adapters run external commands, several for Rex, so the UI keeps drawing meanwhile.
fn run_jump_in_background(request: JumpRequest, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let outcome = jump::jump(&request.location, &request.cwd);
        send_to_loop(&sender, LoopEvent::JumpFinished(outcome));
    });
}

/// The command may take a while to start, so the UI keeps drawing meanwhile.
fn deliver_in_background(pending: PendingNotification, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let result = pending.delivery.deliver(&pending.notification);
        send_to_loop(&sender, LoopEvent::NotificationFinished(result));
    });
}

fn send_decision_in_background(request: DecisionRequest, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let result = request.decision.send(request.agent, &request.location);
        send_to_loop(&sender, LoopEvent::DecisionSent(request, result));
    });
}

/// A transcript can be many megabytes, so the UI keeps drawing while it is read.
fn read_chat_history_in_background(request: ChatHistoryRequest, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let result = request.read();
        send_to_loop(&sender, LoopEvent::ChatHistoryRead(request, result));
    });
}

/// Terminating runs `ps` and `kill`, so the UI keeps drawing meanwhile.
fn kill_in_background(request: KillRequest, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let result = kill::kill_session(request.agent, &request.process);
        send_to_loop(&sender, LoopEvent::KillFinished(request, result));
    });
}

fn run_action_in_background(request: ActionRequest, sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        let result = request.task.run();
        send_to_loop(&sender, LoopEvent::ActionFinished(request, result));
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
        Ok(LoopEvent::KillFinished(request, result)) => app.finish_kill(&request, result),
        Ok(LoopEvent::ActionFinished(request, result)) => app.finish_action(&request, result),
        Ok(LoopEvent::ChatHistoryRead(request, result)) => {
            app.finish_chat_history(&request, result)
        }
        Ok(LoopEvent::HistoryResolved(chunk)) => app.apply_history_chunk(chunk),
        Ok(LoopEvent::SessionsCollected(collection)) => app.finish_collection(collection),
        Err(RecvTimeoutError::Disconnected) => anyhow::bail!("terminal input stopped"),
    }
    Ok(next_refresh)
}

/// Sending only fails once the event loop has returned, so the senders then just stop.
fn send_to_loop(sender: &Sender<LoopEvent>, event: LoopEvent) -> bool {
    sender.send(event).is_ok()
}

fn forward_terminal_events(sender: Sender<LoopEvent>) {
    thread::spawn(move || {
        loop {
            match event::read() {
                Ok(terminal_event) => {
                    if !send_to_loop(&sender, LoopEvent::Terminal(terminal_event)) {
                        return;
                    }
                }
                Err(error) => {
                    send_to_loop(&sender, LoopEvent::TerminalFailed(error));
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
        send_to_loop(&sender, loop_event);
    })
    .context("starting file watcher")?;
    for path in app.watch_paths()? {
        watcher
            .watch(&path, RecursiveMode::NonRecursive)
            .with_context(|| format!("watching {}", path.display()))?;
    }
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::ActionTask;
    use crate::app::scripted_provider::ScriptedProvider;
    use crate::app::{ChatHistory, ErrorSeverity, FooterMessage};
    use crate::approval::Decision;
    use crate::model::{Agent, ChatEntry, ChatRole, Location, Session, SessionProcess};
    use crate::provider::FixedProvider;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn next_event_applied(app: &mut App, event: LoopEvent) {
        let (sender, events) = mpsc::channel();
        sender.send(event).expect("receiver is alive");
        handle_next_event(app, &events, Instant::now() + TICK).expect("event is handled");
    }

    fn handled(app: &mut App, event: LoopEvent, next_refresh: Instant) -> anyhow::Result<Instant> {
        let (sender, events) = mpsc::channel();
        sender.send(event).expect("receiver is alive");
        handle_next_event(app, &events, next_refresh)
    }

    fn ctrl_c() -> LoopEvent {
        LoopEvent::Terminal(Event::Key(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
        )))
    }

    #[test]
    fn a_terminal_key_event_is_handled_by_the_app() {
        let mut app = App::new(Vec::new());

        next_event_applied(&mut app, ctrl_c());

        assert!(app.should_quit());
    }

    #[test]
    fn a_terminal_failure_stops_the_loop_with_context() {
        let mut app = App::new(Vec::new());
        let failure = LoopEvent::TerminalFailed(std::io::Error::other("tty gone"));

        let error = handled(&mut app, failure, Instant::now() + TICK).expect_err("loop stops");

        assert_eq!(format!("{error:#}"), "reading terminal event: tty gone");
    }

    #[test]
    fn a_closed_event_channel_stops_the_loop() {
        let mut app = App::new(Vec::new());
        let (sender, events) = mpsc::channel();
        drop(sender);

        let error = handle_next_event(&mut app, &events, Instant::now() + TICK)
            .expect_err("nothing can send anymore");

        assert_eq!(error.to_string(), "terminal input stopped");
    }

    #[test]
    fn a_quiet_wait_keeps_the_refresh_deadline() {
        let mut app = App::new(Vec::new());
        let (_sender, events) = mpsc::channel();
        let deadline = Instant::now() + Duration::from_millis(5);

        let next_refresh = handle_next_event(&mut app, &events, deadline).expect("timeout is ok");

        assert_eq!(next_refresh, deadline);
    }

    #[test]
    fn a_session_change_pulls_the_refresh_deadline_forward() {
        let mut app = App::new(Vec::new());
        let far_deadline = Instant::now() + Duration::from_secs(60);

        let next_refresh =
            handled(&mut app, LoopEvent::SessionsChanged, far_deadline).expect("handled");

        assert!(next_refresh <= Instant::now() + WATCH_DEBOUNCE);
    }

    #[test]
    fn a_session_change_does_not_postpone_a_nearer_refresh() {
        let mut app = App::new(Vec::new());
        let near_deadline = Instant::now();

        let next_refresh =
            handled(&mut app, LoopEvent::SessionsChanged, near_deadline).expect("handled");

        assert_eq!(next_refresh, near_deadline);
    }

    #[test]
    fn a_watch_failure_is_shown_as_a_warning() {
        let mut app = App::new(Vec::new());
        let failure = LoopEvent::WatchFailed(notify::Error::generic("inotify limit"));

        next_event_applied(&mut app, failure);

        let Some(FooterMessage::Error { text, severity }) = app.footer_message(Instant::now())
        else {
            panic!("expected a footer warning");
        };
        assert_eq!(text, "file watcher: inotify limit");
        assert_eq!(severity, ErrorSeverity::Warning);
    }

    #[test]
    fn a_failed_decision_event_reports_the_failure_in_the_status() {
        let mut app = App::new(Vec::new());
        let request = DecisionRequest {
            agent: Agent::Claude,
            session_name: "a".into(),
            location: Location::Unknown,
            decision: Decision::Deny,
        };
        let failure = LoopEvent::DecisionSent(request, Err(anyhow::anyhow!("pane closed")));

        next_event_applied(&mut app, failure);

        let status = app.action_status(Instant::now()).expect("decision status");
        assert_eq!(status.message, "deny a failed: pane closed");
    }

    #[test]
    fn a_requested_jump_runs_in_the_background_and_reports_back() {
        let session = Session {
            name: "a".into(),
            ..Session::default()
        };
        let mut app = App::new(vec![Box::new(FixedProvider(vec![session]))]);
        app.refresh();
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let (sender, events) = mpsc::channel();

        dispatch_requests(&mut app, &sender);
        handle_next_event(&mut app, &events, Instant::now() + Duration::from_secs(5))
            .expect("jump result arrives");

        let status = app.action_status(Instant::now()).expect("jump status");
        assert_eq!(
            status.message,
            "jump to a failed: no window found for this session"
        );
    }

    #[test]
    fn a_requested_refresh_collects_in_the_background_and_reports_back() {
        let session = Session {
            name: "a".into(),
            ..Session::default()
        };
        let mut app = App::new(vec![Box::new(FixedProvider(vec![session]))]);
        app.request_refresh();
        let (sender, events) = mpsc::channel();

        dispatch_requests(&mut app, &sender);
        handle_next_event(&mut app, &events, Instant::now() + Duration::from_secs(5))
            .expect("collection result arrives");

        assert_eq!(app.sessions().len(), 1);
    }

    #[test]
    fn a_requested_chat_history_is_read_in_the_background_and_reports_back() {
        let directory = tempfile::tempdir().expect("temp dir");
        let transcript_path = directory.path().join("missing.jsonl");
        let session = Session {
            session_id: "a".into(),
            transcript_path: Some(transcript_path),
            ..Session::default()
        };
        let mut app = App::new(vec![Box::new(FixedProvider(vec![session]))]);
        app.refresh();
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        let (sender, events) = mpsc::channel();

        dispatch_requests(&mut app, &sender);
        handle_next_event(&mut app, &events, Instant::now() + Duration::from_secs(5))
            .expect("history result arrives");

        let history = app.detail_view().expect("detail view").chat_history();
        assert!(matches!(history, ChatHistory::Failed(_)), "{history:?}");
    }

    #[test]
    fn a_following_view_draws_grown_content_already_scrolled_to_the_bottom() {
        let answer_of = |line_count: usize| {
            let text = (1..=line_count)
                .map(|line| format!("line {line}"))
                .collect::<Vec<_>>()
                .join("\n");
            Session {
                session_id: "a".into(),
                recent_chat: ChatLog {
                    entries: vec![ChatEntry {
                        role: ChatRole::Assistant,
                        text,
                    }],
                    omitted: 0,
                },
                ..Session::default()
            }
        };
        let provider = ScriptedProvider(vec![vec![answer_of(40)], vec![answer_of(60)]].into());
        let mut app = App::new(vec![Box::new(provider)]);
        app.refresh();
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("test terminal");
        terminal.draw(|frame| draw(frame, &mut app)).expect("draws");
        app.handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE));
        app.refresh();

        terminal.draw(|frame| draw(frame, &mut app)).expect("draws");

        let screen: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains("line 60"), "{screen}");
    }

    #[test]
    fn dispatching_with_nothing_requested_sends_nothing() {
        let mut app = App::new(Vec::new());
        let (sender, events) = mpsc::channel();

        dispatch_requests(&mut app, &sender);

        assert!(events.try_recv().is_err());
    }

    #[test]
    fn a_finished_kill_event_reports_the_result_in_the_status() {
        let mut app = App::new(Vec::new());
        let request = KillRequest {
            session_name: "a".into(),
            agent: Agent::Claude,
            process: SessionProcess {
                pid: 11,
                start_time: "start".into(),
            },
            subagent_type: None,
        };

        next_event_applied(&mut app, LoopEvent::KillFinished(request, Ok(())));

        let status = app.action_status(Instant::now()).expect("kill status");
        assert_eq!(status.message, "sent SIGTERM to a (pid 11)");
    }

    #[test]
    fn a_finished_action_event_reports_the_result_in_the_status() {
        let mut app = App::new(Vec::new());
        let request = ActionRequest {
            task: ActionTask::Copy("text".into()),
            success_message: "copied".into(),
        };

        next_event_applied(&mut app, LoopEvent::ActionFinished(request, Ok(())));

        let status = app.action_status(Instant::now()).expect("action status");
        assert_eq!(status.message, "copied");
    }
}
