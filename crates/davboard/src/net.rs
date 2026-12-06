//! One HTTPS client for everything that is not CalDAV: the Nextcloud login
//! flow and revoking the app password. `dav.rs` builds its own on the same
//! connector, with the credentials attached.

use std::time::Duration;

use http::{Request, StatusCode};
use http_body_util::BodyExt;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client as Legacy, connect::HttpConnector},
    rt::TokioExecutor,
};

pub type Connector = HttpsConnector<HttpConnector>;
pub type Client = Legacy<Connector, String>;

/// How long any request waits for its answer, here and in `dav.rs`.
pub const TIMEOUT: Duration = Duration::from_secs(20);

/// The connector both clients use: the system's root certificates, HTTP/1.
pub fn connector() -> Result<Connector, String> {
    Ok(HttpsConnectorBuilder::new()
        .with_native_roots()
        .map_err(|e| format!("no TLS root certificates: {e}"))?
        .https_or_http()
        .enable_http1()
        .build())
}

pub fn client() -> Result<Client, String> {
    Ok(Legacy::builder(TokioExecutor::new()).build(connector()?))
}

/// A response read to its end.
#[derive(Debug)]
pub struct Reply {
    pub status: StatusCode,
    pub body: Vec<u8>,
}

/// Sends one request and reads the answer, within twenty seconds.
pub async fn send(client: &Client, request: Request<String>) -> Result<Reply, String> {
    let host = request.uri().host().unwrap_or_default().to_owned();
    let answer = async {
        let response = client
            .request(request)
            .await
            .map_err(|e| format!("{host} cannot be reached: {e}"))?;
        let status = response.status();
        let body = response
            .into_body()
            .collect()
            .await
            .map_err(|e| format!("{host} broke off its answer: {e}"))?
            .to_bytes()
            .to_vec();
        Ok(Reply { status, body })
    };
    tokio::time::timeout(TIMEOUT, answer)
        .await
        .map_err(|_| format!("{host} did not answer within {} seconds", TIMEOUT.as_secs()))?
}
