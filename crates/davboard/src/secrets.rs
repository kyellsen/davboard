//! The app password: in the system's keyring, or in memory for this run.
//!
//! The keyring is the Secret Service on Linux (KWallet, GNOME Keyring), the
//! Keychain on macOS, the Credential Manager on Windows. Where none can be
//! reached the password is kept for the run only and the caller says so; it
//! is never written to a file.
//!
//! The calls block on the keyring's answer, so async code runs them on a
//! blocking thread.

use std::{collections::HashMap, sync::Mutex};

use keyring::{Entry, Error};

const SERVICE: &str = "davboard";
/// An entry nobody stores, read to see whether the keyring answers.
const PROBE: &str = "probe";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SecretError {
    /// No keyring answers: no desktop session, or it is locked.
    #[error("{0}")]
    Unreachable(String),
}

pub struct Secrets {
    /// False when the environment turned the keyring off (the tests, the demo).
    keyring: bool,
    memory: Mutex<HashMap<String, String>>,
}

impl Secrets {
    #[must_use]
    pub fn new(keyring: bool) -> Secrets {
        Secrets {
            keyring,
            memory: Mutex::new(HashMap::new()),
        }
    }

    /// Whether a password stored now is still there after a restart: asks
    /// the keyring for an entry that does not exist and takes "there is
    /// none" as the proof that it answers.
    #[must_use]
    pub fn persistent(&self) -> bool {
        self.keyring
            && matches!(
                Entry::new(SERVICE, PROBE).and_then(|entry| entry.get_password()),
                Ok(_) | Err(Error::NoEntry)
            )
    }

    /// The password stored under `name`; `None` when there is none.
    pub fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        if let Some(password) = self.remembered(name) {
            return Ok(Some(password));
        }
        if !self.keyring {
            return Ok(None);
        }
        match Entry::new(SERVICE, name).and_then(|entry| entry.get_password()) {
            Ok(password) => Ok(Some(password)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(unreachable_keyring(&error)),
        }
    }

    /// Stores the password; true when it went into the keyring, false when it
    /// is kept for this run only.
    pub fn set(&self, name: &str, password: &str) -> bool {
        let stored = self.keyring
            && Entry::new(SERVICE, name)
                .and_then(|entry| entry.set_password(password))
                .is_ok();
        let mut memory = self.memory.lock().expect("no panic while held");
        if stored {
            memory.remove(name);
        } else {
            memory.insert(name.to_owned(), password.to_owned());
        }
        stored
    }

    /// Forgets the password, in memory and in the keyring.
    pub fn delete(&self, name: &str) {
        self.memory
            .lock()
            .expect("no panic while held")
            .remove(name);
        if self.keyring
            && let Ok(entry) = Entry::new(SERVICE, name)
        {
            let _ = entry.delete_credential();
        }
    }

    fn remembered(&self, name: &str) -> Option<String> {
        self.memory
            .lock()
            .expect("no panic while held")
            .get(name)
            .cloned()
    }
}

fn unreachable_keyring(error: &Error) -> SecretError {
    SecretError::Unreachable(format!(
        "The system keyring cannot be reached. It needs an unlocked desktop session of this \
         user; over ssh there is none. ({error})"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_keyring_the_password_lasts_for_the_run() {
        let secrets = Secrets::new(false);
        assert!(!secrets.persistent());
        assert_eq!(secrets.get("kim@cloud"), Ok(None));
        assert!(!secrets.set("kim@cloud", "s3cret"));
        assert_eq!(secrets.get("kim@cloud"), Ok(Some("s3cret".into())));
        assert_eq!(secrets.get("ana@cloud"), Ok(None));
        secrets.delete("kim@cloud");
        assert_eq!(secrets.get("kim@cloud"), Ok(None));
        assert_eq!(Secrets::new(false).get("kim@cloud"), Ok(None));
    }
}
