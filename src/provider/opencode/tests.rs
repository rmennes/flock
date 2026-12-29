use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::server::PendingPermission;
use super::*;
use crate::model::{EpochMillis, Location, SessionProcess};
use crate::provider::windows::AgentWindow;

const WINDOW_START_TEXT: &str = "Mon Dec  7 14:26:39 2026";
const WINDOW_STARTED_AT: u64 = 1_796_653_599_000;
const PROJECT: &str = "/work/webapp";

struct FakeServer(Option<Snapshot>);

/// A server whose snapshot leaves out a session it can still be asked for.
struct PagedServer(ServerSession);

impl OpenCodeServer for PagedServer {
    fn snapshot(&mut self) -> anyhow::Result<Option<Snapshot>> {
        Ok(Some(Snapshot::default()))
    }

    fn sessions_named(&mut self, session_ids: &[String]) -> anyhow::Result<Vec<ServerSession>> {
        assert_eq!(session_ids, std::slice::from_ref(&self.0.id));
        Ok(vec![self.0.clone()])
    }
}

impl OpenCodeServer for FakeServer {
    fn snapshot(&mut self) -> anyhow::Result<Option<Snapshot>> {
        Ok(self.0.clone())
    }

    fn sessions_named(&mut self, _session_ids: &[String]) -> anyhow::Result<Vec<ServerSession>> {
        Ok(Vec::new())
    }
}

struct FakeWindows {
    windows: Vec<AgentWindow>,
    listings: Arc<AtomicUsize>,
}

impl WindowLister for FakeWindows {
    fn windows_of(&mut self, program: &str) -> anyhow::Result<Vec<AgentWindow>> {
        assert_eq!(program, "opencode");
        self.listings.fetch_add(1, Ordering::Relaxed);
        Ok(self.windows.clone())
    }
}

/// A session from before the window started, not used in it.
fn session(id: &str) -> ServerSession {
    ServerSession {
        id: id.into(),
        directory: PROJECT.into(),
        created_at: EpochMillis(WINDOW_STARTED_AT - 100),
        updated_at: EpochMillis(WINDOW_STARTED_AT - 50),
        idle_at: Some(EpochMillis(WINDOW_STARTED_AT - 50)),
        ..ServerSession::default()
    }
}

fn finished(id: &str, after_window_start: u64) -> ServerSession {
    let finished_at = EpochMillis(WINDOW_STARTED_AT + after_window_start);
    ServerSession {
        updated_at: finished_at,
        idle_at: Some(finished_at),
        ..session(id)
    }
}

fn window(pid: u32, arguments: &[&str]) -> AgentWindow {
    AgentWindow {
        process: SessionProcess {
            pid,
            start_time: WINDOW_START_TEXT.into(),
        },
        directory: PROJECT.into(),
        arguments: std::iter::once("opencode")
            .chain(arguments.iter().copied())
            .map(str::to_owned)
            .collect(),
        location: Location::Tmux {
            pane: format!("%{pid}"),
        },
    }
}

fn snapshot_of(sessions: Vec<ServerSession>) -> Snapshot {
    Snapshot {
        sessions,
        ..Snapshot::default()
    }
}

fn active(mut snapshot: Snapshot, id: &str) -> Snapshot {
    snapshot.active_session_ids.insert(id.into());
    snapshot
}

fn collect(snapshot: Snapshot, windows: Vec<AgentWindow>) -> Vec<Session> {
    let lister = FakeWindows {
        windows,
        listings: Arc::default(),
    };
    OpenCodeProvider::new(Box::new(FakeServer(Some(snapshot))), Box::new(lister))
        .collect()
        .expect("collects")
}

fn ids(sessions: &[Session]) -> Vec<&str> {
    sessions
        .iter()
        .map(|session| session.session_id.as_str())
        .collect()
}

fn pid_of(session: &Session) -> Option<u32> {
    session.process.as_ref().map(|process| process.pid)
}

#[test]
fn no_server_means_no_sessions_and_no_window_listing() {
    let listings = Arc::new(AtomicUsize::new(0));
    let lister = FakeWindows {
        windows: Vec::new(),
        listings: Arc::clone(&listings),
    };
    let mut provider = OpenCodeProvider::new(Box::new(FakeServer(None)), Box::new(lister));

    let sessions = provider.collect().expect("collects");

    assert!(sessions.is_empty());
    assert_eq!(listings.load(Ordering::Relaxed), 0);
}

