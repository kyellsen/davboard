//! The local web server: the embedded frontend and the JSON API behind it.
//!
//! It listens on 127.0.0.1 only, and a browser tab on any other site must not
//! be able to use it. Three checks stand in the way:
//!
//! - `Host` must name this server, which stops DNS rebinding — another
//!   site's name pointed at 127.0.0.1.
//! - `Origin`, where the browser sends one, must be this server.
//! - Every `/api` request carries the token of this start in a header. The
//!   token is written into the page when it is served, so only a page loaded
//!   from this server has it, and a custom header cannot cross origins
//!   without a preflight this server never answers.
//!
//! Reads are guarded like writes: a task list is private too.
//!
//! The page also carries the build of the binary that serves it, and
//! `POST /api/quit` ends the server: together they let a start of another
//! build replace this one (`main.rs`). A program on this machine that can read
//! the page can stop the board; a website cannot, for the reasons above.

use std::{
    sync::{Arc, Mutex as Lock},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{MappedMutexGuard, Mutex, MutexGuard, Notify};

use crate::{
    board::{Board, BoardError, NewCard, View},
    event::NewEvent,
    login::{self, Flow},
    net,
    session::{OpenError, Session, blocking},
    setup,
    stage::Rule,
    task::Changes,
};

/// The header that carries the token of this start.
pub const TOKEN_HEADER: &str = "x-davboard-token";

/// What the page's token placeholder looks like before it is served.
const TOKEN_PLACEHOLDER: &str = "__DAVBOARD_TOKEN__";

/// What the page's build placeholder looks like before it is served.
const BUILD_PLACEHOLDER: &str = "__DAVBOARD_BUILD__";

/// How long a Nextcloud login may take; the server forgets it after that.
const LOGIN_WINDOW: Duration = Duration::from_mins(20);
const LOGIN_POLL: Duration = Duration::from_secs(2);

#[derive(RustEmbed)]
#[folder = "../../web/dist/"]
struct Assets;

/// A Nextcloud login that waits for the user, or how the last one ended.
#[derive(Default, Clone, Serialize)]
struct Pending {
    waiting: bool,
    problem: Option<String>,
    /// Counts logins, so a watcher that was overtaken knows to stop.
    #[serde(skip)]
    number: u64,
}

pub struct App {
    session: Arc<Session>,
    token: String,
    /// The build of the binary that serves, as the page carries it; empty
    /// when it could not be read.
    build: String,
    port: u16,
    /// Rung by `POST /api/quit`; the server stops once what runs is done.
    quit: Notify,
    http: net::Client,
    /// The board on the chosen list; built on first use, dropped when the
    /// account or the list changes.
    board: Mutex<Option<Board>>,
    pending: Lock<Pending>,
    /// How long a Nextcloud login may take, and how often it is asked after.
    login_timing: (Duration, Duration),
}

impl App {
    /// The app of one start: its token, the build that serves, its port.
    pub fn new(
        session: Arc<Session>,
        token: String,
        build: String,
        port: u16,
    ) -> Result<Arc<App>, String> {
        App::made(session, token, build, port, (LOGIN_WINDOW, LOGIN_POLL))
    }

    /// An app that gives a Nextcloud login `window` and asks every `poll`:
    /// the tests' way to see a login run out without waiting twenty minutes.
    pub fn with_login_timing(
        session: Arc<Session>,
        token: String,
        port: u16,
        window: Duration,
        poll: Duration,
    ) -> Result<Arc<App>, String> {
        App::made(session, token, String::new(), port, (window, poll))
    }

    fn made(
        session: Arc<Session>,
        token: String,
        build: String,
        port: u16,
        login_timing: (Duration, Duration),
    ) -> Result<Arc<App>, String> {
        Ok(Arc::new(App {
            session,
            token,
            build,
            port,
            quit: Notify::new(),
            http: net::client()?,
            board: Mutex::new(None),
            pending: Lock::new(Pending::default()),
            login_timing,
        }))
    }

    /// Returns once `POST /api/quit` was asked, at once if it was already.
    pub async fn quit_asked(&self) {
        self.quit.notified().await;
    }

    /// The two names a browser on this machine may call the server by.
    fn hosts(&self) -> [String; 2] {
        [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ]
    }

    /// The board, opened on first use. One that is open is told again what
    /// the account may do on its list: the overview of the lists may have
    /// heard since that it changed (`setup::lists`).
    async fn board(&self) -> Result<MappedMutexGuard<'_, Board>, Failure> {
        let mut board = self.board.lock().await;
        if let Some(open) = board.as_mut() {
            let account = self.session.account()?;
            open.set_read_only(account.is_some_and(|account| account.read_only));
        } else {
            let session = self.session.clone();
            *board = Some(blocking(move || session.board()).await?);
        }
        Ok(MutexGuard::map(board, |board| {
            board.as_mut().expect("opened above")
        }))
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.pending.lock().expect("no panic while held")
    }
}

