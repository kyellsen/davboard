//! The stage rules: which column a task stands in, and what a move writes.
//!
//! A column is a tag. The title can name the stage too, as its first word in
//! capitals (`ANGEBOT Müller Weide`) — the one carrier every client shows and
//! edits, Apple Reminders included. Where both speak, the title wins:
//!
//! 1. A title that starts with a keyword: that word is the stage. The tags are
//!    made to contain it and to drop every other column's tag.
//! 2. Otherwise the first tag that is a column decides.
//! 3. Otherwise the task stands in the catch-all column.
//!
//! A move sets the tag and, only where the title already carried a keyword,
//! replaces that keyword with the new column's. A keyword is never removed
//! and never added. Tags and columns compare without regard to case; what is
//! written is the column's own spelling.

/// The stage keyword of a title: its first word, when that word is at least
/// two letters and all of them upper case.
#[must_use]
pub fn keyword(title: &str) -> Option<&str> {
    let word = title.split_whitespace().next()?;
    let letters = word.chars().count();
    (letters >= 2 && word.chars().all(|c| c.is_alphabetic() && c.is_uppercase())).then_some(word)
}

/// The keyword a column gives a title: its name in capitals, when the name is
/// one word of letters.
#[must_use]
pub fn column_keyword(column: &str) -> Option<String> {
    let upper = column.to_uppercase();
    (keyword(&upper) == Some(upper.as_str()) && !column.contains(char::is_whitespace))
        .then_some(upper)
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

/// Applies the three rules to a task's title and tags.
#[must_use]
pub fn resolve(title: &str, tags: &[String], columns: &[String]) -> Stage {
    let Some(word) = keyword(title) else {
        let column = tags.iter().find_map(|tag| column_of(columns, tag)).cloned();
        return Stage { column, tags: None };
    };
    let column = column_of(columns, word).cloned();
    let stage_tag = column.clone().unwrap_or_else(|| word.to_owned());
    let wanted = with_stage(tags, columns, Some(&stage_tag));
    Stage {
        column,
        tags: (wanted != tags).then_some(wanted),
    }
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
    /// The new title, when the old one carried a keyword that is replaced.
    pub title: Option<String>,
}

/// Why a move cannot be written without breaking a rule.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MoveError {
    /// The title's keyword would have to go, and the tool never removes one.
    #[error(
        "“{0}” starts the title as its stage, and this column has no keyword to put in its place. \
         Edit the title to move the card here."
    )]
    KeywordWouldBeLost(String),
}

/// Moves a task into `target` (`None`: the catch-all column).
pub fn move_to(
    title: &str,
    tags: &[String],
    columns: &[String],
    target: Option<&str>,
) -> Result<Move, MoveError> {
    let tags = with_stage(tags, columns, target);
    let Some(word) = keyword(title) else {
        return Ok(Move { tags, title: None });
    };
    let replacement = target
        .and_then(column_keyword)
        .ok_or_else(|| MoveError::KeywordWouldBeLost(word.to_owned()))?;
    let title = (replacement != word).then(|| title.replacen(word, &replacement, 1));
    Ok(Move { tags, title })
}

/// Renames a column on one task: the tag, and the title's keyword where it
/// named the old column. `None` when the task carries neither.
#[must_use]
pub fn rename(title: &str, tags: &[String], from: &str, to: &str) -> Option<Move> {
    let word = keyword(title).filter(|word| same(word, from));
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
    let title = match (word, column_keyword(to)) {
        (Some(word), Some(replacement)) if replacement != word => {
            Some(title.replacen(word, &replacement, 1))
        }
        _ => None,
    };
    Some(Move { tags, title })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn columns() -> Vec<String> {
        strings(&["ANFRAGE", "ANGEBOT", "Termin", "In Arbeit"])
    }

    #[test]
    fn a_keyword_is_a_first_word_of_two_or_more_capital_letters() {
        assert_eq!(keyword("ANGEBOT Müller Weide"), Some("ANGEBOT"));
        assert_eq!(keyword("  PRÜFEN Linde"), Some("PRÜFEN"));
        assert_eq!(keyword("OK"), Some("OK"));
        assert_eq!(keyword("Angebot Müller"), None);
        assert_eq!(keyword("A Müller"), None);
        assert_eq!(keyword("ANGEBOT: Müller"), None);
        assert_eq!(keyword("A4 Papier"), None);
        assert_eq!(keyword("Müller ANGEBOT"), None);
        assert_eq!(keyword(""), None);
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
    fn rule_1_writes_the_columns_spelling_and_matches_without_case() {
        let stage = resolve("TERMIN Müller", &strings(&["termin"]), &columns());
        assert_eq!(stage.column.as_deref(), Some("Termin"));
        assert_eq!(stage.tags, Some(strings(&["Termin"])));
        let stage = resolve("TERMIN Müller", &strings(&["Termin"]), &columns());
        assert_eq!(stage.tags, None);
    }

    #[test]
    fn rule_1_a_keyword_without_a_column_is_tagged_and_waits_in_the_catch_all() {
        let stage = resolve("RECHNUNG Müller", &strings(&["ANGEBOT"]), &columns());
        assert_eq!(stage.column, None);
        assert_eq!(stage.tags, Some(strings(&["RECHNUNG"])));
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
    fn a_move_sets_the_tag_and_leaves_a_title_without_keyword_alone() {
        let moved = move_to(
            "Müller Weide",
            &strings(&["Privat", "ANFRAGE"]),
            &columns(),
            Some("ANGEBOT"),
        );
        assert_eq!(
            moved,
            Ok(Move {
                tags: strings(&["Privat", "ANGEBOT"]),
                title: None
            })
        );
    }

    #[test]
    fn a_move_replaces_a_keyword_the_title_already_carried() {
        let moved = move_to(
            "ANFRAGE Müller ANFRAGE",
            &strings(&["ANFRAGE"]),
            &columns(),
            Some("Termin"),
        );
        assert_eq!(
            moved,
            Ok(Move {
                tags: strings(&["Termin"]),
                title: Some("TERMIN Müller ANFRAGE".into())
            })
        );
        // The result satisfies rule 1 without a further write.
        let stage = resolve("TERMIN Müller ANFRAGE", &strings(&["Termin"]), &columns());
        assert_eq!(
            stage,
            Stage {
                column: Some("Termin".into()),
                tags: None
            }
        );
    }

    #[test]
    fn a_move_never_removes_a_keyword() {
        let lost = Err(MoveError::KeywordWouldBeLost("ANFRAGE".into()));
        // The catch-all has no keyword, and neither has a column of two words.
        assert_eq!(
            move_to("ANFRAGE Müller", &strings(&["ANFRAGE"]), &columns(), None),
            lost
        );
        assert_eq!(
            move_to(
                "ANFRAGE Müller",
                &strings(&["ANFRAGE"]),
                &columns(),
                Some("In Arbeit")
            ),
            lost
        );
        // Without a keyword both moves are plain tag changes.
        let moved = move_to("Müller", &strings(&["ANFRAGE", "Privat"]), &columns(), None).unwrap();
        assert_eq!(moved.tags, strings(&["Privat"]));
        let moved = move_to(
            "Müller",
            &strings(&["ANFRAGE"]),
            &columns(),
            Some("In Arbeit"),
        )
        .unwrap();
        assert_eq!(moved.tags, strings(&["In Arbeit"]));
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
}
