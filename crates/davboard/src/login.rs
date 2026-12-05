//! Signing in to a Nextcloud without typing a password into davboard.
//!
//! Nextcloud's Login Flow v2: the board asks the server for a login page and
//! a poll address, the user signs in on that page in the browser — second
//! factor included — and the server hands the board an app password of its
//! own. It is listed under the user's security settings there, named after
//! this device, and can be revoked there or by signing out here.
//!
//! <https://docs.nextcloud.com/server/latest/developer_manual/client_apis/LoginFlow/index.html#login-flow-v2>

use http::{Method, Request, StatusCode, Uri, header};
use serde::Deserialize;

use crate::net::{self, Client};

/// A login that waits for the user to finish it in the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    /// The page the user signs in on.
    pub login_url: String,
    endpoint: Uri,
    token: String,
}

/// What a finished login hands over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Granted {
    /// The server's address as it names itself, without a trailing slash.
    pub server: String,
    pub user: String,
    pub password: String,
}

#[derive(Deserialize)]
struct Started {
    poll: Poll,
    login: String,
}

#[derive(Deserialize)]
struct Poll {
    token: String,
    endpoint: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Finished {
    server: String,
    login_name: String,
    app_password: String,
}

/// An address as a person types it, with a scheme added. Plain `http` is
/// accepted for this machine only — a password would cross the network in
/// the clear.
pub fn address(typed: &str) -> Result<Uri, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err("The server's address is missing.".into());
    }
    let with_scheme = if typed.contains("://") {
        typed.to_owned()
    } else {
        format!("https://{typed}")
    };
    let not_an_address = || format!("“{typed}” is not a server address.");
    let uri: Uri = with_scheme.parse().map_err(|_| not_an_address())?;
    let host = uri
        .host()
        .filter(|h| !h.is_empty())
        .ok_or_else(not_an_address)?;
    match uri.scheme_str() {
        Some("https") => Ok(uri),
        Some("http") if matches!(host, "localhost" | "127.0.0.1" | "[::1]") => Ok(uri),
        Some("http") => Err(format!(
            "{host} is addressed with http://, which would send the password unencrypted. \
             Use https://."
        )),
        _ => Err(not_an_address()),
    }
}

/// A Nextcloud's root from what a person types: a path into the web
/// interface or the DAV endpoint is cut off.
pub fn server_address(typed: &str) -> Result<Uri, String> {
    let uri = address(typed)?;
    let mut path = uri.path();
    for cut in ["/remote.php", "/index.php", "/login", "/apps/"] {
        if let Some(at) = path.find(cut) {
            path = &path[..at];
        }
    }
    let not_an_address = || format!("“{}” is not a server address.", typed.trim());
    let authority = uri.authority().ok_or_else(not_an_address)?;
    format!(
        "{}://{authority}{}",
        uri.scheme_str().unwrap_or("https"),
        path.trim_end_matches('/')
    )
    .parse()
    .map_err(|_| not_an_address())
}

/// The CalDAV root of a Nextcloud at `server`.
#[must_use]
pub fn dav_root(server: &str) -> String {
    format!("{}/remote.php/dav", server.trim_end_matches('/'))
}

/// The Nextcloud behind a CalDAV root `dav_root` made.
#[must_use]
pub fn server_of(dav_root: &str) -> &str {
    dav_root
        .trim_end_matches('/')
        .trim_end_matches("/remote.php/dav")
}

fn same_origin(a: &Uri, b: &Uri) -> bool {
    a.scheme() == b.scheme() && a.authority() == b.authority()
}

fn request(method: Method, uri: &str, device: &str, body: &str) -> Result<Request<String>, String> {
    Request::builder()
        .method(method)
        .uri(uri)
        // Nextcloud names the app password after the user agent.
        .header(header::USER_AGENT, device)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("OCS-APIRequest", "true")
        .body(body.to_owned())
        .map_err(|e| format!("{uri}: {e}"))
}

