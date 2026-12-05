//! The entry point: read the configuration, then serve the board or list the
//! account's task lists.

use std::{env, net::Ipv4Addr, process::ExitCode};

use davboard::{
    board::Board,
    config::{self, Config},
    dav::Dav,
    server::{self, App},
};
use tokio::net::TcpListener;
use uuid::Uuid;

const USAGE: &str = "\
davboard — a kanban board on one CalDAV task list

  davboard          serve the board on 127.0.0.1 and open it in the browser
  davboard lists    print the account's task lists, to choose DAVBOARD_LIST from

Configuration comes from the environment (the repository's .env, loaded by
just): DAVBOARD_URL, DAVBOARD_USER, DAVBOARD_LIST, DAVBOARD_SETTINGS_DIR,
DAVBOARD_PORT. The app password comes from `just login`.";

#[derive(Clone, Copy)]
enum Command {
    Serve,
    Lists,
}

#[tokio::main]
async fn main() -> ExitCode {
    let command = match env::args().nth(1).as_deref() {
        None => Command::Serve,
        Some("lists") => Command::Lists,
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("❌ unknown command: {other}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let config = match config::load(|name| env::var(name).ok(), config::ram_secret) {
        Ok(config) => config,
        Err(message) => {
            eprintln!("❌ {message}");
            return ExitCode::from(2);
        }
    };
    let done = match command {
        Command::Serve => serve(config).await,
        Command::Lists => lists(config).await,
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("❌ {message}");
            ExitCode::FAILURE
        }
    }
}

async fn lists(config: Config) -> Result<(), String> {
    let dav =
        Dav::new(&config.url, &config.user, &config.password, "").map_err(|e| e.to_string())?;
    let lists = dav.task_lists().await.map_err(|e| e.to_string())?;
    if lists.is_empty() {
        return Err("the account has no calendar that takes tasks".into());
    }
    println!(
        "Task lists of {} — put one path into .env as DAVBOARD_LIST:\n",
        config.user
    );
    for list in lists {
        println!("  {:<28} {}", list.name, list.href);
    }
    Ok(())
}

async fn serve(config: Config) -> Result<(), String> {
    if config.list.is_empty() {
        return Err(
            "DAVBOARD_LIST is not set — `just lists` prints the paths to choose from".into(),
        );
    }
    let dav = Dav::new(&config.url, &config.user, &config.password, &config.list)
        .map_err(|e| e.to_string())?;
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
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let app = App::new(Board::new(dav, &config.settings_dir), token, port);
    let url = format!("http://127.0.0.1:{port}/");
    println!("davboard on {url} — Ctrl+C stops it");
    if config.open_browser && open::that_detached(&url).is_err() {
        eprintln!("could not open a browser — open {url} yourself");
    }
    axum::serve(listener, server::router(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| e.to_string())
}
