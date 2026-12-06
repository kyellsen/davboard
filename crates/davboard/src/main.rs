//! The entry point: read the environment, then open the board in the browser
//! or run one command on the list.

use std::{
    env,
    io::{self, Write},
    net::Ipv4Addr,
    process::ExitCode,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use clap::Parser;
use davboard::{
    cli::{self, Cli, Command},
    config::{self, Config},
    net,
    server::{self, App},
    session::Session,
};
use serde_json::json;
use tokio::net::TcpListener;
use uuid::Uuid;

fn main() -> ExitCode {
    let command = Cli::parse().command.unwrap_or(Command::Serve);
    let config = match config::load(|name| env::var(name).ok(), dirs::config_dir()) {
        Ok(config) => config,
        Err(message) => return failed("usage", &message, 2),
    };
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => return failed("server", &error.to_string(), 1),
    };
    if matches!(command, Command::Serve) {
        return match runtime.block_on(serve(config)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("❌ {message}");
                ExitCode::FAILURE
            }
        };
    }
    let session = Arc::new(Session::new(config));
    match runtime.block_on(cli::run(command, &session)) {
        Ok(answer) => {
            // Not `println!`: a reader that stops early (`| head`) closes the
            // pipe, and that is no reason to panic.
            let _ = writeln!(io::stdout(), "{answer:#}");
            ExitCode::SUCCESS
        }
        Err(failure) => failed(failure.kind(), &failure.message(), failure.code()),
    }
}

/// A failure as an agent reads it: JSON on standard error, a code per kind.
fn failed(kind: &str, message: &str, code: u8) -> ExitCode {
    eprintln!("{:#}", json!({"error": kind, "message": message}));
    ExitCode::from(code)
}

/// What the board's page carries and no other local service does
/// (`web/index.html`).
const TOKEN_META: &str = "davboard-token";

/// The build of the binary that serves the page (`web/index.html`).
const BUILD_META: &str = "davboard-build";

/// How long a board asked to stop may take to free its port.
const QUIT_WAIT: Duration = Duration::from_secs(5);

/// The build this binary is: the length and modification time of the file it
/// runs from, read once at the start. A rebuild or an update changes at least
/// one of them. Empty when they cannot be read, and an empty build never makes
/// a start replace a board (`port_taken`).
fn build_identity() -> String {
    let Ok(file) = env::current_exe().and_then(std::fs::metadata) else {
        return String::new();
    };
    let Some(modified) = file
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
    else {
        return String::new();
    };
    format!("{:x}-{:x}", file.len(), modified.as_secs())
}

/// The content of the page's meta element `name`; `None` when it has none.
fn meta(page: &str, name: &str) -> Option<String> {
    let rest = page.split(&format!("name=\"{name}\" content=\"")).nth(1)?;
    rest.split('"').next().map(str::to_owned)
}

/// One request to whatever holds the port; `None` when nothing answers. A
/// program that holds the port and says nothing must not hold up the start,
/// so the wait is short.
async fn ask(request: http::request::Builder) -> Option<net::Reply> {
    let http = net::client().ok()?;
    let request = request.body(String::new()).ok()?;
    match tokio::time::timeout(Duration::from_secs(2), net::send(&http, request)).await {
        Ok(Ok(reply)) => Some(reply),
        _ => None,
    }
}

/// The port is taken. Anything but a board on it is an error. A board of the
/// same build means "show me the board": it is opened, and the start is done
/// (an error when no browser may be opened). A board of another build is
/// asked to stop, and the listener this start then gets is handed back: the
/// board being started wins, whichever of the two is newer.
///
/// What the page says about its build decides:
///
/// - the same build as this one, or an empty one (`build_identity` could not
///   read its file) on either side: the board that runs is shown;
/// - another build: it is asked to stop with `POST /api/quit`;
/// - no build element at all: a board from before there was one, which has no
///   way to be asked either. It holds the port until it is ended by hand.
async fn port_taken(
    config: &Config,
    build: &str,
    error: &io::Error,
) -> Result<Option<TcpListener>, String> {
    let port = config.port;
    let url = format!("http://127.0.0.1:{port}/");
    let page = if error.kind() == io::ErrorKind::AddrInUse {
        ask(http::Request::get(&url)).await
    } else {
        None
    };
    let page = page.map(|reply| String::from_utf8_lossy(&reply.body).into_owned());
    let Some(token) = page.as_deref().and_then(|page| meta(page, TOKEN_META)) else {
        return Err(format!(
            "cannot listen on 127.0.0.1:{port} ({error}): another program holds the port — \
             DAVBOARD_PORT picks another port"
        ));
    };
    let unstoppable = || {
        format!(
            "an older davboard holds port {port} and cannot be asked to stop — \
             end it once by hand, then start davboard again"
        )
    };
    match page.as_deref().and_then(|page| meta(page, BUILD_META)) {
        None if !build.is_empty() => return Err(unstoppable()),
        Some(theirs) if !build.is_empty() && !theirs.is_empty() && theirs != build => {
            let quit =
                http::Request::post(format!("{url}api/quit")).header(server::TOKEN_HEADER, token);
            match ask(quit).await {
                Some(reply) if reply.status == http::StatusCode::NO_CONTENT => {}
                _ => return Err(unstoppable()),
            }
            let until = tokio::time::Instant::now() + QUIT_WAIT;
            loop {
                if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
                    println!("davboard replaced the board of another build on {url}");
                    return Ok(Some(listener));
                }
                if tokio::time::Instant::now() >= until {
                    return Err(format!(
                        "the davboard on port {port} was asked to stop and still holds it — \
                         end it once by hand, then start davboard again"
                    ));
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        _ => {}
    }
    if !config.open_browser {
        return Err(format!("davboard already runs on {url}"));
    }
    open::that_detached(&url).map_err(|e| {
        format!("davboard already runs on {url}, but no browser could be opened ({e})")
    })?;
    println!("davboard already runs on {url} — opened it in the browser");
    Ok(None)
}

async fn serve(config: Config) -> Result<(), String> {
    let build = build_identity();
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).await {
        Ok(listener) => listener,
        Err(error) => match port_taken(&config, &build, &error).await? {
            Some(listener) => listener,
            None => return Ok(()),
        },
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let open_browser = config.open_browser;
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let app = App::new(Arc::new(Session::new(config)), token, build, port)?;
    let url = format!("http://127.0.0.1:{port}/");
    println!("davboard on {url} — Ctrl+C stops it");
    if open_browser && open::that_detached(&url).is_err() {
        eprintln!("could not open a browser — open {url} yourself");
    }
    let stop = app.clone();
    axum::serve(listener, server::router(app))
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                () = stop.quit_asked() => {
                    // Not `println!`: whoever read the first line may be gone.
                    let _ = writeln!(io::stdout(), "davboard on {url} was asked to stop");
                }
            }
        })
        .await
        .map_err(|e| e.to_string())
}
