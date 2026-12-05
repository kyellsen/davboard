//! The entry point: read the environment, then open the board in the browser
//! or run one command on the list.

use std::{
    env,
    io::{self, Write},
    net::Ipv4Addr,
    process::ExitCode,
    sync::Arc,
};

use clap::Parser;
use davboard::{
    cli::{self, Cli, Command},
    config::{self, Config},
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

async fn serve(config: Config) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, config.port))
        .await
        .map_err(|e| {
            format!(
                "cannot listen on 127.0.0.1:{} ({e}) — is the board already running? \
                 DAVBOARD_PORT picks another port",
                config.port
            )
        })?;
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
