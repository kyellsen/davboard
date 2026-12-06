//! What more than one test file needs: a CalDAV server of its own.

use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
};

/// A Radicale with one empty task list, started for one test by the
/// repository's own harness (`python -m davboard serve`, from the venv
/// `just setup` builds) on a loopback port over a temporary directory. It
/// takes any password. It stops when this is dropped.
pub struct Radicale {
    child: Child,
    stdin: Option<ChildStdin>,
    pub url: String,
    /// The path of its task list.
    pub list: String,
}

impl Radicale {
    pub fn start() -> Radicale {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let python = root.join(".venv/bin/python");
        assert!(python.exists(), "no .venv — run `just setup` first");
        let mut child = Command::new(python)
            .args(["-m", "davboard", "serve"])
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the test server starts");
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        let mut words = ready.split_whitespace();
        assert_eq!(
            words.next(),
            Some("READY"),
            "the test server said: {ready:?}"
        );
        Radicale {
            url: words.next().unwrap().to_owned(),
            list: words.next().unwrap().to_owned(),
            stdin: child.stdin.take(),
            child,
        }
    }
}

impl Drop for Radicale {
    fn drop(&mut self) {
        // The harness stops Radicale and removes its directory when its
        // standard input closes.
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}
