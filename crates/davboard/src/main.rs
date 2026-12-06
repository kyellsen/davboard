//! The entry point: read the environment, then open the board in the browser
//! or run one command on the list.

use std::{
    env,
    io::{self, Write},
    net::Ipv4Addr,
    process::ExitCode,
    sync::Arc,
    time::Duration,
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
const PAGE_MARK: &str = "name=\"davboard-token\"";

/// Whether a board answers at `url`. A program that holds the port and says
/// nothing must not hold up the start, so the wait is short.
async fn board_answers(url: &str) -> bool {
    let Ok(http) = net::client() else {
        return false;
    };
    let Ok(request) = http::Request::get(url).body(String::new()) else {
        return false;
    };
    match tokio::time::timeout(Duration::from_secs(2), net::send(&http, request)).await {
        Ok(Ok(reply)) => String::from_utf8_lossy(&reply.body).contains(PAGE_MARK),
        _ => false,
    }
}

/// The port is taken. By a board, a second start means "show me the board":
/// it opens the one that runs and is done. Anything else on the port is an
/// error, and so is a board when no browser may be opened.
async fn port_taken(config: &Config, error: &io::Error) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{}/", config.port);
    if error.kind() != io::ErrorKind::AddrInUse || !board_answers(&url).await {
        return Err(format!(
            "cannot listen on 127.0.0.1:{} ({error}): another program holds the port — \
             DAVBOARD_PORT picks another port",
            config.port
        ));
    }
    if !config.open_browser {
        return Err(format!("davboard already runs on {url}"));
    }
    open::that_detached(&url).map_err(|e| {
        format!("davboard already runs on {url}, but no browser could be opened ({e})")
    })?;
    println!("davboard already runs on {url} — opened it in the browser");
    Ok(())
}

async fn serve(config: Config) -> Result<(), String> {
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).await {
        Ok(listener) => listener,
        Err(error) => return port_taken(&config, &error).await,
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let open_browser = config.open_browser;
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let app = App::new(Arc::new(Session::new(config)), token, port)?;
    let url = format!("http://127.0.0.1:{port}/");
    println!("davboard on {url} — Ctrl+C stops it");
    if open_browser && open::that_detached(&url).is_err() {
        eprintln!("could not open a browser — open {url} yourself");
    }
    axum::serve(listener, server::router(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| e.to_string())
}