pub fn router(app: Arc<App>) -> Router {
    let api = Router::new()
        .route("/state", get(state))
        .route("/login/nextcloud", post(login_nextcloud))
        .route("/login/password", post(login_password))
        .route("/login/cancel", post(login_cancel))
        .route("/logout", post(logout))
        .route("/lists", get(lists))
        .route("/lists/color", put(colour_list))
        .route("/list", put(choose_list))
        .route("/board", get(load))
        .route("/tasks", post(create).patch(edit).delete(delete))
        .route("/tasks/move", post(move_card))
        .route("/columns", put(set_columns))
        .route("/columns/rename", post(rename_column))
        .route("/stage-rule", put(set_stage_rule))
        .route("/contacts/search", post(search_contacts))
        .route("/calendars", get(calendars))
        .route("/calendar", put(set_calendar))
        .route("/events", post(schedule).delete(unschedule))
        .route("/quit", post(quit))
        .layer(middleware::from_fn_with_state(app.clone(), guard_api));
    Router::new()
        .nest("/api", api)
        .fallback(asset)
        .layer(middleware::from_fn_with_state(app.clone(), guard_host))
        .with_state(app)
}

fn header_is(headers: &HeaderMap, name: header::HeaderName, allowed: &[String]) -> bool {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| allowed.iter().any(|a| a == value))
}

async fn guard_host(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    if !header_is(request.headers(), header::HOST, &app.hosts()) {
        return refuse("this server answers to 127.0.0.1 only");
    }
    next.run(request).await
}

async fn guard_api(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let origins = app.hosts().map(|host| format!("http://{host}"));
    if headers.contains_key(header::ORIGIN) && !header_is(headers, header::ORIGIN, &origins) {
        return refuse("requests from another site are refused");
    }
    let token = headers
        .get(TOKEN_HEADER)
        .and_then(|value| value.to_str().ok());
    if token != Some(app.token.as_str()) {
        return refuse("the board was restarted — reload the page");
    }
    next.run(request).await
}

fn refuse(message: &str) -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({"error": "forbidden", "message": message})),
    )
        .into_response()
}

/// What a request can fail with, and how the page hears of it: `setup` sends
/// it back to the sign-in, `conflict` makes it reload, the rest is shown.
enum Failure {
    Board(BoardError),
    Open(OpenError),
    Invalid(String),
}

impl From<BoardError> for Failure {
    fn from(error: BoardError) -> Self {
        Failure::Board(error)
    }
}

impl From<OpenError> for Failure {
    fn from(error: OpenError) -> Self {
        Failure::Open(error)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, kind, message) = match self {
            Failure::Board(BoardError::Conflict) => (
                StatusCode::CONFLICT,
                "conflict",
                BoardError::Conflict.to_string(),
            ),
            Failure::Board(BoardError::Invalid(message)) | Failure::Invalid(message) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "invalid", message)
            }
            // A rule of its own kind: the page has the sentence in both languages.
            Failure::Board(
                error @ (BoardError::Repeating | BoardError::ChangedDates | BoardError::ReadOnly),
            ) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                error.kind(),
                error.to_string(),
            ),
            Failure::Board(error @ BoardError::Denied) => {
                (StatusCode::BAD_GATEWAY, error.kind(), error.to_string())
            }
            Failure::Board(BoardError::Server(message))
            | Failure::Open(OpenError::Other(message)) => {
                (StatusCode::BAD_GATEWAY, "server", message)
            }
            Failure::Open(error @ (OpenError::NotSignedIn | OpenError::NoList)) => {
                (StatusCode::CONFLICT, "setup", error.to_string())
            }
            Failure::Open(OpenError::Keyring(message)) => {
                (StatusCode::SERVICE_UNAVAILABLE, "keyring", message)
            }
        };
        (status, Json(json!({"error": kind, "message": message}))).into_response()
    }
}

type Answer = Result<Json<View>, Failure>;
type Told = Result<Json<Value>, Failure>;

/// The card a request is about, by address and by the version the page saw.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    href: String,
    etag: String,
    #[serde(default)]
    changes: Changes,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    href: String,
    etag: String,
    column: Option<String>,
    before: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    href: String,
    etag: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Columns {
    columns: Vec<String>,
}

/// Where the list reads a task's stage from: `title` or `tags`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StageRule {
    rule: Rule,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    from: String,
    to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    text: String,
}

/// The calendar a list's appointments go to, by its path; `null` for none.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Calendar {
    href: Option<String>,
}

