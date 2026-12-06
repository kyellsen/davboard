//! The stage rules: which column a task stands in, and what a move writes.
//!
//! A column is a tag. The title can name the stage too, as its first word in
//! capitals when that word names a column (`ANGEBOT Müller Weide`) — the one
//! carrier every client shows and edits, Apple Reminders included. Where both
//! speak, the title wins:
//!
//! 1. A title that starts with a column's keyword: that column is the stage.
//!    Tags that do not name it yet are made to: its tag goes in, every other
//!    column's tag goes out.
//! 2. Otherwise the first tag that is a column decides.
//! 3. Otherwise the task stands in the catch-all column.
//!
//! A first word in capitals that names no column (`PV Anlage planen`, `DHL
//! Paket abholen`) is no keyword: the tags decide, and nothing is written for
//! that word. It may be an abbreviation, and a tag written for it would be a
//! change nobody asked for, on every list that is opened. It becomes a
//! keyword once a column of that name exists; the board offers it as one
//! from three letters on (`suggested_capitals`).
//!
//! A column's tag is taken from a task only when the task changes its stage:
//! by a drag, or by a first word retyped on another device, which shows as a
//! keyword the tags do not name yet. Tags that name the title's stage already
//! are left as they are, whatever else they hold — a tag that became a
//! column after the task got it stays on the task.
//!
//! A card dragged into a column leaves with that column's keyword in front of
//! its title and the column's tag: a keyword that named another column is
//! replaced, a title without one gets it prepended. Dragged out of every
//! column, it loses both. Only a drag does this — loading mirrors a title's
//! keyword into the tags and never edits a title.
//!
//! A column is therefore always one word of letters, and its keyword is that
//! word in capitals. Tags and columns compare without regard to case; what is
//! written is the column's own spelling.
//!
//! All of the above is the `title` rule, the default. A list can be set to
//! the `tags` rule instead (`Rule`), for people who do not want their titles
//! rewritten: the stage is then read from the tags alone — of the columns
//! the task is tagged with, the first in column order, else the catch-all —
//! a drag writes only the tags, and nothing is mirrored on load. A title is
//! never read for a stage and never rewritten, so `ANGEBOT Müller Weide` is a
//! title like any other. Columns stay one word of letters under both rules,
//! so that a list can be switched back without renaming them. Switching the
//! rule rewrites no task.

use serde::{Deserialize, Serialize};

/// Where a list reads a task's stage from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rule {
    /// The title's first word in capitals, then the tags; a drag rewrites
    /// both. Works in every client, also one that shows no tags.
    #[default]
    Title,
    /// The tags alone; a drag changes only the tags and never the title.
    Tags,
}

impl Rule {
    /// The rule's name, as the settings file and the command line spell it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Rule::Title => "title",
            Rule::Tags => "tags",
        }
    }

    /// The stage keyword of a title as this rule reads it: its first word in
    /// capitals, where that word names one of `columns`. Under `tags` there
    /// is none, whatever the title starts with.
    #[must_use]
    pub fn keyword<'t>(self, title: &'t str, columns: &[String]) -> Option<&'t str> {
        match self {
            Rule::Title => capitals(title).filter(|word| column_of(columns, word).is_some()),
            Rule::Tags => None,
        }
    }
}

/// The first word of a title, when that word is at least two letters and all
/// of them upper case. It is a stage keyword only where it names a column
/// (`Rule::keyword`).
#[must_use]
pub fn capitals(title: &str) -> Option<&str> {
    let word = title.split_whitespace().next()?;
    let letters = word.chars().count();
    (letters >= 2 && word.chars().all(|c| c.is_alphabetic() && c.is_uppercase())).then_some(word)
}

/// The fewest letters a first word in capitals needs to be offered as a
/// column. A word of two (`PV`, `OK`) is an abbreviation far more often
/// than a stage; it can still be a column when the user types it in.
pub const SUGGESTED_LETTERS: usize = 3;

/// The first word in capitals of a title, when it is long enough to be
/// offered as a column (`View::suggestions`). Tags are offered whatever
/// their length.
#[must_use]
pub fn suggested_capitals(title: &str) -> Option<&str> {
    capitals(title).filter(|word| word.chars().count() >= SUGGESTED_LETTERS)
}