/// Asks `server` to start a login. `device` is the name the app password
/// will carry in the user's security settings.
pub async fn start(client: &Client, server: &Uri, device: &str) -> Result<Flow, String> {
    let base = server.to_string();
    let base = base.trim_end_matches('/');
    let host = server.host().unwrap_or_default();
    let reply = net::send(
        client,
        request(
            Method::POST,
            &format!("{base}/index.php/login/v2"),
            device,
            "",
        )?,
    )
    .await?;
    let no_nextcloud = || {
        format!(
            "{host} does not answer like a Nextcloud (status {}). For another CalDAV server, \
             sign in with address, user name and app password.",
            reply.status.as_u16()
        )
    };
    if !reply.status.is_success() {
        return Err(no_nextcloud());
    }
    let started: Started = serde_json::from_slice(&reply.body).map_err(|_| no_nextcloud())?;
    let endpoint: Uri = started.poll.endpoint.parse().map_err(|_| no_nextcloud())?;
    let login: Uri = started.login.parse().map_err(|_| no_nextcloud())?;
    // The token goes back to the endpoint, and the user's password into the
    // login page: neither may leave the server that was asked.
    if !same_origin(&endpoint, server) || !same_origin(&login, server) {
        return Err(format!(
            "{host} sent the login to another address ({}). That is refused",
            login.host().unwrap_or_default()
        ));
    }
    Ok(Flow {
        login_url: started.login,
        endpoint,
        token: started.poll.token,
    })
}

/// Asks whether the user has finished the login; `None` while they have not.
pub async fn poll(client: &Client, flow: &Flow, device: &str) -> Result<Option<Granted>, String> {
    let body = format!("token={}", flow.token);
    let reply = net::send(
        client,
        request(Method::POST, &flow.endpoint.to_string(), device, &body)?,
    )
    .await?;
    if reply.status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !reply.status.is_success() {
        return Err(format!(
            "the server ended the login (status {})",
            reply.status.as_u16()
        ));
    }
    let finished: Finished = serde_json::from_slice(&reply.body)
        .map_err(|e| format!("the server's answer to the login is unreadable: {e}"))?;
    let server: Uri = finished
        .server
        .parse()
        .map_err(|_| "the server named itself with an unreadable address".to_owned())?;
    if !same_origin(&server, &flow.endpoint) {
        return Err(format!(
            "the server named another address for itself ({}). That is refused",
            server.host().unwrap_or_default()
        ));
    }
    Ok(Some(Granted {
        server: finished.server.trim_end_matches('/').to_owned(),
        user: finished.login_name,
        password: finished.app_password,
    }))
}

/// Deletes the app password on the server, so signing out leaves no access
/// behind. The app password authenticates its own deletion.
pub async fn revoke(
    client: &Client,
    server: &str,
    user: &str,
    password: &str,
) -> Result<(), String> {
    use base64::Engine;
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
    let uri = format!(
        "{}/ocs/v2.php/core/apppassword",
        server.trim_end_matches('/')
    );
    let mut request = request(Method::DELETE, &uri, "davboard", "")?;
    request.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Basic {basic}")
            .parse()
            .map_err(|_| "the credentials do not fit into a header".to_owned())?,
    );
    let reply = net::send(client, request).await?;
    if reply.status.is_success() {
        Ok(())
    } else {
        Err(format!(
            "the server did not delete the app password (status {})",
            reply.status.as_u16()
        ))
    }
}

/// The name this device signs in under: `davboard (hostname)`.
#[must_use]
pub fn device_name() -> String {
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    match host {
        Some(host) => format!("davboard ({host})"),
        None => "davboard".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_as_typed_becomes_the_server_s_root() {
        let root = |typed: &str| server_address(typed).map(|uri| uri.to_string());
        assert_eq!(
            root("cloud.example.org"),
            Ok("https://cloud.example.org/".into())
        );
        assert_eq!(
            root(" https://cloud.example.org/ "),
            Ok("https://cloud.example.org/".into())
        );
        assert_eq!(
            root("https://cloud.example.org/index.php/apps/tasks/"),
            Ok("https://cloud.example.org/".into())
        );
        assert_eq!(
            root("https://example.org/nextcloud/remote.php/dav/calendars/kim/"),
            Ok("https://example.org/nextcloud".into())
        );
        assert_eq!(
            root("http://127.0.0.1:8080"),
            Ok("http://127.0.0.1:8080/".into())
        );
    }

    #[test]
    fn an_address_that_would_send_the_password_in_the_clear_is_refused() {
        assert!(
            server_address("http://cloud.example.org")
                .unwrap_err()
                .contains("https://")
        );
        assert!(server_address("ftp://cloud.example.org").is_err());
        assert!(server_address("  ").is_err());
        assert!(server_address("https://").is_err());
    }

    #[test]
    fn the_dav_root_and_the_server_are_each_other_s_inverse() {
        assert_eq!(
            dav_root("https://cloud.example.org/"),
            "https://cloud.example.org/remote.php/dav"
        );
        assert_eq!(
            server_of("https://example.org/nc/remote.php/dav/"),
            "https://example.org/nc"
        );
    }
}
