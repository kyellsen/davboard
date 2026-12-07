//! Signing in and out against a stand-in for a Nextcloud: the three
//! addresses of Login Flow v2 and the one that revokes an app password,
//! served on a loopback port.
//!
//! What it proves: the board sends the device's name, gets the app password
//! only after the user finished, keeps it out of `account.json`, refuses a
//! login page on another server, and revokes the password when signing out.
//! The page's server waits for a login that runs out, ends one the server
//! keeps failing, drops one that was cancelled, and signs out here when the
//! revocation fails. And the app password, given to the binary as a canary,
//! shows up in no file, log, answer, error message or argument.

mod support;

use std::{
    fmt::Write,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, Method, Request, StatusCode, header},
    routing::{delete, post},
};
use base64::Engine;
use davboard::{
    account,
    config::Config,
    login, net,
    server::{self, App},
    session::{OpenError, Session},
    setup,
};
use serde_json::{Value, json};
use support::Radicale;

#[derive(Default)]
struct Seen {
    /// The user agent of the request that started the login.
    device: String,
    polls: u32,
    /// The `Authorization` header of the revocation.
    revoked_with: Option<String>,
}

/// What the stand-in answers to one poll.
#[derive(Clone, Copy)]
enum Poll {
    /// The user has not finished yet.
    Pending,
    /// The server fails.
    Fail,
    Grant,
    /// Granted, by a server that names another address for itself.
    GrantElsewhere,
}

#[derive(Clone)]
struct Cloud {
    origin: String,
    /// Where the login page is; another origin in the test of the refusal.
    login_origin: String,
    seen: Arc<Mutex<Seen>>,
    /// The answers to the polls in turn; the last one stands for every poll
    /// after it.
    plan: Arc<Vec<Poll>>,
    app_password: String,
    /// What the revocation answers.
    revoke_status: StatusCode,
}

async fn start(State(cloud): State<Cloud>, headers: HeaderMap) -> Json<Value> {
    headers[header::USER_AGENT]
        .to_str()
        .unwrap()
        .clone_into(&mut cloud.seen.lock().unwrap().device);
    Json(json!({
        "poll": {"token": "poll-token", "endpoint": format!("{}/index.php/login/v2/poll", cloud.origin)},
        "login": format!("{}/index.php/login/v2/flow/abc", cloud.login_origin),
    }))
}

/// Answers each poll as the plan says.
async fn poll(State(cloud): State<Cloud>, body: String) -> Result<Json<Value>, StatusCode> {
    if body != "token=poll-token" {
        return Err(StatusCode::FORBIDDEN);
    }
    let answer = {
        let mut seen = cloud.seen.lock().unwrap();
        seen.polls += 1;
        cloud.plan[(seen.polls as usize - 1).min(cloud.plan.len() - 1)]
    };
    let server = match answer {
        Poll::Pending => return Err(StatusCode::NOT_FOUND),
        Poll::Fail => return Err(StatusCode::INTERNAL_SERVER_ERROR),
        Poll::Grant => cloud.origin.clone(),
        Poll::GrantElsewhere => "https://elsewhere.example".into(),
    };
    Ok(Json(json!({
        "server": server,
        "loginName": "kim",
        "appPassword": cloud.app_password,
    })))
}

async fn revoke(State(cloud): State<Cloud>, headers: HeaderMap) -> StatusCode {
    if headers.get("OCS-APIRequest").is_none() {
        return StatusCode::PRECONDITION_FAILED;
    }
    cloud.seen.lock().unwrap().revoked_with = headers
        .get(header::AUTHORIZATION)
        .map(|value| value.to_str().unwrap().to_owned());
    cloud.revoke_status
}

/// Starts the stand-in; `foreign_login` puts its login page on another
/// server. The user finishes between the first poll and the second.
async fn cloud(foreign_login: bool) -> Cloud {
    stand_in(
        foreign_login,
        &[Poll::Pending, Poll::Grant],
        "app-pass-123",
        StatusCode::OK,
    )
    .await
}

