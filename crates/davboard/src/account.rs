//! Who the board signs in as on this device.
//!
//! `account.json` in the configuration directory holds the server, the user
//! and the chosen task list — never the password, which is in the system's
//! keyring (`secrets.rs`). The file is written by the sign-in, in the page or
//! on the command line; nobody edits it by hand.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "account.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Account {
    /// The CalDAV root, `https://cloud.example/remote.php/dav` for a Nextcloud.
    pub server: String,
    pub user: String,
    /// The path of the task list; empty until one is chosen.
    pub list: String,
    /// The list's name as the server shows it, for the page's title.
    pub list_name: String,
    /// The server said the account may read the list and not write it, when
    /// the list was chosen or last listed. The board refuses every write of
    /// a task there before it asks the server.
    pub read_only: bool,
    /// Signed in through Nextcloud's login flow: the app password is the
    /// board's own, and signing out revokes it on the server.
    pub nextcloud: bool,
    /// Where `davboard.json`, the columns, is kept when not beside this file
    /// — a synced folder, so several devices share one board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_dir: Option<PathBuf>,
}

impl Account {
    /// The name the password is kept under: one entry per user and server.
    #[must_use]
    pub fn secret_name(&self) -> String {
        format!("{}@{}", self.user, self.server)
    }
}

/// The account stored in `dir`, if there is one.
pub fn load(dir: &Path) -> io::Result<Option<Account>> {
    let path = dir.join(FILE);
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map(Some).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {e}", path.display()),
            )
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io::Error::new(
            error.kind(),
            format!("{}: {error}", path.display()),
        )),
    }
}

/// Writes the account through a temporary file, so a crash leaves the old one.
pub fn save(dir: &Path, account: &Account) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(FILE);
    let temporary = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(account).map_err(io::Error::other)?;
    fs::write(&temporary, text + "\n")?;
    fs::rename(&temporary, &path)
}

/// Forgets the account; a missing file is no error.
pub fn delete(dir: &Path) -> io::Result<()> {
    match fs::remove_file(dir.join(FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_reads_back_and_is_gone_after_delete() {
        let dir = std::env::temp_dir().join(format!("davboard-account-{}", uuid::Uuid::new_v4()));
        assert_eq!(load(&dir).unwrap(), None);
        let account = Account {
            server: "https://cloud.example/remote.php/dav".into(),
            user: "kim".into(),
            nextcloud: true,
            ..Account::default()
        };
        save(&dir, &account).unwrap();
        assert_eq!(load(&dir).unwrap(), Some(account.clone()));
        let text = fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(!text.contains("password") && !text.contains("settings_dir"));
        assert_eq!(
            account.secret_name(),
            "kim@https://cloud.example/remote.php/dav"
        );
        delete(&dir).unwrap();
        delete(&dir).unwrap();
        assert_eq!(load(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