#[test]
fn a_pending_permission_outranks_working_and_names_only_its_kind() {
    let mut snapshot = active(snapshot_of(vec![session("a")]), "a");
    snapshot.permissions = vec![PendingPermission {
        session_id: "a".into(),
        action: "shell".into(),
    }];

    let sessions = collect(snapshot, Vec::new());

    assert_eq!(sessions[0].attention, Attention::NeedsPermission);
    assert_eq!(
        sessions[0].waiting_reason.as_deref(),
        Some("permission: shell")
    );
    assert_eq!(sessions[0].attention_source, AttentionSource::Reported);
}

#[test]
fn a_pending_form_needs_an_answer() {
    let mut snapshot = active(snapshot_of(vec![session("a")]), "a");
    snapshot.form_session_ids = HashSet::from(["a".to_owned()]);

    let sessions = collect(snapshot, Vec::new());

    assert_eq!(sessions[0].attention, Attention::NeedsAnswer);
}

#[test]
fn a_working_session_without_a_window_has_a_row_without_a_process() {
    let snapshot = active(snapshot_of(vec![session("a")]), "a");

    let sessions = collect(snapshot, Vec::new());

    assert_eq!(sessions[0].attention, Attention::Working);
    assert_eq!(sessions[0].location, Location::Unknown);
    assert_eq!(sessions[0].process, None);
}

#[test]
fn an_idle_session_without_a_window_has_no_row() {
    let sessions = collect(snapshot_of(vec![finished("a", 5)]), Vec::new());

    assert!(sessions.is_empty());
}

#[test]
fn an_idle_session_that_finished_in_the_only_window_of_its_directory_is_paired_with_it() {
    let sessions = collect(snapshot_of(vec![finished("a", 5)]), vec![window(7, &[])]);

    assert_eq!(pid_of(&sessions[0]), Some(7));
    assert_eq!(sessions[0].location, Location::Tmux { pane: "%7".into() });
    assert_eq!(sessions[0].attention, Attention::Idle);
    assert_eq!(
        sessions[0].status_updated_at,
        Some(EpochMillis(WINDOW_STARTED_AT + 5))
    );
}

#[test]
fn a_window_claims_only_the_session_that_finished_last_since_it_started() {
    let snapshot = snapshot_of(vec![
        session("before"),
        finished("earlier", 5),
        finished("latest", 9),
    ]);

    let sessions = collect(snapshot, vec![window(7, &[])]);

    assert_eq!(ids(&sessions), ["latest"]);
}

#[test]
fn a_window_continuing_the_last_session_claims_it_before_any_turn() {
    let older = ServerSession {
        updated_at: EpochMillis(WINDOW_STARTED_AT - 80),
        ..session("older")
    };
    let snapshot = snapshot_of(vec![older, session("last")]);

    let sessions = collect(snapshot, vec![window(7, &["--continue"])]);

    assert_eq!(ids(&sessions), ["last"]);
    assert_eq!(pid_of(&sessions[0]), Some(7));
}

#[test]
fn a_window_neither_resuming_nor_continuing_claims_no_earlier_session() {
    let sessions = collect(snapshot_of(vec![session("a")]), vec![window(7, &[])]);

    assert!(sessions.is_empty());
}

#[test]
fn a_continuing_window_with_a_finished_turn_claims_that_session_only() {
    let snapshot = snapshot_of(vec![session("earlier"), finished("since", 5)]);

    let sessions = collect(snapshot, vec![window(7, &["-c"])]);

    assert_eq!(ids(&sessions), ["since"]);
}

#[test]
fn a_session_never_prompted_has_no_row_even_when_a_window_continues_it() {
    let empty = ServerSession {
        idle_at: None,
        ..session("empty")
    };

    let sessions = collect(snapshot_of(vec![empty]), vec![window(7, &["-c"])]);

    assert!(sessions.is_empty());
}

#[test]
fn a_window_resuming_a_session_from_another_directory_is_that_sessions_window() {
    let elsewhere = ServerSession {
        directory: "/work/other".into(),
        ..session("resumed")
    };

    let sessions = collect(
        snapshot_of(vec![elsewhere]),
        vec![window(7, &["-s", "resumed"])],
    );

    assert_eq!(pid_of(&sessions[0]), Some(7));
}

#[test]
fn two_windows_in_a_directory_give_two_claimed_rows_and_no_window_to_jump_to() {
    let snapshot = snapshot_of(vec![finished("first", 5), finished("second", 9)]);

    let sessions = collect(snapshot, vec![window(7, &[]), window(8, &[])]);

    assert_eq!(ids(&sessions), ["first", "second"]);
    for session in &sessions {
        assert_eq!(session.location, Location::Ambiguous { window_count: 2 });
        assert_eq!(session.process, None);
    }
}

