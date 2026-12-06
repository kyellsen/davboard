//! The way from "who is signed in on this device" to a board on their list.
//!
//! The page and the command line both go through here, so they share one
//! account, one keyring entry and one set of answers when something is
//! missing. Everything in this module may block on the keyring; async callers
//! run it on a blocking thread.

use std::{
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

use http::Uri;

use crate::{
    account::{self, Account},
    board::Board,
    config::Config,
    dav::Dav,
    net,
    secrets::{SecretError, Secrets},
};

/// Why there is no board to work on, in words that say what to do.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OpenError {
    #[error("Nobody is signed in. Open davboard and sign in, or run `davboard login`.")]
    NotSignedIn,
    #[error(
        "No task list is chosen. Pick one in davboard, or run `davboard lists` and `davboard use <path>`."
    )]
    NoList,
    /// The keyring holds the password and cannot be asked.
    #[error("{0}")]
    Keyring(String),
    #[error("{0}")]
    Other(String),
}

impl From<SecretError> for OpenError {
    fn from(error: SecretError) -> Self {
        let SecretError::Unreachable(message) = error;
        OpenError::Keyring(message)
    }
}

/// Where the session stands, for the page and for `davboard status`.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct Status {
    /// `login`, `list` or `board`: what is still to do before there is a
    /// board. `keyring` when someone is signed in and the keyring that holds
    /// the password does not answer.
    pub stage: &'static str,
    /// What is wrong, where `stage` is `keyring`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub server: String,
    pub user: String,
    pub list: String,
    pub list_name: String,
    /// Whether the password survives a restart.
    pub keyring: bool,
    /// The account comes from the environment and cannot be changed here.
    pub fixed: bool,
}

pub struct Session {
    pub config: Config,
    secrets: Secrets,
    /// The list an account from the environment was switched to, for this
    /// run: the environment names one list, and the demo has more. Its path,
    /// its name, and whether the account may only read it.
    switched: Mutex<Option<(String, String, bool)>>,
    /// The connections to the server, made on first use and kept for the
    /// run: every client this session hands out is built on a clone, so a
    /// switch of the list does not shake hands with the server again.
    http: OnceLock<net::Client>,
}

impl Session {
    #[must_use]
    pub fn new(config: Config) -> Session {
        let secrets = Secrets::new(config.keyring);
        Session {
            config,
            secrets,
            switched: Mutex::new(None),
            http: OnceLock::new(),
        }
    }

    /// The HTTP client every CalDAV client of this session shares.
    pub fn http(&self) -> Result<net::Client, OpenError> {
        if let Some(http) = self.http.get() {
            return Ok(http.clone());
        }
        let http = net::client().map_err(OpenError::Other)?;
        Ok(self.http.get_or_init(|| http).clone())
    }

    /// The account on this device, if anyone is signed in.
    pub fn account(&self) -> Result<Option<Account>, OpenError> {
        if let Some(fixed) = &self.config.fixed {
            let switched = self.switched.lock().expect("no panic while held").clone();
            let (list, list_name, read_only) =
                switched.unwrap_or_else(|| (fixed.list.clone(), String::new(), false));
            return Ok(Some(Account {
                server: fixed.url.clone(),
                user: fixed.user.clone(),
                list,
                list_name,
                read_only,
                ..Account::default()
            }));
        }
        account::load(&self.config.config_dir).map_err(|e| OpenError::Other(e.to_string()))
    }

    fn password(&self, account: &Account) -> Result<Option<String>, OpenError> {
        if let Some(fixed) = &self.config.fixed {
            return Ok(Some(fixed.password.clone()));
        }
        Ok(self.secrets.get(&account.secret_name())?)
    }

    /// The account and its password; an account whose password is gone
    /// counts as signed out.
    pub fn credentials(&self) -> Result<(Account, String), OpenError> {
        let account = self.account()?.ok_or(OpenError::NotSignedIn)?;
        let password = self.password(&account)?.ok_or(OpenError::NotSignedIn)?;
        Ok((account, password))
    }

