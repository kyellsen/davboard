//! Starting the board where its port is taken already: by a board of the
//! same build, of another build, of a build from before boards could be asked
//! to stop, or by another program.
//!
//! The binary is run as a process, with a browser that only writes down the
//! address it was asked to open: a `xdg-open` of the test's own, alone on the
//! `PATH`. No desktop is touched. Another build is the test's binary copied
//! into the scratch directory with another modification time.

use std::{
    fs::{File, FileTimes},
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    time::{Duration, Instant, UNIX_EPOCH},
};

/// The binary under test.
const DAVBOARD: &str = env!("CARGO_BIN_EXE_davboard");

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
        self.start(Path::new(DAVBOARD), port)
    }

    /// The start of the binary at `binary`.
    fn start(&self, binary: &Path, port: u16) -> Command {
        let mut command = Command::new(binary);
        command
            .env_clear()
            .env("PATH", self.0.join("bin"))
            .env("DAVBOARD_CONFIG_DIR", &self.0)
            .env("DAVBOARD_NO_KEYRING", "1")
            .env("DAVBOARD_PORT", port.to_string());
        command
    }

    /// Another build of the binary: a copy of it, an hour older.
    fn another_build(&self) -> PathBuf {
        let copy = self.0.join("bin/davboard-other");
        std::fs::copy(DAVBOARD, &copy).unwrap();
        let older =
            std::fs::metadata(DAVBOARD).unwrap().modified().unwrap() - Duration::from_secs(3600);
        File::options()
            .write(true)
            .open(&copy)
            .unwrap()
            .set_times(FileTimes::new().set_modified(older))
            .unwrap();
        copy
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
struct Running {
    child: Child,
    /// What it said up to the line that it listens.
    said: String,
}

impl Running {
    /// Starts a board on `port` without a browser, and waits until it listens.
    fn on(scratch: &Scratch, port: u16) -> Running {
        let mut start = scratch.davboard(port);
        start.env("DAVBOARD_NO_BROWSER", "1");
        Running::of(start, port)
    }

    /// Runs `start` and waits until it says that it listens on `port`.
    fn of(mut start: Command, port: u16) -> Running {
        let mut child = start.stdout(Stdio::piped()).spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut said = String::new();
        let listening = format!("davboard on http://127.0.0.1:{port}/");
        while !said.contains(&listening) {
            assert!(out.read_line(&mut said).unwrap() > 0, "{said}");
        }
        Running { child, said }
    }

    /// How the board ended, waiting a few seconds for it.
    fn ended(&mut self) -> ExitStatus {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < until, "the board still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The build a binary says it is: the length and modification time of its
/// file (`build_identity` in `main.rs`).
fn build_of(binary: &Path) -> String {
    let file = std::fs::metadata(binary).unwrap();
    let modified = file.modified().unwrap().duration_since(UNIX_EPOCH).unwrap();
    format!("{:x}-{:x}", file.len(), modified.as_secs())
}

/// One request to the board on `port`, as a browser on this machine sends
/// it; the whole answer, status line first.
fn request(port: u16, head: &str) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    write!(
        stream,
        "{head}\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// The content of the meta element `name` on the page the board on `port`
/// serves.
fn page_meta(port: u16, name: &str) -> Option<String> {
    let page = request(port, "GET / HTTP/1.1");
    let rest = page.split(&format!("name=\"{name}\" content=\"")).nth(1)?;
    rest.split('"').next().map(str::to_owned)
}

/// A program on a port of its own that serves `page` at `/` and answers
/// everything else with 404 — `/api/quit` included.
fn stand_in(page: &'static str) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut asked = [0; 4096];
            let read = stream.read(&mut asked).unwrap_or(0);
            let (status, body) = if asked[..read].starts_with(b"GET / ") {
                ("200 OK", page)
            } else {
                ("404 Not Found", "")
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    port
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
fn a_start_of_another_build_replaces_the_board_that_runs() {
    let scratch = Scratch::new();
    let other = scratch.another_build();
    let port = free_port();
    let url = format!("http://127.0.0.1:{port}/");
    let mut first = Running::on(&scratch, port);
    assert_eq!(
        page_meta(port, "davboard-build"),
        Some(build_of(Path::new(DAVBOARD)))
    );

    // Told to open no browser, the other build takes the port and opens nothing.
    let mut start = scratch.start(&other, port);
    start.env("DAVBOARD_NO_BROWSER", "1");
    let mut second = Running::of(start, port);
    assert!(second.said.contains("replaced"), "{}", second.said);
    assert!(first.ended().success());
    assert_eq!(page_meta(port, "davboard-build"), Some(build_of(&other)));
    assert_eq!(scratch.opened(0), Vec::<String>::new());

    // And back: the first build replaces the other one, and opens the board once.
    let third = Running::of(scratch.davboard(port), port);
    assert!(third.said.contains("replaced"), "{}", third.said);
    assert!(second.ended().success());
    assert_eq!(
        page_meta(port, "davboard-build"),
        Some(build_of(Path::new(DAVBOARD)))
    );
    assert_eq!(scratch.opened(1), [url]);
}

#[test]
fn a_board_that_cannot_be_asked_to_stop_holds_its_port_and_says_so() {
    let scratch = Scratch::new();
    // A board from before the build was on the page, and a board of another
    // build that does not know the way to ask it to stop.
    let before = stand_in(r#"<meta name="davboard-token" content="t0k3n" />"#);
    let unasked = stand_in(
        r#"<meta name="davboard-token" content="t0k3n" />
           <meta name="davboard-build" content="1-2" />"#,
    );

    for port in [before, unasked] {
        let start = scratch.davboard(port).output().unwrap();
        assert_eq!(start.status.code(), Some(1), "{}", said(&start));
        let stderr = String::from_utf8_lossy(&start.stderr);
        let last = stderr.lines().last().unwrap_or_default();
        assert!(
            last.contains("by hand") && last.contains(&format!("port {port}")),
            "{stderr}"
        );
    }
    assert_eq!(scratch.opened(0), Vec::<String>::new());
}

#[test]
fn a_board_whose_build_is_unknown_is_opened_as_it_is() {
    let scratch = Scratch::new();
    let port = stand_in(
        r#"<meta name="davboard-token" content="t0k3n" />
           <meta name="davboard-build" content="" />"#,
    );
    let url = format!("http://127.0.0.1:{port}/");

    let start = scratch.davboard(port).output().unwrap();
    assert!(start.status.success(), "{}", said(&start));
    assert!(said(&start).contains("already runs"), "{}", said(&start));
    assert_eq!(scratch.opened(1), [url]);
}

#[test]
fn a_quit_without_the_token_is_refused_and_the_board_keeps_running() {
    let scratch = Scratch::new();
    let port = free_port();
    let mut board = Running::on(&scratch, port);

    let refused = request(port, "POST /api/quit HTTP/1.1");
    assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
    let wrong = request(port, "POST /api/quit HTTP/1.1\r\nx-davboard-token: wrong");
    assert!(wrong.starts_with("HTTP/1.1 403"), "{wrong}");

    assert!(board.child.try_wait().unwrap().is_none());
    assert!(page_meta(port, "davboard-token").is_some());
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