#[test]
fn the_session_named_on_a_command_line_is_in_that_window() {
    let snapshot = snapshot_of(vec![session("resumed")]);

    let sessions = collect(
        snapshot,
        vec![window(7, &["-s", "resumed"]), window(8, &[])],
    );

    assert_eq!(pid_of(&sessions[0]), Some(7));
}

#[test]
fn servers_and_one_shot_commands_are_not_counted_as_windows() {
    let processes = vec![
        window(1, &["serve"]),
        window(2, &["run", "fix it"]),
        window(7, &[]),
    ];

    let sessions = collect(snapshot_of(vec![finished("a", 5)]), processes);

    assert_eq!(pid_of(&sessions[0]), Some(7));
}

#[cfg(unix)]
#[test]
fn a_symlinked_directory_matches_the_directory_it_points_to() {
    let parent = tempfile::tempdir().expect("temp dir");
    let real = parent.path().join("real");
    let link = parent.path().join("link");
    std::fs::create_dir(&real).expect("directory");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");
    let in_link = ServerSession {
        directory: link,
        ..finished("a", 5)
    };
    let in_real = AgentWindow {
        directory: real,
        ..window(7, &[])
    };

    let sessions = collect(snapshot_of(vec![in_link]), vec![in_real]);

    assert_eq!(pid_of(&sessions[0]), Some(7));
}

#[test]
fn a_failed_last_turn_reads_as_errored() {
    let failed = ServerSession {
        has_failed: true,
        ..finished("a", 5)
    };

    let sessions = collect(snapshot_of(vec![failed]), vec![window(7, &[])]);

    assert_eq!(sessions[0].attention, Attention::Errored);
}

#[test]
fn a_session_is_named_after_its_directory_and_titled_by_the_server() {
    let titled = ServerSession {
        title: Some("Fix the login".into()),
        model: Some("fake-model".into()),
        ..session("a")
    };
    let mut snapshot = active(snapshot_of(vec![titled]), "a");
    snapshot.version = Some("2.5.1".into());

    let sessions = collect(snapshot, Vec::new());

    assert_eq!(sessions[0].agent, Agent::OpenCode);
    assert_eq!(sessions[0].name, "webapp");
    assert_eq!(sessions[0].title.as_deref(), Some("Fix the login"));
    assert_eq!(sessions[0].model.as_deref(), Some("fake-model"));
    assert_eq!(sessions[0].version.as_deref(), Some("2.5.1"));
    assert_eq!(sessions[0].cwd, PathBuf::from(PROJECT));
}

#[test]
fn a_session_named_on_a_command_line_has_a_row_however_old_it_is() {
    let lister = FakeWindows {
        windows: vec![window(7, &["-s", "old"])],
        listings: Arc::default(),
    };
    let server = PagedServer(session("old"));
    let mut provider = OpenCodeProvider::new(Box::new(server), Box::new(lister));

    let sessions = provider.collect().expect("collects");

    assert_eq!(ids(&sessions), ["old"]);
}

/// A provider whose server and windows change between refreshes.
struct Watched {
    provider: OpenCodeProvider,
    snapshot: Arc<Mutex<Snapshot>>,
    windows: Arc<Mutex<Vec<AgentWindow>>>,
}

struct ChangingServer(Arc<Mutex<Snapshot>>);

impl OpenCodeServer for ChangingServer {
    fn snapshot(&mut self) -> anyhow::Result<Option<Snapshot>> {
        Ok(Some(self.0.lock().expect("snapshot").clone()))
    }

    fn sessions_named(&mut self, _session_ids: &[String]) -> anyhow::Result<Vec<ServerSession>> {
        Ok(Vec::new())
    }
}

struct ChangingWindows(Arc<Mutex<Vec<AgentWindow>>>);

impl WindowLister for ChangingWindows {
    fn windows_of(&mut self, _program: &str) -> anyhow::Result<Vec<AgentWindow>> {
        Ok(self.0.lock().expect("windows").clone())
    }
}

impl Watched {
    fn over(sessions: Vec<ServerSession>, windows: Vec<AgentWindow>) -> Self {
        let snapshot = Arc::new(Mutex::new(snapshot_of(sessions)));
        let windows = Arc::new(Mutex::new(windows));
        let provider = OpenCodeProvider::new(
            Box::new(ChangingServer(Arc::clone(&snapshot))),
            Box::new(ChangingWindows(Arc::clone(&windows))),
        );
        Self {
            provider,
            snapshot,
            windows,
        }
    }

