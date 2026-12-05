//! Configuration, read once at the entry point and passed down.
//!
//! `just` loads the repository's `.env` — server, user, list, settings
//! directory — before it starts the binary. The app password is not in
//! `.env`: `just login` keeps it in RAM through `secret-session`
//! (`linux_aurora_dx`, `~/.local/bin`), and `load` asks it when the
//! environment has no value. The environment wins, for the demo and the
//! tests, which run against a server of their own.

use std::{path::PathBuf, process::Command};

use http::Uri;

/// The name `just login` stores the app password under.
pub const SECRET: &str = "davboard/caldav-pass";

/// The port the board listens on unless `DAVBOARD_PORT` says otherwise.
pub const DEFAULT_PORT: u16 = 4777;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub url: Uri,
    pub user: String,
    pub password: String,
    /// The path of the task list's collection; empty until one is chosen.
    pub list: String,
    pub settings_dir: PathBuf,
    /// 0 lets the system pick a free port.
    pub port: u16,
    pub open_browser: bool,
}

/// The value `just login` left in RAM under `name`, if any.
#[must_use]
pub fn ram_secret(name: &str) -> Option<String> {
    let output = Command::new("secret-session")
        .args(["get", name])
        .output()
        .ok()?;
    let value = String::from_utf8(output.stdout).ok()?;
    let value = value.trim_end_matches('\n');
    (output.status.success() && !value.is_empty()).then(|| value.to_owned())
}

/// Builds the configuration from `env`; the password `env` lacks comes from
/// `secret`. The error names everything that is missing at once.
pub fn load(
    env: impl Fn(&str) -> Option<String>,
    secret: impl Fn(&str) -> Option<String>,
) -> Result<Config, String> {
    let get = |name: &str| {
        env(name)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let mut missing = Vec::new();
    let url = get("DAVBOARD_URL");
    let user = get("DAVBOARD_USER");
    if url.is_none() {
        missing.push("DAVBOARD_URL (.env)");
    }
    if user.is_none() {
        missing.push("DAVBOARD_USER (.env)");
    }
    let password = get("DAVBOARD_PASS").or_else(|| secret(SECRET));
    if password.is_none() {
        missing.push("the app password (`just login`)");
    }
    if !missing.is_empty() {
        return Err(format!("missing: {}", missing.join(", ")));
    }
    let url = url.unwrap_or_default();
    let url: Uri = url
        .parse()
        .ok()
        .filter(|uri: &Uri| uri.scheme().is_some() && uri.host().is_some())
        .ok_or_else(|| format!("DAVBOARD_URL is not a URL: {url}"))?;
    let port = match get("DAVBOARD_PORT") {
        Some(port) => port
            .parse()
            .map_err(|_| format!("DAVBOARD_PORT is not a port: {port}"))?,
        None => DEFAULT_PORT,
    };
    let home = get("HOME").unwrap_or_default();
    let settings_dir = match get("DAVBOARD_SETTINGS_DIR") {
        Some(dir) => match dir.strip_prefix("~/") {
            Some(rest) => PathBuf::from(&home).join(rest),
            None => PathBuf::from(dir),
        },
        None => get("XDG_CONFIG_HOME")
            .map_or_else(|| PathBuf::from(&home).join(".config"), PathBuf::from)
            .join("davboard"),
    };
    Ok(Config {
        url,
        user: user.unwrap_or_default(),
        password: password.unwrap_or_default(),
        list: get("DAVBOARD_LIST").unwrap_or_default(),
        settings_dir,
        port,
        open_browser: get("DAVBOARD_NO_BROWSER").is_none(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    const BASE: [(&str, &str); 3] = [
        ("DAVBOARD_URL", "https://cloud.example.org/remote.php/dav/"),
        ("DAVBOARD_USER", "kim"),
        ("HOME", "/home/kim"),
    ];

    #[test]
    fn the_password_comes_from_ram_unless_the_environment_has_one() {
        let from_ram = load(env(&BASE), |name| {
            (name == SECRET).then(|| "ram".to_owned())
        })
        .unwrap();
        assert_eq!(from_ram.password, "ram");
        assert_eq!(from_ram.port, DEFAULT_PORT);
        assert_eq!(
            from_ram.settings_dir,
            PathBuf::from("/home/kim/.config/davboard")
        );
        assert!(from_ram.open_browser);

        let mut pairs = BASE.to_vec();
        pairs.push(("DAVBOARD_PASS", "env"));
        let from_env = load(env(&pairs), |_| Some("ram".to_owned())).unwrap();
        assert_eq!(from_env.password, "env");
    }

    #[test]
    fn everything_missing_is_named_at_once() {
        let error = load(env(&[]), |_| None).unwrap_err();
        assert!(error.contains("DAVBOARD_URL"), "{error}");
        assert!(error.contains("DAVBOARD_USER"), "{error}");
        assert!(error.contains("just login"), "{error}");
    }

    #[test]
    fn a_tilde_in_the_settings_directory_is_the_home_directory() {
        let mut pairs = BASE.to_vec();
        pairs.push(("DAVBOARD_SETTINGS_DIR", "~/data/boards"));
        pairs.push(("DAVBOARD_PORT", "0"));
        let config = load(env(&pairs), |_| Some("x".to_owned())).unwrap();
        assert_eq!(config.settings_dir, PathBuf::from("/home/kim/data/boards"));
        assert_eq!(config.port, 0);
    }

    #[test]
    fn a_url_without_a_scheme_is_refused() {
        let pairs = [
            ("DAVBOARD_URL", "cloud.example.org"),
            ("DAVBOARD_USER", "kim"),
        ];
        assert!(
            load(env(&pairs), |_| Some("x".to_owned()))
                .unwrap_err()
                .contains("not a URL")
        );
    }
}
