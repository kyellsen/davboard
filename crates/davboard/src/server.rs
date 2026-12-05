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

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Mutex;

use crate::{
    board::{Board, BoardError, NewCard, View},
    task::Changes,
};

/// The header that carries the token of this start.
pub const TOKEN_HEADER: &str = "x-davboard-token";

/// What the page's token placeholder looks like before it is served.
const TOKEN_PLACEHOLDER: &str = "__DAVBOARD_TOKEN__";

#[derive(RustEmbed)]
#[folder = "../../web/dist/"]
struct Assets;

pub struct App {
    board: Mutex<Board>,
    token: String,
    port: u16,
}

impl App {
    #[must_use]
    pub fn new(board: Board, token: String, port: u16) -> Arc<App> {
        Arc::new(App {
            board: Mutex::new(board),
            token,
            port,
        })
    }

    /// The two names a browser on this machine may call the server by.
    fn hosts(&self) -> [String; 2] {
        [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ]
    }
}

pub fn router(app: Arc<App>) -> Router {
    let api = Router::new()
        .route("/board", get(load))
        .route("/tasks", post(create).patch(edit).delete(delete))
        .route("/tasks/move", post(move_card))
        .route("/columns", put(set_columns))
        .route("/columns/rename", post(rename_column))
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

impl IntoResponse for BoardError {
    fn into_response(self) -> Response {
        let (status, kind) = match self {
            BoardError::Conflict => (StatusCode::CONFLICT, "conflict"),
            BoardError::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
            BoardError::Server(_) => (StatusCode::BAD_GATEWAY, "server"),
        };
        (
            status,
            Json(json!({"error": kind, "message": self.to_string()})),
        )
            .into_response()
    }
}

type Answer = Result<Json<View>, BoardError>;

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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    from: String,
    to: String,
}

async fn load(State(app): State<Arc<App>>) -> Answer {
    Ok(Json(app.board.lock().await.load().await?))
}

async fn create(State(app): State<Arc<App>>, Json(new): Json<NewCard>) -> Answer {
    Ok(Json(app.board.lock().await.create(new).await?))
}

async fn edit(State(app): State<Arc<App>>, Json(edit): Json<Edit>) -> Answer {
    let mut board = app.board.lock().await;
    Ok(Json(
        board.edit(&edit.href, &edit.etag, &edit.changes).await?,
    ))
}

async fn move_card(State(app): State<Arc<App>>, Json(to): Json<Move>) -> Answer {
    let mut board = app.board.lock().await;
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
    Ok(Json(
        app.board
            .lock()
            .await
            .delete(&card.href, &card.etag)
            .await?,
    ))
}

async fn set_columns(State(app): State<Arc<App>>, Json(body): Json<Columns>) -> Answer {
    Ok(Json(
        app.board.lock().await.set_columns(&body.columns).await?,
    ))
}

async fn rename_column(State(app): State<Arc<App>>, Json(body): Json<Rename>) -> Answer {
    Ok(Json(
        app.board
            .lock()
            .await
            .rename_column(&body.from, &body.to)
            .await?,
    ))
}

/// Serves the embedded frontend; the page itself gets this start's token.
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
