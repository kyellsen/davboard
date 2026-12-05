//! Signing in and out against a stand-in for a Nextcloud: the three
//! addresses of Login Flow v2 and the one that revokes an app password,
//! served on a loopback port.
//!
//! What it proves: the board sends the device's name, gets the app password
//! only after the user finished, keeps it out of `account.json`, refuses a
//! login page on another server, and revokes the password when signing out.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    routing::{delete, post},
};
use davboard::{
    account,
    config::Config,
    login, net,
    session::{OpenError, Session},
    setup,
};
use serde_json::{Value, json};

#[derive(Default)]
struct Seen {
    /// The user agent of the request that started the login.
    device: String,
    polls: u32,
    /// The `Authorization` header of the revocation.
    revoked_with: Option<String>,
}

#[derive(Clone)]
struct Cloud {
    origin: String,
    /// Where the login page is; another origin in the test of the refusal.
    login_origin: String,
    seen: Arc<Mutex<Seen>>,
}

async fn start(State(cloud): State<Cloud>, headers: HeaderMap) -> Json<Value> {
    headers[header::USER_AGENT]
        .to_str()
        .unwrap()
        .clone_into(&mut cloud.seen.lock().unwrap().device);
    Json(json!({
        "poll": {"token": "poll-token", "endpoint": format!("{}/index.php/login/v2/poll", cloud.origin)},
        "login": format!("{}/index.php/login/v2/flow/abc", cloud.login_origin),
    }))
}

/// Pending on the first ask, granted on the second — the user "signed in"
/// in between.
async fn poll(State(cloud): State<Cloud>, body: String) -> Result<Json<Value>, StatusCode> {
    if body != "token=poll-token" {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut seen = cloud.seen.lock().unwrap();
    seen.polls += 1;
    if seen.polls < 2 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({
        "server": cloud.origin,
        "loginName": "kim",
        "appPassword": "app-pass-123",
    })))
}

async fn revoke(State(cloud): State<Cloud>, headers: HeaderMap) -> StatusCode {
    if headers.get("OCS-APIRequest").is_none() {
        return StatusCode::PRECONDITION_FAILED;
    }
    cloud.seen.lock().unwrap().revoked_with = headers
        .get(header::AUTHORIZATION)
        .map(|value| value.to_str().unwrap().to_owned());
    StatusCode::OK
}

/// Starts the stand-in; `foreign_login` puts its login page on another
/// server.
async fn cloud(foreign_login: bool) -> Cloud {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let cloud = Cloud {
        login_origin: if foreign_login {
            "https://elsewhere.example".into()
        } else {
            origin.clone()
        },
        origin,
        seen: Arc::default(),
    };
    let router = Router::new()
        .route("/index.php/login/v2", post(start))
        .route("/index.php/login/v2/poll", post(poll))
        .route("/ocs/v2.php/core/apppassword", delete(revoke))
        .with_state(cloud.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    cloud
}

/// A session of its own: an empty configuration directory, no keyring.
fn session() -> (Arc<Session>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("davboard-login-{}", uuid::Uuid::new_v4()));
    let config = Config {
        config_dir: dir.clone(),
        settings_dir: None,
        port: 0,
        open_browser: false,
        keyring: false,
        fixed: None,
    };
    (Arc::new(Session::new(config)), dir)
}

#[tokio::test]
async fn a_login_hands_over_an_app_password_and_signing_out_revokes_it() {
    let cloud = cloud(false).await;
    let http = net::client().unwrap();
    let (session, dir) = session();
    assert_eq!(session.status().stage, "login");
    assert_eq!(session.credentials(), Err(OpenError::NotSignedIn));

    // Typed the way a person copies it out of the browser's address bar.
    let server = login::server_address(&format!("{}/index.php/apps/tasks/", cloud.origin)).unwrap();
    let flow = login::start(&http, &server, "davboard (testbox)")
        .await
        .unwrap();
    assert_eq!(
        flow.login_url,
        format!("{}/index.php/login/v2/flow/abc", cloud.origin)
    );
    assert_eq!(cloud.seen.lock().unwrap().device, "davboard (testbox)");

    assert_eq!(
        login::poll(&http, &flow, "davboard (testbox)").await,
        Ok(None)
    );
    let granted = login::poll(&http, &flow, "davboard (testbox)")
        .await
        .unwrap()
        .expect("the second poll is answered");
    assert_eq!(granted.user, "kim");

    // No keyring in this session: the password lasts for the run only.
    assert_eq!(setup::nextcloud(&session, granted).await, Ok(false));
    let status = session.status();
    assert_eq!(status.stage, "list");
    assert_eq!(status.server, format!("{}/remote.php/dav", cloud.origin));
    assert!(!status.keyring);
    let (stored, password) = session.credentials().unwrap();
    assert!(stored.nextcloud);
    assert_eq!(password, "app-pass-123");
    let file = std::fs::read_to_string(dir.join(account::FILE)).unwrap();
    assert!(!file.contains("app-pass"), "the password is in {file}");

    assert_eq!(setup::sign_out(&session, &http).await, Ok(None));
    // base64 of "kim:app-pass-123": the app password revokes itself.
    assert_eq!(
        cloud.seen.lock().unwrap().revoked_with.as_deref(),
        Some("Basic a2ltOmFwcC1wYXNzLTEyMw==")
    );
    assert_eq!(session.status().stage, "login");
    assert!(!dir.join(account::FILE).exists());
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn a_login_page_on_another_server_is_refused() {
    let cloud = cloud(true).await;
    let http = net::client().unwrap();
    let server = login::server_address(&cloud.origin).unwrap();

    let refused = login::start(&http, &server, "davboard (testbox)")
        .await
        .unwrap_err();

    assert!(refused.contains("elsewhere.example"), "{refused}");
}

#[tokio::test]
async fn a_server_that_is_no_nextcloud_says_how_to_sign_in_instead() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, Router::new()).await.unwrap() });
    let http = net::client().unwrap();

    let refused = login::start(&http, &login::server_address(&origin).unwrap(), "davboard")
        .await
        .unwrap_err();

    assert!(
        refused.contains("does not answer like a Nextcloud"),
        "{refused}"
    );
}