/// Whether `name` can be a column: one word of at least two letters, so its
/// capitals are a keyword rule 1 reads back.
#[must_use]
pub fn is_column_name(name: &str) -> bool {
    let upper = name.to_uppercase();
    capitals(&upper) == Some(upper.as_str())
}

/// The keyword a column gives a title: its name in capitals.
#[must_use]
pub fn column_keyword(column: &str) -> String {
    column.to_uppercase()
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn column_of<'a>(columns: &'a [String], name: &str) -> Option<&'a String> {
    columns.iter().find(|column| same(column, name))
}

/// Where a task stands, and the tags it should carry if they differ.
#[derive(Debug, PartialEq, Eq)]
pub struct Stage {
    /// The column, in its own spelling; `None` is the catch-all.
    pub column: Option<String>,
    /// The tags rule 1 demands, when the task's tags are not those already.
    pub tags: Option<Vec<String>>,
}

/// Applies the stage rules to a task's title and tags.
#[must_use]
pub fn resolve(rule: Rule, title: &str, tags: &[String], columns: &[String]) -> Stage {
    if rule == Rule::Tags {
        let column = columns
            .iter()
            .find(|column| tags.iter().any(|tag| same(tag, column)))
            .cloned();
        return Stage { column, tags: None };
    }
    let Some(column) = rule
        .keyword(title, columns)
        .and_then(|word| column_of(columns, word))
    else {
        let column = tags.iter().find_map(|tag| column_of(columns, tag)).cloned();
        return Stage { column, tags: None };
    };
    let wanted = if tags.iter().any(|tag| same(tag, column)) {
        spelled(tags, column)
    } else {
        with_stage(tags, columns, Some(column))
    };
    Stage {
        column: Some(column.clone()),
        tags: (wanted != tags).then_some(wanted),
    }
}

/// `tags` with the tag `stage` in exactly this spelling, once, and every
/// other tag untouched.
fn spelled(tags: &[String], stage: &str) -> Vec<String> {
    let mut found = false;
    tags.iter()
        .filter(|tag| !same(tag, stage) || !std::mem::replace(&mut found, true))
        .map(|tag| {
            if same(tag, stage) {
                stage.to_owned()
            } else {
                tag.clone()
            }
        })
        .collect()
}

/// `tags` without any column's tag, and with `stage` where the first of them
/// stood (or at the front).
fn with_stage(tags: &[String], columns: &[String], stage: Option<&str>) -> Vec<String> {
    let is_stage = |tag: &String| {
        column_of(columns, tag).is_some() || stage.is_some_and(|stage| same(tag, stage))
    };
    // Every tag in front of the first stage tag is kept, so its index holds.
    let at = tags.iter().position(is_stage).unwrap_or(0);
    let mut kept: Vec<String> = tags.iter().filter(|tag| !is_stage(tag)).cloned().collect();
    if let Some(stage) = stage {
        kept.insert(at, stage.to_owned());
    }
    kept
}

/// What moving a task into a column writes.
#[derive(Debug, PartialEq, Eq)]
pub struct Move {
    pub tags: Vec<String>,
    /// The new title, when the move changes it.
    pub title: Option<String>,
}

/// Why a move cannot be written.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MoveError {
    /// Leaving every column takes the keyword away, and it is the whole title.
    #[error("“{0}” is the whole title. Give the card a name before moving it out of its column.")]
    NothingLeft(String),
}

/// Moves a task into `target` (`None`: the catch-all column).
///
/// A first word in capitals that names no column is no keyword: it stays,
/// and the column's keyword goes in front of it. Replacing it
/// would delete a word the user wrote (`PV Anlage prüfen`). Under the `tags`
/// rule the title is left as it is.
pub fn move_to(
    rule: Rule,
    title: &str,
    tags: &[String],
    columns: &[String],
    target: Option<&str>,
) -> Result<Move, MoveError> {
    let tags = with_stage(tags, columns, target);
    if rule == Rule::Tags {
        return Ok(Move { tags, title: None });
    }
    let stage_word = rule.keyword(title, columns);
    let title = match (target.map(column_keyword), stage_word) {
        (Some(wanted), Some(word)) if wanted == word => None,
        (Some(wanted), Some(word)) => Some(title.replacen(word, &wanted, 1)),
        (Some(wanted), None) => Some(format!("{wanted} {}", title.trim_start())),
        (None, Some(word)) => {
            let rest = title.trim_start()[word.len()..].trim_start();
            if rest.is_empty() {
                return Err(MoveError::NothingLeft(word.to_owned()));
            }
            Some(rest.to_owned())
        }
        (None, None) => None,
    };
    Ok(Move { tags, title })
}