    fn refresh(&mut self) -> Vec<Session> {
        self.provider.collect().expect("collects")
    }

    fn close(&mut self, pid: u32) {
        let mut windows = self.windows.lock().expect("windows");
        windows.retain(|window| window.process.pid != pid);
    }

    fn open(&mut self, window: AgentWindow) {
        self.windows.lock().expect("windows").push(window);
    }

    fn set_sessions(&mut self, sessions: Vec<ServerSession>) {
        self.snapshot.lock().expect("snapshot").sessions = sessions;
    }
}

const UNSURE_OF_ONE_WINDOW: Location = Location::Ambiguous { window_count: 1 };

fn started_after_the_turn(window: AgentWindow) -> AgentWindow {
    AgentWindow {
        process: SessionProcess {
            start_time: "Wed Jan  1 00:00:00 2098".into(),
            ..window.process
        },
        ..window
    }
}

#[test]
fn closing_one_of_two_windows_leaves_the_session_unsure_of_the_other() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[]), window(8, &[])]);
    watched.refresh();

    watched.close(7);
    watched.refresh();
    let sessions = watched.refresh();

    assert_eq!(sessions[0].location, UNSURE_OF_ONE_WINDOW);
    assert_eq!(sessions[0].process, None);
}

#[test]
fn a_bare_window_opened_after_a_close_does_not_make_the_session_surer() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[]), window(8, &[])]);
    watched.refresh();
    watched.close(7);
    watched.open(window(9, &[]));
    watched.refresh();

    assert_eq!(watched.refresh()[0].location, UNSURE_OF_ONE_WINDOW);
}

#[test]
fn a_session_waiting_in_the_remaining_window_keeps_it_as_a_possibility() {
    let mut watched = Watched::over(vec![session("a")], vec![window(7, &[]), window(8, &[])]);
    watched
        .snapshot
        .lock()
        .expect("snapshot")
        .permissions
        .push(PendingPermission {
            session_id: "a".into(),
            action: "shell".into(),
        });
    watched.refresh();

    watched.close(8);

    assert_eq!(watched.refresh()[0].location, UNSURE_OF_ONE_WINDOW);
}

#[test]
fn closing_one_of_two_windows_removes_no_idle_row() {
    let sessions = vec![finished("a", 6), finished("b", 5)];
    let mut watched = Watched::over(sessions, vec![window(7, &[]), window(8, &[])]);
    watched.refresh();

    watched.close(8);

    assert_eq!(ids(&watched.refresh()), ["a", "b"]);
}

#[test]
fn a_bare_window_opened_after_a_close_is_not_given_the_working_session() {
    let mut watched = Watched::over(vec![session("a")], vec![window(7, &[])]);
    watched
        .snapshot
        .lock()
        .expect("snapshot")
        .active_session_ids
        .insert("a".into());
    watched.refresh();
    watched.close(7);
    watched.refresh();
    watched.open(window(9, &[]));

    assert_eq!(watched.refresh()[0].location, Location::Unknown);
}

#[test]
fn a_session_finishing_a_turn_after_its_window_closed_is_paired_again() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[]), window(8, &[])]);
    watched.refresh();
    watched.close(7);
    watched.refresh();

    watched.set_sessions(vec![finished("a", 6)]);

    assert_eq!(pid_of(&watched.refresh()[0]), Some(8));
}

#[test]
fn a_working_session_whose_window_closed_is_not_placed_in_another() {
    let mut watched = Watched::over(vec![session("a")], vec![window(7, &[])]);
    watched
        .snapshot
        .lock()
        .expect("snapshot")
        .active_session_ids
        .insert("a".into());
    watched.refresh();
    watched.open(window(8, &[]));
    watched.close(7);

    let sessions = watched.refresh();

    assert_eq!(sessions[0].location, Location::Unknown);
    assert_eq!(sessions[0].process, None);
}

#[test]
fn closing_a_window_opened_after_a_turn_keeps_the_session_where_it_was() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[])]);
    watched.refresh();
    watched.open(started_after_the_turn(window(8, &[])));
    watched.refresh();

    watched.close(8);

    assert_eq!(pid_of(&watched.refresh()[0]), Some(7));
}

