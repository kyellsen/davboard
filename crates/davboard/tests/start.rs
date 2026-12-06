//! Starting the board where its port is taken already.
//!
//! The binary is run as a process, with a browser that only writes down the
//! address it was asked to open: a `xdg-open` of the test's own, alone on the
//! `PATH`. No desktop is touched.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

/// A directory of the test's own, gone when this is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        let dir = std::env::temp_dir().join(format!("davboard-start-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let browser = dir.join("bin/xdg-open");
        let script = format!(
            "#!/bin/sh\necho \"$1\" >> '{}'\n",
            dir.join("opened").display()
        );
        std::fs::write(&browser, script).unwrap();
        std::fs::set_permissions(&browser, std::fs::Permissions::from_mode(0o755)).unwrap();
        Scratch(dir)
    }

    /// The binary's start, with this directory's browser and no keyring.
    fn davboard(&self, port: u16) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_davboard"));
        command
            .env_clear()
            .env("PATH", self.0.join("bin"))
            .env("DAVBOARD_CONFIG_DIR", &self.0)
            .env("DAVBOARD_NO_KEYRING", "1")
            .env("DAVBOARD_PORT", port.to_string());
        command
    }

    /// What the browser was asked to open, waiting for `count` addresses:
    /// it is started detached, so the binary may be gone before it ran.
    fn opened(&self, count: usize) -> Vec<String> {
        let lines = |path: &Path| -> Vec<String> {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            text.lines().map(str::to_owned).collect()
        };
        let until = Instant::now() + Duration::from_secs(5);
        while lines(&self.0.join("opened")).len() < count && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        lines(&self.0.join("opened"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A board that runs until this is dropped.
struct Running(Child);

impl Running {
    /// Starts a board on `port` without a browser, and waits until it listens.
    fn on(scratch: &Scratch, port: u16) -> Running {
        let mut child = scratch
            .davboard(port)
            .env("DAVBOARD_NO_BROWSER", "1")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut first = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        assert!(first.contains(&format!("127.0.0.1:{port}")), "{first}");
        Running(child)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A port nothing listens on.
fn free_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap().port()
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_second_start_opens_the_board_that_runs_already() {
    let scratch = Scratch::new();
    let port = free_port();
    let url = format!("http://127.0.0.1:{port}/");
    let _board = Running::on(&scratch, port);

    let second = scratch.davboard(port).output().unwrap();
    assert!(second.status.success(), "{}", said(&second));
    assert!(said(&second).contains(&url), "{}", said(&second));
    assert_eq!(scratch.opened(1), std::slice::from_ref(&url));

    // Told to open no browser, a second start has nothing to do, and says so.
    let quiet = scratch
        .davboard(port)
        .env("DAVBOARD_NO_BROWSER", "1")
        .output()
        .unwrap();
    assert_eq!(quiet.status.code(), Some(1), "{}", said(&quiet));
    assert!(said(&quiet).contains("already runs"), "{}", said(&quiet));
    assert_eq!(scratch.opened(1), [url]);
}

#[test]
fn a_port_held_by_another_program_is_an_error_and_opens_nothing() {
    let scratch = Scratch::new();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    // Some other local service: it answers, but not with the board's page.
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let _ = stream.read(&mut [0; 1024]);
            let page = "<html><title>something else</title></html>";
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{page}",
                page.len()
            );
        }
    });

    let start = scratch.davboard(port).output().unwrap();
    assert_eq!(start.status.code(), Some(1), "{}", said(&start));
    assert!(
        said(&start).contains("another program") && said(&start).contains("DAVBOARD_PORT"),
        "{}",
        said(&start)
    );
    assert_eq!(scratch.opened(0), Vec::<String>::new());
}