/// Renames a column on one task: the tag, and the title's keyword where it
/// named the old column (only under the `title` rule). `None` when the task
/// carries neither.
#[must_use]
pub fn rename(rule: Rule, title: &str, tags: &[String], from: &str, to: &str) -> Option<Move> {
    let word = rule
        .keyword(title, &[from.to_owned()])
        .filter(|word| same(word, from));
    let tagged = tags.iter().any(|tag| same(tag, from));
    if word.is_none() && !tagged {
        return None;
    }
    let tags = tags
        .iter()
        .map(|tag| {
            if same(tag, from) {
                to.to_owned()
            } else {
                tag.clone()
            }
        })
        .collect();
    let replacement = column_keyword(to);
    let title = word
        .filter(|word| *word != replacement)
        .map(|word| title.replacen(word, &replacement, 1));
    Some(Move { tags, title })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The tests written before there was a choice of rule are the `title`
    // rule's, unchanged: these shadow the three functions with it.
    fn resolve(title: &str, tags: &[String], columns: &[String]) -> Stage {
        super::resolve(Rule::Title, title, tags, columns)
    }

    fn move_to(
        title: &str,
        tags: &[String],
        columns: &[String],
        target: Option<&str>,
    ) -> Result<Move, MoveError> {
        super::move_to(Rule::Title, title, tags, columns, target)
    }

    fn rename(title: &str, tags: &[String], from: &str, to: &str) -> Option<Move> {
        super::rename(Rule::Title, title, tags, from, to)
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn columns() -> Vec<String> {
        strings(&["ANFRAGE", "ANGEBOT", "Termin"])
    }

    #[test]
    fn capitals_are_a_first_word_of_two_or_more_capital_letters() {
        assert_eq!(capitals("ANGEBOT Müller Weide"), Some("ANGEBOT"));
        assert_eq!(capitals("  PRÜFEN Linde"), Some("PRÜFEN"));
        assert_eq!(capitals("OK"), Some("OK"));
        assert_eq!(capitals("Angebot Müller"), None);
        assert_eq!(capitals("A Müller"), None);
        assert_eq!(capitals("ANGEBOT: Müller"), None);
        assert_eq!(capitals("A4 Papier"), None);
        assert_eq!(capitals("Müller ANGEBOT"), None);
        assert_eq!(capitals(""), None);
    }

    #[test]
    fn capitals_are_offered_as_a_column_from_three_letters_on() {
        assert_eq!(suggested_capitals("TÜV Auto"), Some("TÜV"));
        assert_eq!(suggested_capitals("RECHNUNG Schmidt"), Some("RECHNUNG"));
        assert_eq!(suggested_capitals("PV Anlage planen"), None);
        assert_eq!(suggested_capitals("OK"), None);
        assert_eq!(suggested_capitals("Rechnung Schmidt"), None);
        // Two letters are still a column when the user names one.
        assert!(is_column_name("PV"));
    }

    #[test]
    fn a_keyword_is_a_first_word_in_capitals_that_names_a_column() {
        let keyword = |title| Rule::Title.keyword(title, &columns());
        assert_eq!(keyword("ANGEBOT Müller Weide"), Some("ANGEBOT"));
        // The column is spelled "Termin"; its keyword is still in capitals.
        assert_eq!(keyword("TERMIN Müller"), Some("TERMIN"));
        assert_eq!(keyword("PV Anlage planen"), None);
        assert_eq!(keyword("TÜV Auto"), None);
        assert_eq!(keyword("Angebot Müller"), None);
    }

    #[test]
    fn rule_1_the_title_wins_and_the_tags_follow() {
        // Tagged for another column: the title decides, the other tag goes.
        let stage = resolve(
            "ANGEBOT Müller",
            &strings(&["Privat", "ANFRAGE"]),
            &columns(),
        );
        assert_eq!(stage.column.as_deref(), Some("ANGEBOT"));
        assert_eq!(stage.tags, Some(strings(&["Privat", "ANGEBOT"])));

        // Already in agreement: nothing to write.
        let stage = resolve(
            "ANGEBOT Müller",
            &strings(&["ANGEBOT", "Privat"]),
            &columns(),
        );
        assert_eq!(stage.column.as_deref(), Some("ANGEBOT"));
        assert_eq!(stage.tags, None);

        // No tags at all: the keyword becomes one.
        let stage = resolve("ANGEBOT Müller", &[], &columns());
        assert_eq!(stage.tags, Some(strings(&["ANGEBOT"])));
    }

    #[test]
    fn rule_1_tags_that_name_the_stage_already_keep_every_other_tag() {
        // "Privat" was a label on this card before it became a column.
        let columns = strings(&["ANFRAGE", "ANGEBOT", "Privat"]);
        let tags = strings(&["Privat", "ANGEBOT"]);
        let stage = resolve("ANGEBOT Müller", &tags, &columns);
        assert_eq!(stage.column.as_deref(), Some("ANGEBOT"));
        assert_eq!(stage.tags, None);

        // A retyped keyword is a move: every stage the card stood in goes.
        let stage = resolve("ANFRAGE Müller", &tags, &columns);
        assert_eq!(stage.column.as_deref(), Some("ANFRAGE"));
        assert_eq!(stage.tags, Some(strings(&["ANFRAGE"])));

        // Only the spelling is corrected, and a tag written twice is one.
        let tags = strings(&["Privat", "angebot", "Werkstatt", "ANGEBOT"]);
        let stage = resolve("ANGEBOT Müller", &tags, &columns);
        assert_eq!(
            stage.tags,
            Some(strings(&["Privat", "ANGEBOT", "Werkstatt"]))
        );
    }

    #[test]
    fn rule_1_writes_the_columns_spelling_and_matches_without_case() {
        let stage = resolve("TERMIN Müller", &strings(&["termin"]), &columns());
        assert_eq!(stage.column.as_deref(), Some("Termin"));
        assert_eq!(stage.tags, Some(strings(&["Termin"])));
        let stage = resolve("TERMIN Müller", &strings(&["Termin"]), &columns());
        assert_eq!(stage.tags, None);
    }

    #[test]
    fn capitals_that_name_no_column_are_no_keyword_and_the_tags_decide() {
        // An abbreviation in front, a column's tag behind: the tag places the
        // card, nothing is written, and no column's tag leaves it.
        for title in [
            "PV Anlage planen",
            "DHL Paket abholen",
            "TÜV Auto",
            "RECHNUNG Müller",
        ] {
            let stage = resolve(title, &strings(&["Privat", "ANGEBOT"]), &columns());
            assert_eq!(stage.column.as_deref(), Some("ANGEBOT"), "{title:?}");
            assert_eq!(stage.tags, None, "{title:?}");
        }
        // Without such a tag: the catch-all, and still nothing to write.
        let stage = resolve("ZZ davboard Probe", &[], &columns());
        assert_eq!(
            stage,
            Stage {
                column: None,
                tags: None
            }
        );
        // Once a column of that name exists, the word is its keyword.
        let with_pv = strings(&["ANFRAGE", "PV"]);
        let stage = resolve("PV Anlage planen", &strings(&["ANFRAGE"]), &with_pv);
        assert_eq!(stage.column.as_deref(), Some("PV"));
        assert_eq!(stage.tags, Some(strings(&["PV"])));
    }

    #[test]
    fn rule_2_without_a_keyword_the_first_column_tag_decides_and_nothing_is_written() {
        let stage = resolve(
            "Müller Weide",
            &strings(&["Privat", "termin", "ANGEBOT"]),
            &columns(),
        );
        assert_eq!(stage.column.as_deref(), Some("Termin"));
        assert_eq!(stage.tags, None);
    }

    #[test]
    fn rule_3_no_keyword_and_no_column_tag_is_the_catch_all() {
        let stage = resolve("Müller Weide", &strings(&["Privat"]), &columns());
        assert_eq!(
            stage,
            Stage {
                column: None,
                tags: None
            }
        );
    }

    #[test]
    fn a_column_is_one_word_of_letters() {
        assert!(is_column_name("ANGEBOT"));
        assert!(is_column_name("Termin"));
        assert!(is_column_name("Prüfen"));
        assert!(!is_column_name("In Arbeit"));
        assert!(!is_column_name("Phase2"));
        assert!(!is_column_name("A"));
        assert!(!is_column_name(""));
        assert_eq!(column_keyword("Termin"), "TERMIN");
    }

    /// What a move leaves behind must be what the rules read back: the card
    /// stands in the target without a further write.
    fn lands(moved: &Move, title: &str, target: Option<&str>) {
        let title = moved.title.as_deref().unwrap_or(title);
        let stage = resolve(title, &moved.tags, &columns());
        assert_eq!(stage.column.as_deref(), target, "{title:?}");
        assert_eq!(stage.tags, None, "{title:?}");
    }

    #[test]
    fn a_move_into_a_column_prepends_its_keyword_to_a_title_without_one() {
        let tags = strings(&["Privat"]);
        let moved = move_to("Müller Weide", &tags, &columns(), Some("ANGEBOT")).unwrap();
        assert_eq!(moved.title.as_deref(), Some("ANGEBOT Müller Weide"));
        assert_eq!(moved.tags, strings(&["ANGEBOT", "Privat"]));
        lands(&moved, "Müller Weide", Some("ANGEBOT"));

        // A column spelled in mixed case still gives a keyword in capitals.
        let moved = move_to("Müller Weide", &tags, &columns(), Some("Termin")).unwrap();
        assert_eq!(moved.title.as_deref(), Some("TERMIN Müller Weide"));
        assert_eq!(moved.tags, strings(&["Termin", "Privat"]));
        lands(&moved, "Müller Weide", Some("Termin"));
    }

    #[test]
    fn a_move_replaces_the_keyword_of_another_column() {
        let tags = strings(&["ANFRAGE"]);
        let title = "ANFRAGE Müller ANFRAGE";
        let moved = move_to(title, &tags, &columns(), Some("Termin")).unwrap();
        assert_eq!(moved.title.as_deref(), Some("TERMIN Müller ANFRAGE"));
        assert_eq!(moved.tags, strings(&["Termin"]));
        lands(&moved, title, Some("Termin"));

        // Tagged into the column already, by another client: only the title follows.
        let moved = move_to(
            "Müller",
            &strings(&["ANGEBOT"]),
            &columns(),
            Some("ANGEBOT"),
        )
        .unwrap();
        assert_eq!(moved.title.as_deref(), Some("ANGEBOT Müller"));
        // And where title and tag agree already there is nothing to write.
        let moved = move_to(
            "ANGEBOT Müller",
            &strings(&["ANGEBOT"]),
            &columns(),
            Some("ANGEBOT"),
        );
        assert_eq!(
            moved,
            Ok(Move {
                tags: strings(&["ANGEBOT"]),
                title: None
            })
        );
    }

    #[test]
    fn a_move_keeps_a_first_word_in_capitals_that_names_no_column() {
        let title = "PV Anlage prüfen";
        let moved = move_to(title, &strings(&["PV"]), &columns(), Some("ANGEBOT")).unwrap();
        assert_eq!(moved.title.as_deref(), Some("ANGEBOT PV Anlage prüfen"));
        assert_eq!(moved.tags, strings(&["ANGEBOT", "PV"]));
        lands(&moved, title, Some("ANGEBOT"));
    }

    #[test]
    fn a_move_out_of_every_column_takes_keyword_and_tag_away() {
        let tags = strings(&["ANFRAGE", "Privat"]);
        let moved = move_to("ANFRAGE Müller Weide", &tags, &columns(), None).unwrap();
        assert_eq!(moved.title.as_deref(), Some("Müller Weide"));
        assert_eq!(moved.tags, strings(&["Privat"]));
        lands(&moved, "ANFRAGE Müller Weide", None);

        // Without a keyword only the tag goes.
        let moved = move_to("Müller", &tags, &columns(), None).unwrap();
        assert_eq!(moved.title, None);
        assert_eq!(moved.tags, strings(&["Privat"]));

        // A title that is nothing but the keyword cannot lose it.
        assert_eq!(
            move_to("ANFRAGE", &tags, &columns(), None),
            Err(MoveError::NothingLeft("ANFRAGE".into()))
        );
    }

    #[test]
    fn renaming_a_column_moves_its_tag_and_its_keyword() {
        let renamed = rename(
            "ANGEBOT Müller",
            &strings(&["ANGEBOT", "Privat"]),
            "ANGEBOT",
            "OFFERTE",
        );
        assert_eq!(
            renamed,
            Some(Move {
                tags: strings(&["OFFERTE", "Privat"]),
                title: Some("OFFERTE Müller".into())
            })
        );
        let renamed = rename("Müller", &strings(&["angebot"]), "ANGEBOT", "OFFERTE").unwrap();
        assert_eq!(renamed.tags, strings(&["OFFERTE"]));
        assert_eq!(renamed.title, None);
        assert_eq!(
            rename("TERMIN Müller", &strings(&["Termin"]), "ANGEBOT", "OFFERTE"),
            None
        );
    }

    // ── The `tags` rule ─────────────────────────────────────────────────

    #[test]
    fn the_rule_reads_title_when_the_settings_name_none_and_spells_itself_in_lowercase() {
        assert_eq!(Rule::default(), Rule::Title);
        assert_eq!(serde_json::to_string(&Rule::Tags).unwrap(), r#""tags""#);
        assert_eq!(
            serde_json::from_str::<Rule>(r#""title""#).unwrap(),
            Rule::Title
        );
        assert_eq!(Rule::Tags.name(), "tags");
        assert_eq!(
            Rule::Title.keyword("ANGEBOT Müller", &columns()),
            Some("ANGEBOT")
        );
        assert_eq!(Rule::Tags.keyword("ANGEBOT Müller", &columns()), None);
    }

    #[test]
    fn under_tags_the_title_is_never_read_for_a_stage() {
        // A keyword that names a column, with no tag: the catch-all.
        let stage = super::resolve(Rule::Tags, "ANGEBOT Müller", &[], &columns());
        assert_eq!(
            stage,
            Stage {
                column: None,
                tags: None
            }
        );
        // A keyword against the tag: the tag decides, and nothing is mirrored.
        let tags = strings(&["Privat", "ANFRAGE"]);
        let stage = super::resolve(Rule::Tags, "ANGEBOT Müller", &tags, &columns());
        assert_eq!(stage.column.as_deref(), Some("ANFRAGE"));
        assert_eq!(stage.tags, None);
    }

    #[test]
    fn under_tags_the_first_column_in_column_order_decides_without_regard_to_case() {
        let tags = strings(&["termin", "Privat", "angebot"]);
        let stage = super::resolve(Rule::Tags, "Müller", &tags, &columns());
        assert_eq!(stage.column.as_deref(), Some("ANGEBOT"));
        assert_eq!(stage.tags, None);
        let stage = super::resolve(Rule::Tags, "Müller", &strings(&["Privat"]), &columns());
        assert_eq!(stage.column, None);
    }

    #[test]
    fn under_tags_a_move_changes_the_tags_and_never_the_title() {
        let lands = |moved: &Move, target: Option<&str>| {
            let stage = super::resolve(Rule::Tags, "any", &moved.tags, &columns());
            assert_eq!(stage.column.as_deref(), target);
        };
        let tags = strings(&["ANFRAGE", "Privat"]);
        for title in ["ANFRAGE Müller", "Müller Weide", "PV Anlage", "ANFRAGE"] {
            let moved = super::move_to(Rule::Tags, title, &tags, &columns(), Some("Termin"));
            let moved = moved.unwrap();
            assert_eq!(moved.title, None, "{title:?}");
            assert_eq!(moved.tags, strings(&["Termin", "Privat"]));
            lands(&moved, Some("Termin"));

            // Out of every column, even a title that is only a capital word.
            let moved = super::move_to(Rule::Tags, title, &tags, &columns(), None).unwrap();
            assert_eq!(moved.title, None, "{title:?}");
            assert_eq!(moved.tags, strings(&["Privat"]));
            lands(&moved, None);
        }
    }

    #[test]
    fn under_tags_a_rename_moves_the_tag_and_leaves_the_title() {
        let renamed = super::rename(
            Rule::Tags,
            "ANGEBOT Müller",
            &strings(&["ANGEBOT", "Privat"]),
            "ANGEBOT",
            "OFFERTE",
        );
        assert_eq!(
            renamed,
            Some(Move {
                tags: strings(&["OFFERTE", "Privat"]),
                title: None
            })
        );
        // A keyword alone, without the tag, is no reason to write.
        assert_eq!(
            super::rename(Rule::Tags, "ANGEBOT Müller", &[], "ANGEBOT", "OFFERTE"),
            None
        );
    }
}