    #[must_use]
    pub fn status(&self) -> Status {
        let (signed_in, problem) = match self.credentials() {
            Ok((account, _)) => (Some(account), None),
            Err(OpenError::Keyring(message)) => (self.account().ok().flatten(), Some(message)),
            Err(_) => (None, None),
        };
        let stage = match &signed_in {
            _ if problem.is_some() => "keyring",
            None => "login",
            Some(account) if account.list.is_empty() => "list",
            Some(_) => "board",
        };
        let account = signed_in.unwrap_or_default();
        Status {
            stage,
            problem,
            server: account.server,
            user: account.user,
            list: account.list,
            list_name: account.list_name,
            keyring: self.keeps_passwords(),
            fixed: self.config.fixed.is_some(),
        }
    }

    /// Whether a password stored now survives a restart.
    #[must_use]
    pub fn keeps_passwords(&self) -> bool {
        self.secrets.persistent()
    }

    /// A client for the signed-in account, on its list if one is chosen.
    pub fn dav(&self) -> Result<(Account, Dav), OpenError> {
        let (account, password) = self.credentials()?;
        let dav = connect(self.http()?, &account, &password)?;
        Ok((account, dav))
    }

    /// The board on the chosen list.
    pub fn board(&self) -> Result<Board, OpenError> {
        let (account, dav) = self.dav()?;
        if account.list.is_empty() {
            return Err(OpenError::NoList);
        }
        let mut board = Board::new(dav, &self.settings_dir(&account));
        board.set_read_only(account.read_only);
        Ok(board)
    }

    /// Where the columns are kept: the environment's word, then the
    /// account's, then beside the account.
    #[must_use]
    pub fn settings_dir(&self, account: &Account) -> PathBuf {
        self.config
            .settings_dir
            .clone()
            .or_else(|| account.settings_dir.clone())
            .unwrap_or_else(|| self.config.config_dir.clone())
    }

    fn changeable(&self) -> Result<(), OpenError> {
        if self.config.fixed.is_some() {
            return Err(OpenError::Other(
                "The account comes from the environment (DAVBOARD_URL) and cannot be changed here."
                    .into(),
            ));
        }
        Ok(())
    }

    /// Stores a new sign-in. True when the password went into the keyring,
    /// false when it lasts for this run only.
    pub fn sign_in(&self, account: &Account, password: &str) -> Result<bool, OpenError> {
        self.changeable()?;
        if let Ok(Some(old)) = account::load(&self.config.config_dir) {
            self.secrets.delete(&old.secret_name());
        }
        let kept = self.secrets.set(&account.secret_name(), password);
        account::save(&self.config.config_dir, account)
            .map_err(|e| OpenError::Other(e.to_string()))?;
        Ok(kept)
    }

    /// Changes the stored account — its list and what the account may do on
    /// it, its settings directory.
    pub fn update(&self, change: impl FnOnce(&mut Account)) -> Result<Account, OpenError> {
        let mut account = self.account()?.ok_or(OpenError::NotSignedIn)?;
        change(&mut account);
        if self.config.fixed.is_some() {
            // Nothing of such an account is stored; the list is switched for
            // this run.
            *self.switched.lock().expect("no panic while held") = Some((
                account.list.clone(),
                account.list_name.clone(),
                account.read_only,
            ));
            return Ok(account);
        }
        account::save(&self.config.config_dir, &account)
            .map_err(|e| OpenError::Other(e.to_string()))?;
        Ok(account)
    }

    /// Forgets account and password on this device. The caller revokes the
    /// app password on the server first, while it still has it.
    pub fn forget(&self) -> Result<(), OpenError> {
        self.changeable()?;
        if let Some(account) = self.account()? {
            self.secrets.delete(&account.secret_name());
        }
        account::delete(&self.config.config_dir).map_err(|e| OpenError::Other(e.to_string()))
    }
}

/// A client for `account`, bound to its list where it has one.
pub fn connect(http: net::Client, account: &Account, password: &str) -> Result<Dav, OpenError> {
    let url: Uri = account
        .server
        .parse()
        .ok()
        .filter(|uri: &Uri| uri.scheme().is_some() && uri.host().is_some())
        .ok_or_else(|| OpenError::Other(format!("“{}” is not a server address", account.server)))?;
    Ok(Dav::new(http, &url, &account.user, password, &account.list))
}

/// Runs keyring work off the async threads.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work)
        .await
        .expect("the keyring call does not panic")
}
