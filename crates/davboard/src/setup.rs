//! Signing in, choosing the list, signing out — the steps before and after
//! the board, shared by the page (`server.rs`) and the command line
//! (`cli.rs`).

use std::sync::Arc;

use crate::{
    account::Account,
    dav::List,
    login::{self, Granted},
    net::Client,
    session::{OpenError, Session, blocking, connect},
};

/// Stores what a finished Nextcloud login handed over. True when the
/// password went into the keyring.
pub async fn nextcloud(session: &Arc<Session>, granted: Granted) -> Result<bool, OpenError> {
    let account = Account {
        server: login::dav_root(&granted.server),
        user: granted.user,
        nextcloud: true,
        ..Account::default()
    };
    let session = session.clone();
    blocking(move || session.sign_in(&account, &granted.password)).await
}

/// Signs in to any CalDAV server with an app password, after proving it
/// works: the account's task lists must answer.
pub async fn password(
    session: &Arc<Session>,
    server: &str,
    user: &str,
    password: &str,
) -> Result<bool, OpenError> {
    let server = login::address(server).map_err(OpenError::Other)?;
    let user = user.trim();
    if user.is_empty() || password.is_empty() {
        return Err(OpenError::Other(
            "User name and app password are both needed.".into(),
        ));
    }
    let account = Account {
        server: server.to_string(),
        user: user.to_owned(),
        ..Account::default()
    };
    connect(session.http()?, &account, password)?
        .task_lists()
        .await
        .map_err(|e| OpenError::Other(e.to_string()))?;
    let (session, password) = (session.clone(), password.to_owned());
    blocking(move || session.sign_in(&account, &password)).await
}

/// The task lists of the signed-in account.
pub async fn lists(session: &Arc<Session>) -> Result<(Account, Vec<List>), OpenError> {
    let held = session.clone();
    let (account, dav) = blocking(move || held.dav()).await?;
    let lists = dav
        .task_lists()
        .await
        .map_err(|e| OpenError::Other(e.to_string()))?;
    Ok((account, lists))
}

/// Makes `href` the list the board shows; it must be a task list the
/// account can read. The server is asked about this one list: looking for
/// it among all of them made every switch wait for the whole overview.
pub async fn choose(session: &Arc<Session>, href: &str) -> Result<Account, OpenError> {
    let held = session.clone();
    let (_, dav) = blocking(move || held.dav()).await?;
    let chosen = dav
        .task_list(href)
        .await
        .map_err(|e| OpenError::Other(e.to_string()))?
        .ok_or_else(|| {
            OpenError::Other(format!("“{href}” is none of the account's task lists."))
        })?;
    let session = session.clone();
    blocking(move || {
        session.update(|account| {
            account.list = chosen.href;
            account.list_name = chosen.name;
        })
    })
    .await
}

/// Signs out: revokes the board's own app password on a Nextcloud, then
/// forgets account and password here. Returns why the revocation failed, if
/// it did — the sign-out on this device happens either way.
pub async fn sign_out(session: &Arc<Session>, http: &Client) -> Result<Option<String>, OpenError> {
    let held = session.clone();
    let credentials = blocking(move || held.credentials()).await;
    let mut left_behind = None;
    if let Ok((account, password)) = &credentials
        && account.nextcloud
    {
        let server = login::server_of(&account.server);
        left_behind = login::revoke(http, server, &account.user, password)
            .await
            .err();
    }
    let session = session.clone();
    blocking(move || session.forget()).await?;
    Ok(left_behind)
}