/// An appointment to make for the card at `href`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    href: String,
    event: NewEvent,
}

// ── Before the board: sign in, choose the list ─────────────────────────

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nextcloud {
    server: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    server: String,
    user: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chosen {
    href: String,
}

/// The colour to give the task list at `href`, `#rrggbb`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Colour {
    href: String,
    color: String,
}

/// Where the session stands, and whether a Nextcloud login is waiting.
async fn state(State(app): State<Arc<App>>) -> Json<Value> {
    Json(told(&app).await)
}

async fn told(app: &Arc<App>) -> Value {
    let session = app.session.clone();
    let status = blocking(move || session.status()).await;
    let pending = app.pending().clone();
    let mut value = json!(status);
    value["waiting"] = json!(pending.waiting);
    value["login_problem"] = json!(pending.problem);
    value
}

/// Starts a Nextcloud login and answers with the page to sign in on. The
/// server then asks the Nextcloud every two seconds whether it is done.
async fn login_nextcloud(State(app): State<Arc<App>>, Json(body): Json<Nextcloud>) -> Told {
    let server = login::server_address(&body.server).map_err(Failure::Invalid)?;
    let device = login::device_name();
    let flow = login::start(&app.http, &server, &device)
        .await
        .map_err(Failure::Invalid)?;
    let number = {
        let mut pending = app.pending();
        *pending = Pending {
            waiting: true,
            problem: None,
            number: pending.number + 1,
        };
        pending.number
    };
    let login_url = flow.login_url.clone();
    tokio::spawn(watch(app.clone(), flow, device, number));
    Ok(Json(json!({"login_url": login_url})))
}

/// Waits for the user to finish the login in the browser, then stores it.
async fn watch(app: Arc<App>, flow: Flow, device: String, number: u64) {
    let started = Instant::now();
    let (window, every) = app.login_timing;
    let mut failures = 0;
    let problem = loop {
        tokio::time::sleep(every).await;
        if app.pending().number != number {
            return; // cancelled, or a newer login took over
        }
        match login::poll(&app.http, &flow, &device).await {
            Ok(Some(granted)) => {
                break setup::nextcloud(&app.session, granted)
                    .await
                    .err()
                    .map(|e| e.to_string());
            }
            Ok(None) if started.elapsed() > window => {
                break Some("The login was not finished within 20 minutes. Start it again.".into());
            }
            Ok(None) => failures = 0,
            // One lost answer is the network; five in a row is the server.
            Err(_) if failures < 4 => failures += 1,
            Err(message) => break Some(message),
        }
    };
    app.board.lock().await.take();
    let mut pending = app.pending();
    if pending.number == number {
        pending.waiting = false;
        pending.problem = problem;
    }
}

async fn login_cancel(State(app): State<Arc<App>>) -> Json<Value> {
    {
        let mut pending = app.pending();
        *pending = Pending {
            number: pending.number + 1,
            ..Pending::default()
        };
    }
    Json(told(&app).await)
}

async fn login_password(State(app): State<Arc<App>>, Json(body): Json<Credentials>) -> Told {
    setup::password(&app.session, &body.server, &body.user, &body.password)
        .await
        .map_err(|error| match error {
            OpenError::Other(message) => Failure::Invalid(message),
            other => Failure::Open(other),
        })?;
    app.board.lock().await.take();
    Ok(Json(told(&app).await))
}

async fn logout(State(app): State<Arc<App>>) -> Told {
    let left_behind = setup::sign_out(&app.session, &app.http).await?;
    app.board.lock().await.take();
    let mut value = told(&app).await;
    value["left_behind"] = json!(left_behind);
    Ok(Json(value))
}

async fn lists(State(app): State<Arc<App>>) -> Told {
    let (account, lists) = setup::lists(&app.session).await?;
    let lists: Vec<Value> = lists
        .into_iter()
        .map(|list| {
            json!({
                "href": list.href,
                "name": list.name,
                "color": list.color,
                "read_only": list.read_only,
            })
        })
        .collect();
    Ok(Json(json!({"chosen": account.list, "lists": lists})))
}

/// Gives a list a colour, and answers with the overview of the lists as the
/// server holds it afterwards: the colour the page shows is read back.
async fn colour_list(State(app): State<Arc<App>>, Json(body): Json<Colour>) -> Told {
    let (_, found) = setup::lists(&app.session).await?;
    let path = |href: &str| href.trim_end_matches('/').to_owned();
    let list = found
        .iter()
        .find(|list| path(&list.href) == path(&body.href))
        .ok_or_else(|| {
            Failure::Invalid(format!(
                "“{}” is none of the account's task lists",
                body.href
            ))
        })?;
    app.board().await?.set_colour(list, &body.color).await?;
    lists(State(app)).await
}

