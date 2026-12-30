use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::*;

const PASSWORD: &str = "correct-horse-battery";
/// `opencode:correct-horse-battery`
const AUTHORIZATION: &str = "Basic b3BlbmNvZGU6Y29ycmVjdC1ob3JzZS1iYXR0ZXJ5";
const WAITING_ID: &str = "ses_d3dcd7a8cffeCmYPu6a6CTGD6f";
const DIRECTORY_QUERY: &str = "location%5Bdirectory%5D=%2Fwork%2Fproject";

/// Answers each request by its path, and remembers what was asked.
struct FakeServer {
    url: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

#[derive(Debug, Clone)]
struct Request {
    target: String,
    authorization: Option<String>,
}

struct Reply {
    path: &'static str,
    status: &'static str,
    body: String,
}

impl FakeServer {
    fn serving(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                answer(stream.expect("connection"), &replies, &recorded);
            }
        });
        Self { url, requests }
    }

    fn requests(&self) -> Vec<Request> {
        self.requests.lock().expect("requests").clone()
    }

    fn targets(&self) -> Vec<String> {
        self.requests()
            .into_iter()
            .map(|request| request.target)
            .collect()
    }
}

fn answer(mut stream: TcpStream, replies: &[Reply], recorded: &Mutex<Vec<Request>>) {
    let mut lines = BufReader::new(stream.try_clone().expect("stream"))
        .lines()
        .map(|line| line.expect("request line"))
        .take_while(|line| !line.is_empty());
    let request_line = lines.next().expect("request line");
    let target = request_line.split(' ').nth(1).expect("target").to_owned();
    let authorization = lines.find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        name.eq_ignore_ascii_case("authorization")
            .then(|| value.to_owned())
    });
    let path = target.split('?').next().unwrap_or_default();
    let (status, body) = replies
        .iter()
        .find(|reply| reply.path == path)
        .map_or(("404 Not Found", "{}"), |reply| {
            (reply.status, reply.body.as_str())
        });
    recorded.lock().expect("requests").push(Request {
        target: target.clone(),
        authorization,
    });
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:1/\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
    .expect("reply");
}

fn ok(path: &'static str, body: impl Into<String>) -> Reply {
    Reply {
        path,
        status: "200 OK",
        body: body.into(),
    }
}

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/opencode")
        .join(name);
    std::fs::read_to_string(path).expect("fixture")
}

fn recorded(scenario: &str) -> Vec<Reply> {
    vec![
        ok(
            "/api/session/active",
            fixture(&format!("{scenario}-active.json")),
        ),
        ok(
            "/api/session",
            fixture(&format!("{scenario}-sessions.json")),
        ),
        ok(
            "/api/permission/request",
            fixture(&format!("{scenario}-permissions.json")),
        ),
        ok("/api/form", fixture(&format!("{scenario}-forms.json"))),
    ]
}

struct Registered {
    _directory: tempfile::TempDir,
    path: PathBuf,
}

fn registered(url: &str) -> Registered {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("service.json");
    let registration = serde_json::json!({
        "id": "srv", "version": "2.5.1", "url": url, "pid": 4242, "password": PASSWORD,
    });
    std::fs::write(&path, registration.to_string()).expect("registration");
    Registered {
        _directory: directory,
        path,
    }
}

fn snapshot_of(url: &str) -> anyhow::Result<Option<Snapshot>> {
    let registration = registered(url);
    HttpServer::with_registration(registration.path.clone(), |_| Ok(true)).snapshot()
}

fn error_from(replies: Vec<Reply>) -> String {
    let server = FakeServer::serving(replies);
    let error = snapshot_of(&server.url).expect_err("an unreadable server");
    format!("{error:#} {error:?}")
}

#[test]
fn a_pending_permission_is_read_with_its_session() {
    let server = FakeServer::serving(recorded("permission"));

    let snapshot = snapshot_of(&server.url)
        .expect("snapshot")
        .expect("running server");

    assert_eq!(snapshot.version.as_deref(), Some("2.5.1"));
    assert_eq!(snapshot.sessions.len(), 4);
    assert_eq!(
        snapshot.active_session_ids,
        [WAITING_ID.to_owned()].into_iter().collect()
    );
    assert_eq!(
        snapshot.permissions,
        [PendingPermission {
            session_id: WAITING_ID.into(),
            action: "shell".into(),
        }]
    );
    assert!(snapshot.form_session_ids.is_empty());
    assert_eq!(
        snapshot.sessions[0],
        ServerSession {
            id: WAITING_ID.into(),
            title: None,
            directory: "/work/project".into(),
            model: Some("fake-model".into()),
            created_at: EpochMillis(1_798_554_420_604),
            updated_at: EpochMillis(1_798_554_491_502),
            idle_at: Some(EpochMillis(1_798_554_456_070)),
            has_failed: false,
        }
    );
    assert_eq!(
        snapshot
            .sessions
            .iter()
            .filter(|session| session.has_failed)
            .count(),
        1
    );
}

#[test]
fn a_pending_question_is_read_as_a_form() {
    let server = FakeServer::serving(recorded("question"));

    let snapshot = snapshot_of(&server.url)
        .expect("snapshot")
        .expect("running server");

    assert_eq!(
        snapshot.form_session_ids,
        [WAITING_ID.to_owned()].into_iter().collect()
    );
    assert!(snapshot.permissions.is_empty());
}