async fn stand_in(
    foreign_login: bool,
    plan: &[Poll],
    app_password: &str,
    revoke_status: StatusCode,
) -> Cloud {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let cloud = Cloud {
        login_origin: if foreign_login {
            "https://elsewhere.example".into()
        } else {
            origin.clone()
        },
        origin,
        seen: Arc::default(),
        plan: Arc::new(plan.to_vec()),
        app_password: app_password.to_owned(),
        revoke_status,
    };
    let router = Router::new()
        .route("/index.php/login/v2", post(start))
        .route("/index.php/login/v2/poll", post(poll))
        .route("/ocs/v2.php/core/apppassword", delete(revoke))
        .with_state(cloud.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    cloud
}

/// A session of its own: an empty configuration directory, no keyring.
fn session() -> (Arc<Session>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("davboard-login-{}", uuid::Uuid::new_v4()));
    let config = Config {
        config_dir: dir.clone(),
        settings_dir: None,
        port: 0,
        open_browser: false,
        keyring: false,
        fixed: None,
    };
    (Arc::new(Session::new(config)), dir)
}

#[tokio::test]
async fn a_login_hands_over_an_app_password_and_signing_out_revokes_it() {
    let cloud = cloud(false).await;
    let http = net::client().unwrap();
    let (session, dir) = session();
    assert_eq!(session.status().stage, "login");
    assert_eq!(session.credentials(), Err(OpenError::NotSignedIn));

    // Typed the way a person copies it out of the browser's address bar.
    let server = login::server_address(&format!("{}/index.php/apps/tasks/", cloud.origin)).unwrap();
    let flow = login::start(&http, &server, "davboard (testbox)")
        .await
        .unwrap();
    assert_eq!(
        flow.login_url,
        format!("{}/index.php/login/v2/flow/abc", cloud.origin)
    );
    assert_eq!(cloud.seen.lock().unwrap().device, "davboard (testbox)");

    assert_eq!(
        login::poll(&http, &flow, "davboard (testbox)").await,
        Ok(None)
    );
    let granted = login::poll(&http, &flow, "davboard (testbox)")
        .await
        .unwrap()
        .expect("the second poll is answered");
    assert_eq!(granted.user, "kim");

    // No keyring in this session: the password lasts for the run only.
    assert_eq!(setup::nextcloud(&session, granted).await, Ok(false));
    let status = session.status();
    assert_eq!(status.stage, "list");
    assert_eq!(status.server, format!("{}/remote.php/dav", cloud.origin));
    assert!(!status.keyring);
    let (stored, password) = session.credentials().unwrap();
    assert!(stored.nextcloud);
    assert_eq!(password, "app-pass-123");
    let file = std::fs::read_to_string(dir.join(account::FILE)).unwrap();
    assert!(!file.contains("app-pass"), "the password is in {file}");

    assert_eq!(setup::sign_out(&session, &http).await, Ok(None));
    // base64 of "kim:app-pass-123": the app password revokes itself.
    assert_eq!(
        cloud.seen.lock().unwrap().revoked_with.as_deref(),
        Some("Basic a2ltOmFwcC1wYXNzLTEyMw==")
    );
    assert_eq!(session.status().stage, "login");
    assert!(!dir.join(account::FILE).exists());
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn a_login_page_on_another_server_is_refused() {
    let cloud = cloud(true).await;
    let http = net::client().unwrap();
    let server = login::server_address(&cloud.origin).unwrap();

    let refused = login::start(&http, &server, "davboard (testbox)")
        .await
        .unwrap_err();

    assert!(refused.contains("elsewhere.example"), "{refused}");
}

#[tokio::test]
async fn a_server_that_is_no_nextcloud_says_how_to_sign_in_instead() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, Router::new()).await.unwrap() });
    let http = net::client().unwrap();

    let refused = login::start(&http, &login::server_address(&origin).unwrap(), "davboard")
        .await
        .unwrap_err();

    assert!(
        refused.contains("does not answer like a Nextcloud"),
        "{refused}"
    );
}

// ── The page's server waiting for a login ────────────────────────────────

/// The board's own server, on a loopback port, as the page talks to it.
struct Page {
    origin: String,
    token: String,
    http: net::Client,
}

impl Page {
    /// Serves `session` with a login window of `window`, asked every 20 ms.
    async fn serve(session: Arc<Session>, window: Duration, every: Duration) -> Page {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let token = "test-token".to_owned();
        let app = App::with_login_timing(session, token.clone(), port, window, every).unwrap();
        tokio::spawn(async move { axum::serve(listener, server::router(app)).await.unwrap() });
        Page {
            origin: format!("http://127.0.0.1:{port}"),
            token,
            http: net::client().unwrap(),
        }
    }