#[test]
fn closing_a_window_that_was_opened_after_the_turn_before_lek_started_loses_nothing() {
    let later = started_after_the_turn(window(8, &[]));
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[]), later]);
    watched.refresh();

    watched.close(8);

    assert_eq!(ids(&watched.refresh()), ["a"]);
}

#[test]
fn a_window_opened_to_continue_a_closed_session_is_paired_with_it() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[])]);
    watched.refresh();
    watched.close(7);
    watched.refresh();

    watched.open(window(9, &["--continue"]));

    assert_eq!(pid_of(&watched.refresh()[0]), Some(9));
}

#[test]
fn a_window_naming_a_closed_session_is_paired_with_it() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[])]);
    watched.refresh();
    watched.close(7);
    watched.refresh();

    watched.open(window(9, &["-s", "a"]));

    assert_eq!(pid_of(&watched.refresh()[0]), Some(9));
}

#[test]
fn a_session_quit_and_continued_between_two_refreshes_is_in_the_new_window() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[])]);
    watched.refresh();

    watched.close(7);
    watched.open(window(9, &["--continue"]));

    assert_eq!(pid_of(&watched.refresh()[0]), Some(9));
}

#[test]
fn closing_a_window_does_not_bring_back_an_older_session() {
    let sessions = vec![
        finished("a", 7),
        finished("older", 5),
        finished("oldest", 3),
    ];
    let mut watched = Watched::over(sessions, vec![window(7, &[]), window(8, &[])]);
    assert_eq!(ids(&watched.refresh()), ["a", "older"]);

    watched.close(8);

    assert_eq!(ids(&watched.refresh()), ["a", "older"]);
}

/// Later than the start of a window opened by `started_after_the_turn`.
const AFTER_THE_LATER_START: u64 = 4_000_000_000_000;

#[test]
fn a_window_keeps_its_row_when_it_could_also_hold_the_closed_windows_session() {
    let sessions = vec![finished("a", AFTER_THE_LATER_START), finished("b", 5)];
    let later = started_after_the_turn(window(8, &[]));
    let mut watched = Watched::over(sessions, vec![window(7, &[]), later]);
    assert_eq!(ids(&watched.refresh()), ["a", "b"]);

    watched.close(8);

    assert_eq!(ids(&watched.refresh()), ["a", "b"]);
    assert_eq!(ids(&watched.refresh()), ["a", "b"]);
}

#[test]
fn a_continuing_window_keeps_its_row_when_the_other_window_closes() {
    let mut watched = Watched::over(
        vec![finished("a", 7), session("older")],
        vec![window(7, &[]), window(8, &["-c"])],
    );
    assert_eq!(ids(&watched.refresh()), ["a", "older"]);

    watched.close(7);

    assert_eq!(ids(&watched.refresh()), ["a", "older"]);
}

#[test]
fn closing_a_window_that_named_its_session_leaves_the_others_unsure() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(8, &[])]);
    watched.open(started_after_the_turn(window(9, &["-s", "a"])));
    watched.refresh();

    watched.close(9);

    assert_eq!(watched.refresh()[0].location, UNSURE_OF_ONE_WINDOW);
}

fn started_seconds_later(seconds: u64, window: AgentWindow) -> AgentWindow {
    AgentWindow {
        process: SessionProcess {
            start_time: format!("Mon Dec  7 14:26:{} 2026", 39 + seconds),
            ..window.process
        },
        ..window
    }
}

#[test]
fn closing_a_window_removes_no_row_further_down_the_chain_of_claims() {
    let sessions = vec![finished("a", 3000), finished("b", 1500), finished("c", 500)];
    let windows = vec![
        window(7, &[]),
        started_seconds_later(1, window(8, &[])),
        started_seconds_later(2, window(9, &[])),
    ];
    let mut watched = Watched::over(sessions, windows);
    assert_eq!(ids(&watched.refresh()), ["a", "b", "c"]);

    watched.close(9);

    assert_eq!(ids(&watched.refresh()), ["a", "b", "c"]);
    assert_eq!(ids(&watched.refresh()), ["a", "b", "c"]);
}

#[test]
fn a_held_row_ends_when_the_window_finishes_a_turn_in_another_session() {
    let mut watched = Watched::over(vec![finished("a", 5)], vec![window(7, &[])]);
    watched.open(started_after_the_turn(window(8, &[])));
    watched.refresh();
    watched.close(8);
    watched.refresh();

    watched.set_sessions(vec![finished("a", 5), finished("b", 6)]);

    assert_eq!(ids(&watched.refresh()), ["b"]);
}