#[test]
fn every_request_is_authorized_and_pending_ones_name_the_directory() {
    let server = FakeServer::serving(recorded("permission"));

    snapshot_of(&server.url).expect("snapshot");

    assert_eq!(
        server.targets(),
        [
            "/api/session/active".to_owned(),
            "/api/session?limit=100&order=desc&archived=false&parentID=null".to_owned(),
            format!("/api/permission/request?{DIRECTORY_QUERY}"),
            format!("/api/form?{DIRECTORY_QUERY}"),
        ]
    );
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.authorization.as_deref() == Some(AUTHORIZATION))
    );
}

#[test]
fn a_subagent_of_a_session_beyond_the_recent_page_counts_for_that_session() {
    let server = FakeServer::serving(vec![
        ok("/api/session/active", fixture("subagent-active.json")),
        ok("/api/session", r#"{"data":[],"cursor":{}}"#),
        ok("/api/session/ses_child", fixture("subagent-child.json")),
        ok("/api/session/ses_parent", fixture("subagent-parent.json")),
        ok(
            "/api/permission/request",
            fixture("subagent-permissions.json"),
        ),
        ok("/api/form", fixture("subagent-forms.json")),
    ]);

    let snapshot = snapshot_of(&server.url)
        .expect("snapshot")
        .expect("running server");

    let ids: Vec<&str> = snapshot
        .sessions
        .iter()
        .map(|session| session.id.as_str())
        .collect();
    assert_eq!(ids, ["ses_parent"]);
    assert!(snapshot.active_session_ids.contains("ses_parent"));
    assert_eq!(snapshot.active_session_ids.len(), 1);
    assert_eq!(snapshot.permissions[0].session_id, "ses_parent");
    assert_eq!(
        snapshot.form_session_ids,
        ["ses_parent".to_owned()].into_iter().collect()
    );
    let pending_queries: Vec<String> = server.targets().split_off(4);
    assert_eq!(
        pending_queries,
        [
            "/api/permission/request?location%5Bdirectory%5D=%2Fwork%2Fchild",
            "/api/form?location%5Bdirectory%5D=%2Fwork%2Fchild",
        ]
    );
}

#[test]
fn a_session_asked_for_by_id_is_read_unless_it_is_gone_or_a_subagent() {
    let server = FakeServer::serving(vec![
        ok("/api/session/ses_parent", fixture("subagent-parent.json")),
        ok("/api/session/ses_child", fixture("subagent-child.json")),
    ]);
    let registration = registered(&server.url);
    let ids = ["ses_parent", "ses_child", "ses_gone"].map(str::to_owned);

    let sessions = HttpServer::with_registration(registration.path.clone(), |_| Ok(true))
        .sessions_named(&ids)
        .expect("sessions");

    let found: Vec<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
    assert_eq!(found, ["ses_parent"]);
}

#[test]
fn an_active_session_deleted_meanwhile_is_left_out() {
    let server = FakeServer::serving(vec![
        ok("/api/session/active", fixture("subagent-active.json")),
        ok("/api/session", r#"{"data":[],"cursor":{}}"#),
    ]);

    let snapshot = snapshot_of(&server.url)
        .expect("snapshot")
        .expect("running server");

    assert_eq!(
        snapshot,
        Snapshot {
            version: Some("2.5.1".into()),
            ..Snapshot::default()
        }
    );
}

#[test]
fn no_registration_means_no_server() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let mut server =
        HttpServer::with_registration(directory.path().join("service.json"), |_| Ok(true));

    assert_eq!(server.snapshot().expect("snapshot"), None);
}

#[test]
fn a_registration_left_by_a_dead_process_means_no_server() {
    let server = FakeServer::serving(recorded("permission"));
    let registration = registered(&server.url);
    let mut client = HttpServer::with_registration(registration.path.clone(), |_| Ok(false));

    assert_eq!(client.snapshot().expect("snapshot"), None);
    assert!(server.requests().is_empty());
}

#[test]
fn nothing_listening_at_the_registered_address_means_no_server() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    drop(listener);

    assert_eq!(snapshot_of(&url).expect("snapshot"), None);
}

#[test]
fn an_address_off_this_machine_is_refused() {
    let error = snapshot_of("http://192.0.2.1:49374").expect_err("refusal");

    assert!(format!("{error:#}").contains("loopback"), "{error:#}");
}

#[test]
fn a_rejected_password_is_an_error_that_does_not_repeat_it() {
    let error = error_from(vec![Reply {
        path: "/api/session/active",
        status: "401 Unauthorized",
        body: PASSWORD.into(),
    }]);

    assert!(error.contains("401"), "{error}");
    assert!(!error.contains(PASSWORD), "{error}");
    assert!(!error.contains(AUTHORIZATION), "{error}");
}

#[test]
fn a_redirect_is_an_error_and_is_not_followed() {
    let error = error_from(vec![Reply {
        path: "/api/session/active",
        status: "302 Found",
        body: String::new(),
    }]);

    assert!(error.contains("302"), "{error}");
}

#[test]
fn an_unexpected_shape_is_an_error_that_does_not_quote_the_body() {
    let error = error_from(vec![ok(
        "/api/session/active",
        r#"{"data":"private text"}"#,
    )]);

    assert!(error.contains("unexpected response"), "{error}");
    assert!(!error.contains("private text"), "{error}");
}

#[test]
fn a_missing_route_is_an_error() {
    let error = error_from(Vec::new());

    assert!(error.contains("/api/session/active"), "{error}");
}

#[test]
fn a_server_that_never_answers_times_out_with_an_error() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let url = format!("http://{}", listener.local_addr().expect("address"));

    let error = snapshot_of(&url).expect_err("timeout");

    assert!(format!("{error:#}").contains("timeout"), "{error:#}");
}
