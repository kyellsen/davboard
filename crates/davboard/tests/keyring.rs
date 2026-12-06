//! The system keyring, for real: one throwaway entry is stored, read back by
//! a second instance and deleted. `just test-keyring` runs it, and with it the
//! integration tier, against a keyring made for the run (local.just):
//! `keyring-sandbox` where the machine has it — a private session bus with a
//! fresh KWallet on it — or a gnome-keyring on a private bus with a data
//! directory of its own, which is what the CI runner gets.
//!
//! Ignored by default, so a plain `cargo test` leaves it out, and it refuses
//! to run against anything else: a test must not write into a person's
//! keyring. `DAVBOARD_TEST_KEYRING=throwaway` vouches for a keyring this file
//! cannot recognise — a virtual machine's, or one's own on macOS or Windows,
//! knowingly.
//!
//! The second test runs every time: it reaches no keyring at all.

use std::process::Command;

use davboard::{
    account::{self, Account},
    secrets::Secrets,
};
use serde_json::Value;

const NAME: &str = "selftest@davboard.invalid";

/// Whether the keyring in reach was made to be thrown away: the session bus
/// is the one `keyring-sandbox` started, or the caller vouches for it.
fn throwaway_keyring() -> bool {
    if std::env::var("DAVBOARD_TEST_KEYRING").is_ok_and(|vouched| vouched == "throwaway") {
        return true;
    }
    let (Ok(bus), Ok(sandbox)) = (
        std::env::var("DBUS_SESSION_BUS_ADDRESS"),
        std::env::var("KEYRING_SANDBOX"),
    ) else {
        return false;
    };
    bus.starts_with(&format!("unix:path={sandbox}/run/bus"))
}

#[test]
#[ignore = "needs a keyring made for the run: just test-keyring"]
fn a_password_survives_in_the_keyring_and_is_deleted_again() {
    assert!(
        throwaway_keyring(),
        "refused: this would write into the keyring of this session — run `just test-keyring`"
    );
    let secrets = Secrets::new(true);
    assert!(secrets.persistent(), "no keyring answered");
    assert_eq!(secrets.get(NAME), Ok(None));

    assert!(
        secrets.set(NAME, "throwaway"),
        "the keyring refused the entry"
    );
    // A second instance has no memory of the first: this read is the keyring's.
    assert_eq!(Secrets::new(true).get(NAME), Ok(Some("throwaway".into())));

    secrets.delete(NAME);
    assert_eq!(Secrets::new(true).get(NAME), Ok(None));
}

/// The keyring path, automatically: the binary with the keyring on and a
/// session bus that does not exist, so no keyring — nobody's own included —
/// can be reached. A signed-in account then says so with the keyring's exit
/// code instead of asking for a password or falling back to a file.
#[test]
fn without_a_session_bus_the_keyring_says_so() {
    let dir = std::env::temp_dir().join(format!("davboard-nobus-{}", uuid::Uuid::new_v4()));
    let config = dir.join("config");
    let signed_in = Account {
        server: "http://127.0.0.1:9/".into(),
        user: "kim".into(),
        list: "/kim/tasks/".into(),
        ..Account::default()
    };
    account::save(&config, &signed_in).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_davboard"))
            .args(args)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("DAVBOARD_CONFIG_DIR", &config)
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", dir.join("no-bus").display()),
            )
            .output()
            .unwrap()
    };

    let status = run(&["status"]);
    let status: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["stage"], "keyring", "{status}");
    assert_eq!(status["keyring"], false);

    let cards = run(&["cards"]);
    assert_eq!(cards.status.code(), Some(4));
    let failure: Value = serde_json::from_slice(&cards.stderr).unwrap();
    assert_eq!(failure["error"], "keyring", "{failure}");

    let files: Vec<_> = std::fs::read_dir(&config)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(files, [account::FILE], "nothing but the account is written");
    std::fs::remove_dir_all(dir).ok();
}