async fn choose_list(State(app): State<Arc<App>>, Json(body): Json<Chosen>) -> Told {
    setup::choose(&app.session, &body.href).await?;
    app.board.lock().await.take();
    Ok(Json(told(&app).await))
}

// ── The board ───────────────────────────────────────────────────────────

async fn load(State(app): State<Arc<App>>) -> Answer {
    Ok(Json(app.board().await?.load().await?))
}

async fn create(State(app): State<Arc<App>>, Json(new): Json<NewCard>) -> Answer {
    Ok(Json(app.board().await?.create(new).await?))
}

async fn edit(State(app): State<Arc<App>>, Json(edit): Json<Edit>) -> Answer {
    let mut board = app.board().await?;
    Ok(Json(
        board.edit(&edit.href, &edit.etag, &edit.changes).await?,
    ))
}

async fn move_card(State(app): State<Arc<App>>, Json(to): Json<Move>) -> Answer {
    let mut board = app.board().await?;
    let view = board
        .move_card(
            &to.href,
            &to.etag,
            to.column.as_deref(),
            to.before.as_deref(),
        )
        .await?;
    Ok(Json(view))
}

async fn delete(State(app): State<Arc<App>>, Json(card): Json<Delete>) -> Answer {
    let mut board = app.board().await?;
    Ok(Json(board.delete(&card.href, &card.etag).await?))
}

async fn set_columns(State(app): State<Arc<App>>, Json(body): Json<Columns>) -> Answer {
    let mut board = app.board().await?;
    Ok(Json(board.set_columns(&body.columns).await?))
}

async fn set_stage_rule(State(app): State<Arc<App>>, Json(body): Json<StageRule>) -> Answer {
    let mut board = app.board().await?;
    Ok(Json(board.set_stage_rule(body.rule)?))
}

async fn rename_column(State(app): State<Arc<App>>, Json(body): Json<Rename>) -> Answer {
    let mut board = app.board().await?;
    Ok(Json(board.rename_column(&body.from, &body.to).await?))
}

// ── Beside the tasks: contacts and appointments ─────────────────────────

/// The contacts of the account's address books that match what was typed.
async fn search_contacts(State(app): State<Arc<App>>, Json(body): Json<Search>) -> Told {
    let mut board = app.board().await?;
    let found = board.search_contacts(&body.text).await?;
    Ok(Json(json!({"contacts": found})))
}

/// The calendars an appointment can be made in, and the one that is chosen.
async fn calendars(State(app): State<Arc<App>>) -> Told {
    let board = app.board().await?;
    let calendars: Vec<Value> = board
        .calendars()
        .await?
        .into_iter()
        .map(|list| json!({"href": list.href, "name": list.name, "color": list.color}))
        .collect();
    Ok(Json(json!({"calendars": calendars})))
}

async fn set_calendar(State(app): State<Arc<App>>, Json(body): Json<Calendar>) -> Answer {
    let mut board = app.board().await?;
    Ok(Json(board.set_calendar(body.href.as_deref()).await?))
}

async fn schedule(State(app): State<Arc<App>>, Json(body): Json<Schedule>) -> Answer {
    let mut board = app.board().await?;
    Ok(Json(board.schedule(&body.href, &body.event).await?))
}

async fn unschedule(State(app): State<Arc<App>>, Json(event): Json<Delete>) -> Answer {
    let mut board = app.board().await?;
    Ok(Json(board.unschedule(&event.href, &event.etag).await?))
}

/// Asks the server to stop. It answers first; requests under way are finished,
/// and new connections are no longer taken.
async fn quit(State(app): State<Arc<App>>) -> StatusCode {
    // One stored permit: the server's wait sees it even if it began later.
    app.quit.notify_one();
    StatusCode::NO_CONTENT
}

/// Serves the embedded frontend; the page itself gets this start's token and
/// the build that serves it.
async fn asset(State(app): State<Arc<App>>, uri: Uri) -> Response {
    let path = match uri.path().trim_start_matches('/') {
        "" => "index.html",
        path => path,
    };
    let Some(file) = Assets::get(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let mut response = if path == "index.html" {
        String::from_utf8_lossy(&file.data)
            .replace(TOKEN_PLACEHOLDER, &app.token)
            .replace(BUILD_PLACEHOLDER, &app.build)
            .into_response()
    } else {
        file.data.into_owned().into_response()
    };
    let headers = response.headers_mut();
    if let Ok(mime) = HeaderValue::from_str(mime.as_ref()) {
        headers.insert(header::CONTENT_TYPE, mime);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'",
        ),
    );
    response
}
