//! The one thing the board keeps itself: which tags are columns, in order.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::stage;

/// The settings file's name inside `DAVBOARD_SETTINGS_DIR`.
pub const FILE: &str = "davboard.json";

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub columns: Vec<String>,
}

/// Reads the settings; a file that does not exist yet is an empty board.
pub fn load(path: &Path) -> io::Result<Settings> {
    match fs::read_to_string(path) {
        Ok(text) => {
            let invalid = |reason: String| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: {reason}", path.display()),
                )
            };
            let settings: Settings =
                serde_json::from_str(&text).map_err(|e| invalid(e.to_string()))?;
            clean_columns(&settings.columns).map_err(invalid)?;
            Ok(settings)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(io::Error::new(
            error.kind(),
            format!("{}: {error}", path.display()),
        )),
    }
}

/// Writes the settings through a temporary file, so a reader — the other
/// laptop's sync client — never sees half of one.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    let text = serde_json::to_string_pretty(settings).expect("settings serialise") + "\n";
    let named =
        |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", path.display()));
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(named)?;
    }
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text).map_err(named)?;
    fs::rename(&temporary, path).map_err(named)
}

/// Trims the names and refuses an empty one or one that is there twice;
/// names compare without regard to case, as tags do.
pub fn clean_columns(columns: &[String]) -> Result<Vec<String>, String> {
    let mut clean: Vec<String> = Vec::new();
    for column in columns {
        let column = column.trim();
        if !stage::is_column_name(column) {
            return Err(format!(
                "“{column}” cannot be a column: a column is one word of letters, like ANGEBOT, \
                 because that word stands in front of its cards' titles"
            ));
        }
        if clean
            .iter()
            .any(|c| c.to_lowercase() == column.to_lowercase())
        {
            return Err(format!("the column “{column}” is there twice"));
        }
        clean.push(column.to_owned());
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_an_empty_board_and_a_saved_one_reads_back() {
        let dir = std::env::temp_dir().join(format!("davboard-settings-{}", uuid::Uuid::new_v4()));
        let path = dir.join("nested").join(FILE);
        assert_eq!(load(&path).unwrap(), Settings::default());
        let settings = Settings {
            columns: vec!["ANFRAGE".into(), "Termin".into()],
        };
        save(&path, &settings).unwrap();
        assert_eq!(load(&path).unwrap(), settings);
        assert!(!path.with_extension("json.tmp").exists());
        // A file edited by hand into a column that cannot be one is refused whole.
        fs::write(&path, r#"{"columns": ["ANFRAGE", "In Arbeit"]}"#).unwrap();
        assert!(load(&path).unwrap_err().to_string().contains("In Arbeit"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn column_names_are_trimmed_unique_without_case_and_one_word_of_letters() {
        let names = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            clean_columns(&names(&[" Angebot ", "TERMIN"])),
            Ok(names(&["Angebot", "TERMIN"]))
        );
        assert!(clean_columns(&names(&["ANGEBOT", "angebot"])).is_err());
        for bad in [" ", "In Arbeit", "Phase2", "A"] {
            assert!(clean_columns(&names(&["ANGEBOT", bad])).is_err(), "{bad:?}");
        }
    }
}