    /// The page of a running binary, with the token its page carries.
    async fn of(origin: &str) -> Page {
        let http = net::client().unwrap();
        let request = Request::get(format!("{origin}/"))
            .body(String::new())
            .unwrap();
        let page = net::send(&http, request).await.unwrap();
        let html = String::from_utf8(page.body).unwrap();
        let token = html
            .split(r#"name="davboard-token" content=""#)
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the page carries its token")
            .to_owned();
        Page {
            origin: origin.to_owned(),
            token,
            http,
        }
    }

    /// One API call; the answer's status and its body as text.
    async fn call(&self, method: Method, path: &str, body: &Value) -> (StatusCode, String) {
        let request = Request::builder()
            .method(method)
            .uri(format!("{}/api{path}", self.origin))
            .header(server::TOKEN_HEADER, &self.token)
            .header(header::CONTENT_TYPE, "application/json")
            .body(if body.is_null() {
                String::new()
            } else {
                body.to_string()
            })
            .unwrap();
        let reply = net::send(&self.http, request).await.unwrap();
        (reply.status, String::from_utf8(reply.body).unwrap())
    }

    async fn state(&self) -> Value {
        let (_, body) = self.call(Method::GET, "/state", &Value::Null).await;
        serde_json::from_str(&body).unwrap()
    }

    /// The state once no login is waiting any more.
    async fn settled(&self) -> Value {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let state = self.state().await;
            if state["waiting"] == false {
                return state;
            }
            assert!(Instant::now() < deadline, "the login is still waiting");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn log_in(&self, cloud: &Cloud) {
        let (status, body) = self
            .call(
                Method::POST,
                "/login/nextcloud",
                &json!({"server": cloud.origin}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

const QUICK: Duration = Duration::from_millis(20);

#[tokio::test]
async fn a_login_never_finished_runs_out() {
    let cloud = stand_in(false, &[Poll::Pending], "app-pass-123", StatusCode::OK).await;
    let (session, dir) = session();
    let page = Page::serve(session, Duration::from_millis(200), QUICK).await;

    page.log_in(&cloud).await;
    let state = page.settled().await;

    assert!(
        state["login_problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("not finished")),
        "{state}"
    );
    assert_eq!(state["stage"], "login");
    assert!(cloud.seen.lock().unwrap().polls >= 2);
    assert!(!dir.join(account::FILE).exists());
}

#[tokio::test]
async fn four_failed_polls_are_the_network_and_five_are_the_server() {
    let shaky = stand_in(
        false,
        &[Poll::Fail, Poll::Fail, Poll::Fail, Poll::Fail, Poll::Grant],
        "app-pass-123",
        StatusCode::OK,
    )
    .await;
    let (first, _) = session();
    let page = Page::serve(first, Duration::from_secs(60), QUICK).await;
    page.log_in(&shaky).await;
    let state = page.settled().await;
    assert_eq!(state["stage"], "list", "{state}");
    assert_eq!(state["login_problem"], Value::Null);

    let broken = stand_in(false, &[Poll::Fail], "app-pass-123", StatusCode::OK).await;
    let (second, dir) = session();
    let page = Page::serve(second, Duration::from_secs(60), QUICK).await;
    page.log_in(&broken).await;
    let state = page.settled().await;
    assert_eq!(state["stage"], "login");
    assert!(
        state["login_problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("status 500")),
        "{state}"
    );
    assert_eq!(broken.seen.lock().unwrap().polls, 5);
    assert!(!dir.join(account::FILE).exists());
}

#[tokio::test]
async fn a_cancelled_login_asks_no_more_and_stores_nothing() {
    let cloud = stand_in(false, &[Poll::Grant], "app-pass-123", StatusCode::OK).await;
    let (session, dir) = session();
    let page = Page::serve(session, Duration::from_secs(60), Duration::from_millis(150)).await;

    page.log_in(&cloud).await;
    let (status, _) = page.call(Method::POST, "/login/cancel", &Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(600)).await;

    let state = page.state().await;
    assert_eq!(state["waiting"], false);
    assert_eq!(state["stage"], "login");
    assert_eq!(cloud.seen.lock().unwrap().polls, 0);
    assert!(!dir.join(account::FILE).exists());
}

#[tokio::test]
async fn a_poll_answer_naming_another_server_is_refused() {
    let cloud = stand_in(
        false,
        &[Poll::GrantElsewhere],
        "app-pass-123",
        StatusCode::OK,
    )
    .await;
    let (session, dir) = session();
    let page = Page::serve(session, Duration::from_secs(60), QUICK).await;

    page.log_in(&cloud).await;
    let state = page.settled().await;

    assert_eq!(state["stage"], "login");
    assert!(
        state["login_problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("elsewhere.example")),
        "{state}"
    );
    assert!(!dir.join(account::FILE).exists());
}

#[tokio::test]
async fn signing_out_forgets_the_account_here_even_when_the_revocation_fails() {
    let cloud = stand_in(
        false,
        &[Poll::Grant],
        "app-pass-123",
        StatusCode::INTERNAL_SERVER_ERROR,
    )
    .await;
    let (session, dir) = session();
    let page = Page::serve(session, Duration::from_secs(60), QUICK).await;
    page.log_in(&cloud).await;
    assert_eq!(page.settled().await["stage"], "list");

    let (status, body) = page.call(Method::POST, "/logout", &Value::Null).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let answer: Value = serde_json::from_str(&body).unwrap();
    assert!(answer["left_behind"].is_string(), "{answer}");
    assert_eq!(answer["stage"], "login");
    assert!(cloud.seen.lock().unwrap().revoked_with.is_some());
    assert!(!dir.join(account::FILE).exists());
}

// ── The app password as a canary ──────────────────────────────────────────

/// A port nothing listens on.
fn closed_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Every file under `dir`, read as text where it is text.
fn files(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            let bytes = std::fs::read(&path).unwrap();
            found.push((path, String::from_utf8_lossy(&bytes).into_owned()));
        }
    }
    found
}

/// Runs one command of the binary; whether it succeeded, and what it wrote
/// to stdout and stderr.
fn command(env: &[(&str, &str)], args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_davboard"))
        .args(args)
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let text = format!(
        "$ davboard {}\n{}{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), text)
}

fn basic(user: &str, password: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"))
}

/// The page's server as a process of its own, without a keyring: a
/// password lives in its memory only.
struct Binary {
    child: std::process::Child,
    origin: String,
    output: std::thread::JoinHandle<String>,
}

impl Binary {
    fn serve(config: &Path) -> Binary {
        // No `PATH`: a board start that fails without a terminal raises a
        // desktop notification through the `notify-send` on it, and a test
        // raises none on the desktop it runs on.
        let mut child = Command::new(env!("CARGO_BIN_EXE_davboard"))
            .arg("serve")
            .env_clear()
            .env("DAVBOARD_CONFIG_DIR", config)
            .env("DAVBOARD_NO_KEYRING", "1")
            .env("DAVBOARD_NO_BROWSER", "1")
            .env("DAVBOARD_PORT", "0")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut first = String::new();
        stdout.read_line(&mut first).unwrap();
        let origin = first
            .split_whitespace()
            .find(|word| word.starts_with("http://"))
            .expect("the server says where it listens")
            .trim_end_matches('/')
            .to_owned();
        let mut stderr = child.stderr.take().unwrap();
        let output = std::thread::spawn(move || {
            let mut text = first;
            stdout.read_to_string(&mut text).unwrap();
            stderr.read_to_string(&mut text).unwrap();
            text
        });
        Binary {
            child,
            origin,
            output,
        }
    }

    /// Stops it; its arguments and everything it wrote.
    fn stop(mut self) -> String {
        let arguments =
            std::fs::read(format!("/proc/{}/cmdline", self.child.id())).unwrap_or_default();
        self.child.kill().unwrap();
        self.child.wait().unwrap();
        format!(
            "{}\n{}",
            String::from_utf8_lossy(&arguments),
            self.output.join().unwrap()
        )
    }
}

/// Signs in on the page with `canary`, once failing and once for real, uses
/// the board and signs out; then signs in through a Nextcloud login that
/// hands over `granted`, and out again. Every answer, in order.
async fn use_the_page(
    page: &Page,
    radicale: &Radicale,
    cloud: &Cloud,
    canary: &str,
    nowhere: &str,
) -> String {
    let mut seen = String::new();
    let mut call = async |method: Method, path: &str, body: Value| {
        let (status, text) = page.call(method, path, &body).await;
        let _ = writeln!(seen, "{path} {status}\n{text}");
        (status, text)
    };
    let body = json!({"server": nowhere, "user": "demo", "password": canary});
    let (status, _) = call(Method::POST, "/login/password", body).await;
    assert_ne!(status, StatusCode::OK);
    let body = json!({"server": radicale.url, "user": "demo", "password": canary});
    let (status, text) = call(Method::POST, "/login/password", body).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    call(Method::GET, "/lists", Value::Null).await;
    let (status, text) = call(Method::PUT, "/list", json!({"href": radicale.list})).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let (status, text) = call(Method::GET, "/board", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    call(Method::GET, "/state", Value::Null).await;
    call(Method::POST, "/logout", Value::Null).await;

    // The lists fail: the stand-in is no CalDAV server.
    let body = json!({"server": cloud.origin});
    call(Method::POST, "/login/nextcloud", body).await;
    let deadline = Instant::now() + Duration::from_secs(15);
    while page.state().await["waiting"] != false {
        assert!(Instant::now() < deadline, "the login is still waiting");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (_, text) = call(Method::GET, "/state", Value::Null).await;
    assert!(text.contains(r#""stage":"list""#), "{text}");
    call(Method::GET, "/lists", Value::Null).await;
    call(Method::POST, "/logout", Value::Null).await;
    seen
}

/// Every command, with the account given by the environment and `canary`
/// as its password; once more against a server that does not answer.
fn use_the_command_line(radicale: &Radicale, dir: &Path, canary: &str, nowhere: &str) -> String {
    let settings = dir.join("settings");
    let config = dir.join("cli-config");
    let fixed = [
        ("DAVBOARD_URL", radicale.url.as_str()),
        ("DAVBOARD_USER", "demo"),
        ("DAVBOARD_PASS", canary),
        ("DAVBOARD_LIST", radicale.list.as_str()),
        ("DAVBOARD_SETTINGS_DIR", settings.to_str().unwrap()),
        ("DAVBOARD_CONFIG_DIR", config.to_str().unwrap()),
    ];
    let mut seen = String::new();
    let mut run = |env: &[(&str, &str)], args: &[&str], works: bool| {
        let (succeeded, text) = command(env, args);
        assert_eq!(succeeded, works, "{text}");
        seen.push_str(&text);
        text
    };
    run(&fixed, &["status"], true);
    run(&fixed, &["lists"], true);
    run(&fixed, &["columns", "add", "ANGEBOT"], true);
    let added = run(&fixed, &["add", "Probe", "--column", "ANGEBOT"], true);
    let uid = added
        .split(r#""uid": ""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the card has a uid")
        .to_owned();
    run(&fixed, &["cards"], true);
    run(&fixed, &["columns"], true);
    run(
        &fixed,
        &["edit", &uid, "--title", "ANGEBOT Probe zwei"],
        true,
    );
    run(&fixed, &["move", &uid, "--no-column"], true);
    run(&fixed, &["complete", &uid], true);
    run(&fixed, &["reopen", &uid], true);
    run(&fixed, &["delete", &uid], true);
    // Refused for an account from the environment.
    run(&fixed, &["use", "Tasks"], false);
    run(&fixed, &["logout"], false);
    let mut unreachable = fixed;
    unreachable[0].1 = nowhere;
    run(&unreachable, &["cards"], false);
    seen
}

#[tokio::test]
async fn the_app_password_shows_up_in_no_file_log_answer_or_argument() {
    let canary = format!("canary-{}", uuid::Uuid::new_v4().simple());
    let granted = format!("granted-{}", uuid::Uuid::new_v4().simple());
    let radicale = Radicale::start();
    let cloud = stand_in(false, &[Poll::Grant], &granted, StatusCode::OK).await;
    let dir = std::env::temp_dir().join(format!("davboard-canary-{}", uuid::Uuid::new_v4()));
    let nowhere = format!("http://127.0.0.1:{}/", closed_port());

    let binary = Binary::serve(&dir.join("config"));
    let page = Page::of(&binary.origin).await;
    let mut seen = use_the_page(&page, &radicale, &cloud, &canary, &nowhere).await;
    assert_eq!(
        cloud.seen.lock().unwrap().revoked_with,
        Some(format!("Basic {}", basic("kim", &granted))),
        "the granted password was never used, so its absence proves nothing"
    );
    seen.push_str(&binary.stop());
    seen.push_str(&use_the_command_line(&radicale, &dir, &canary, &nowhere));
    for (path, text) in files(&dir) {
        let _ = writeln!(seen, "{}\n{text}", path.display());
    }

    for secret in [
        canary.clone(),
        granted.clone(),
        basic("demo", &canary),
        basic("kim", &granted),
    ] {
        assert!(
            !seen.contains(&secret),
            "the password showed up:\n{}",
            seen.replace(&secret, "<<HERE>>")
        );
    }
    std::fs::remove_dir_all(dir).ok();
}
