//! What the environment says, read once at the entry point and passed down.
//!
//! Nothing here is needed to use the board: the account comes from the
//! sign-in (`account.rs`) and its password from the keyring (`secrets.rs`).
//! The variables are for the demo and the tests, which run against a server
//! of their own and must touch neither, and for moving the port or the
//! directories.

use std::path::PathBuf;

/// The port the board listens on unless `DAVBOARD_PORT` says otherwise.
pub const DEFAULT_PORT: u16 = 4777;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Where `account.json` lives.
    pub config_dir: PathBuf,
    /// `DAVBOARD_SETTINGS_DIR`: where `davboard.json` lives, over whatever
    /// the account says.
    pub settings_dir: Option<PathBuf>,
    /// 0 lets the system pick a free port.
    pub port: u16,
    pub open_browser: bool,
    /// False keeps the password in memory only (`DAVBOARD_NO_KEYRING`).
    pub keyring: bool,
    /// An account given whole by the environment: nothing is read from or
    /// written to the configuration directory or the keyring.
    pub fixed: Option<Fixed>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixed {
    pub url: String,
    pub user: String,
    pub password: String,
    pub list: String,
}

/// Builds the configuration from `env`. `default_config_dir` is the system's
/// place for an app's configuration.
pub fn load(
    env: impl Fn(&str) -> Option<String>,
    default_config_dir: Option<PathBuf>,
) -> Result<Config, String> {
    let get = |name: &str| {
        env(name)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let home = get("HOME").unwrap_or_default();
    let path = |text: String| match text.strip_prefix("~/") {
        Some(rest) => PathBuf::from(&home).join(rest),
        None => PathBuf::from(text),
    };
    let config_dir = get("DAVBOARD_CONFIG_DIR")
        .map(&path)
        .or_else(|| default_config_dir.map(|dir| dir.join("davboard")))
        .ok_or("no configuration directory: set DAVBOARD_CONFIG_DIR")?;
    let port = match get("DAVBOARD_PORT") {
        Some(port) => port
            .parse()
            .map_err(|_| format!("DAVBOARD_PORT is not a port: {port}"))?,
        None => DEFAULT_PORT,
    };
    let fixed = match get("DAVBOARD_URL") {
        None => None,
        Some(url) => {
            let (Some(user), Some(password)) = (get("DAVBOARD_USER"), get("DAVBOARD_PASS")) else {
                return Err(
                    "DAVBOARD_URL is set, so DAVBOARD_USER and DAVBOARD_PASS must be too. \
                     These variables are for tests; to use the board, unset them and sign in"
                        .into(),
                );
            };
            Some(Fixed {
                url,
                user,
                password,
                list: get("DAVBOARD_LIST").unwrap_or_default(),
            })
        }
    };
    Ok(Config {
        config_dir,
        settings_dir: get("DAVBOARD_SETTINGS_DIR").map(&path),
        port,
        open_browser: get("DAVBOARD_NO_BROWSER").is_none(),
        keyring: get("DAVBOARD_NO_KEYRING").is_none() && fixed.is_none(),
        fixed,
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

    #[test]
    fn an_empty_environment_is_the_everyday_case() {
        let config = load(env(&[]), Some("/home/kim/.config".into())).unwrap();
        assert_eq!(
            config.config_dir,
            PathBuf::from("/home/kim/.config/davboard")
        );
        assert_eq!(config.port, DEFAULT_PORT);
        assert_eq!(config.settings_dir, None);
        assert!(config.keyring && config.open_browser);
        assert_eq!(config.fixed, None);
    }

    #[test]
    fn an_account_from_the_environment_keeps_keyring_and_files_out() {
        let config = load(
            env(&[
                ("DAVBOARD_URL", "http://127.0.0.1:5232/"),
                ("DAVBOARD_USER", "demo"),
                ("DAVBOARD_PASS", "demo"),
                ("DAVBOARD_LIST", "/demo/tasks/"),
                ("DAVBOARD_SETTINGS_DIR", "~/board"),
                ("DAVBOARD_PORT", "0"),
                ("DAVBOARD_NO_BROWSER", "1"),
                ("HOME", "/home/kim"),
            ]),
            Some("/home/kim/.config".into()),
        )
        .unwrap();
        assert!(!config.keyring && !config.open_browser);
        assert_eq!(config.port, 0);
        assert_eq!(config.settings_dir, Some("/home/kim/board".into()));
        assert_eq!(config.fixed.unwrap().list, "/demo/tasks/");
    }

    #[test]
    fn half_an_account_and_a_bad_port_are_refused_with_the_variable_s_name() {
        let half = load(env(&[("DAVBOARD_URL", "http://x/")]), Some("/c".into()));
        assert!(half.unwrap_err().contains("DAVBOARD_PASS"));
        let port = load(env(&[("DAVBOARD_PORT", "http")]), Some("/c".into()));
        assert!(port.unwrap_err().contains("DAVBOARD_PORT"));
        assert!(
            load(env(&[]), None)
                .unwrap_err()
                .contains("DAVBOARD_CONFIG_DIR")
        );
        let moved = load(env(&[("DAVBOARD_CONFIG_DIR", "/elsewhere")]), None).unwrap();
        assert_eq!(moved.config_dir, PathBuf::from("/elsewhere"));
    }
}
