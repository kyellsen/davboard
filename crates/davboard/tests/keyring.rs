//! The system keyring, for real: run by hand on a desktop session with
//! `cargo test --test keyring -- --ignored --nocapture`.
//!
//! It stores, reads and deletes one throwaway entry. Ignored by default: the
//! gate runs where no keyring answers, and a test must not write into a
//! person's keyring unasked.

use davboard::secrets::Secrets;

const NAME: &str = "selftest@davboard.invalid";

#[test]
#[ignore = "writes a throwaway entry into this user's keyring"]
fn a_password_survives_in_the_keyring_and_is_deleted_again() {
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

#[test]
#[ignore = "run with DBUS_SESSION_BUS_ADDRESS pointing nowhere"]
fn without_a_session_bus_the_keyring_says_so() {
    let secrets = Secrets::new(true);
    println!("persistent: {}", secrets.persistent());
    println!("get: {:?}", secrets.get(NAME));
    assert!(!secrets.persistent());
    assert!(secrets.get(NAME).is_err());
}
