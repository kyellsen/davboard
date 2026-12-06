//! What the board keeps itself: which tags are columns, in order, where a
//! task's stage is read from, and which calendar appointments are made in —
//! per task list, because switching the list switches the board.

use std::{collections::BTreeMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::stage;

/// The settings file's name inside the settings directory.
pub const FILE: &str = "davboard.json";

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    /// Columns from a file written before each list had its own; the first
    /// list that reads the file takes them (`adopt`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    /// The columns and the calendar of each list, by the list's path.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lists: BTreeMap<String, ListSettings>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ListSettings {
    pub columns: Vec<String>,
    /// The path of the calendar this list's appointments are made in and
    /// read from; none until the user picks one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar: Option<String>,
    /// Where a task's stage is read from. A file without it, written before
    /// there was a choice, reads as `title`, and `title` is not written.
    #[serde(skip_serializing_if = "is_title")]
    pub stage_rule: stage::Rule,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde hands `skip_serializing_if` a reference"
)]
fn is_title(rule: &stage::Rule) -> bool {
    *rule == stage::Rule::Title
}

/// A list's path as the key it is kept under: without the trailing slash.
fn key(list: &str) -> &str {
    list.trim_end_matches('/')
}

impl Settings {
    /// The columns of `list`; a list nobody gave columns has none.
    #[must_use]
    pub fn columns_of(&self, list: &str) -> &[String] {
        self.lists.get(key(list)).map_or(&[], |own| &own.columns)
    }

    /// Hands the columns of an older file to `list`. They were made for the
    /// list that was shown then, and that is the one that reads the file
    /// first. True when something moved and the file is to be written.
    pub fn adopt(&mut self, list: &str) -> bool {
        if self.columns.is_empty() {
            return false;
        }
        let columns = std::mem::take(&mut self.columns);
        self.lists
            .entry(key(list).to_owned())
            .or_insert(ListSettings {
                columns,
                ..ListSettings::default()
            });
        true
    }

    /// Gives `list` columns of its own; its calendar stays.
    pub fn set_columns(&mut self, list: &str, columns: Vec<String>) {
        self.lists.entry(key(list).to_owned()).or_default().columns = columns;
    }

    /// The calendar `list` makes its appointments in.
    #[must_use]
    pub fn calendar_of(&self, list: &str) -> Option<&str> {
        self.lists.get(key(list))?.calendar.as_deref()
    }

    /// Gives `list` a calendar, or takes it away; its columns stay.
    pub fn set_calendar(&mut self, list: &str, calendar: Option<String>) {
        self.lists.entry(key(list).to_owned()).or_default().calendar = calendar;
    }

    /// Where `list` reads a task's stage from; `title` unless it was set.
    #[must_use]
    pub fn stage_rule_of(&self, list: &str) -> stage::Rule {
        self.lists
            .get(key(list))
            .map_or_else(stage::Rule::default, |own| own.stage_rule)
    }

    /// Sets where `list` reads a task's stage from; its columns stay.
    pub fn set_stage_rule(&mut self, list: &str, rule: stage::Rule) {
        self.lists
            .entry(key(list).to_owned())
            .or_default()
            .stage_rule = rule;
    }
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
            for own in settings.lists.values() {
                clean_columns(&own.columns).map_err(invalid)?;
            }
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
            ..Settings::default()
        };
        save(&path, &settings).unwrap();
        assert_eq!(load(&path).unwrap(), settings);
        assert!(!path.with_extension("json.tmp").exists());
        // A file edited by hand into a column that cannot be one is refused whole.
        fs::write(&path, r#"{"columns": ["ANFRAGE", "In Arbeit"]}"#).unwrap();
        assert!(load(&path).unwrap_err().to_string().contains("In Arbeit"));
        fs::write(&path, r#"{"lists": {"/a": {"columns": ["Zwei Worte"]}}}"#).unwrap();
        assert!(load(&path).unwrap_err().to_string().contains("Zwei Worte"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn each_list_has_its_own_columns() {
        let names = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut settings = Settings::default();
        settings.set_columns("/kim/work/", names(&["ANGEBOT", "ARBEIT"]));

        // With or without the trailing slash, it is the same list.
        assert_eq!(
            settings.columns_of("/kim/work"),
            names(&["ANGEBOT", "ARBEIT"])
        );
        assert_eq!(settings.columns_of("/kim/home/"), names(&[]));
    }

    #[test]
    fn a_list_keeps_its_calendar_beside_its_columns() {
        let names = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut settings = Settings::default();
        settings.set_columns("/kim/work/", names(&["ANGEBOT"]));
        assert_eq!(settings.calendar_of("/kim/work/"), None);
        // A file without a calendar is written as it was before there were any.
        assert_eq!(
            serde_json::to_string(&settings).unwrap(),
            r#"{"lists":{"/kim/work":{"columns":["ANGEBOT"]}}}"#
        );

        settings.set_calendar("/kim/work", Some("/kim/termine/".into()));
        settings.set_columns("/kim/work/", names(&["ANGEBOT", "TERMIN"]));
        assert_eq!(settings.calendar_of("/kim/work/"), Some("/kim/termine/"));
        assert_eq!(
            settings.columns_of("/kim/work/"),
            names(&["ANGEBOT", "TERMIN"])
        );

        settings.set_calendar("/kim/work/", None);
        assert_eq!(settings.calendar_of("/kim/work/"), None);
        assert_eq!(
            settings.columns_of("/kim/work/"),
            names(&["ANGEBOT", "TERMIN"])
        );
    }

    #[test]
    fn the_columns_of_an_older_file_go_to_the_first_list_that_reads_it() {
        let names = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut settings: Settings = serde_json::from_str(r#"{"columns": ["TODO"]}"#).unwrap();

        assert!(settings.adopt("/kim/work/"));

        assert_eq!(settings.columns_of("/kim/work/"), names(&["TODO"]));
        assert_eq!(settings.columns_of("/kim/home/"), names(&[]));
        // Once handed over, there is nothing left to take.
        assert!(!settings.adopt("/kim/home/"));
        assert_eq!(
            serde_json::to_string(&settings).unwrap(),
            r#"{"lists":{"/kim/work":{"columns":["TODO"]}}}"#
        );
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

    #[test]
    fn a_list_without_a_stage_rule_reads_the_title_and_each_list_keeps_its_own() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"lists": {"/kim/work": {"columns": ["ANGEBOT"]}}}"#).unwrap();
        assert_eq!(settings.stage_rule_of("/kim/work/"), stage::Rule::Title);
        assert_eq!(settings.stage_rule_of("/kim/home/"), stage::Rule::Title);

        settings.set_stage_rule("/kim/work/", stage::Rule::Tags);
        assert_eq!(settings.stage_rule_of("/kim/work"), stage::Rule::Tags);
        assert_eq!(settings.stage_rule_of("/kim/home/"), stage::Rule::Title);
        assert_eq!(settings.columns_of("/kim/work"), ["ANGEBOT".to_owned()]);
        assert_eq!(
            serde_json::to_string(&settings).unwrap(),
            r#"{"lists":{"/kim/work":{"columns":["ANGEBOT"],"stage_rule":"tags"}}}"#
        );

        // Back to the default, the file is what it was before.
        settings.set_stage_rule("/kim/work", stage::Rule::Title);
        assert_eq!(
            serde_json::to_string(&settings).unwrap(),
            r#"{"lists":{"/kim/work":{"columns":["ANGEBOT"]}}}"#
        );
        assert!(
            serde_json::from_str::<Settings>(r#"{"lists":{"/a":{"stage_rule":"both"}}}"#).is_err()
        );
    }
}
