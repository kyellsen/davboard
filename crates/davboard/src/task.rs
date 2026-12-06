//! A task as the board shows it, and the changes the board may make to one.
//!
//! The properties written here are the only ones the tool owns: `SUMMARY`,
//! `DESCRIPTION`, `DUE`, `STATUS` with `COMPLETED` and `PERCENT-COMPLETE`,
//! `CATEGORIES`, `CONTACT`, `X-APPLE-SORT-ORDER`, and the bookkeeping stamps
//! `LAST-MODIFIED` and `DTSTAMP` that every writer owes. `DTSTART` follows
//! `DUE` only where it was its copy, which is how Apple Reminders writes it.

use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use serde::{Deserialize, Serialize};

use crate::ical::{self, Item};

/// The manual order of a task among its siblings. Apple Reminders introduced
/// it, Nextcloud Tasks and Tasks.org read and write it, smaller comes first.
pub const SORT_ORDER: &str = "X-APPLE-SORT-ORDER";

/// Who a task is about: a `CONTACT` line (RFC 5545, 3.8.4.2). Its text is
/// the name, and its `ALTREP` parameter the address of the vCard in an
/// address book — the standard's own way to point at one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContactRef {
    pub name: String,
    /// The vCard's address; empty for a contact another client wrote as
    /// text alone.
    #[serde(default)]
    pub href: String,
}

/// What the board shows of a task.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Task {
    pub uid: String,
    pub title: String,
    pub note: String,
    /// `YYYY-MM-DD` for a day, `…THH:MM:SSZ` for an instant, `…THH:MM:SS`
    /// for a wall-clock time without a zone the machine knows.
    pub due: Option<String>,
    /// The task is closed: completed, or cancelled. Either way it stands
    /// with the completed ones, a load writes nothing to it, and reopening
    /// makes it open.
    pub completed: bool,
    /// It was closed as cancelled (`STATUS:CANCELLED`), not completed.
    pub cancelled: bool,
    /// The task repeats: it carries a rule or dates of its own for that, or
    /// single dates of it were changed. The board shows its series and
    /// never completes it (`BoardError::Repeating`).
    pub repeats: bool,
    pub tags: Vec<String>,
    /// The people the task is about, in the order they were linked.
    pub contacts: Vec<ContactRef>,
    pub sort: i64,
    /// When the task last changed, `YYYY-MM-DDTHH:MM:SSZ`; empty where the
    /// item carries no stamp.
    pub modified: String,
}

/// A change to a task; a field left out stays as it is.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Changes {
    pub title: Option<String>,
    /// The empty string removes the note.
    pub note: Option<String>,
    /// `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM[:SS]Z`, or the empty string for none.
    pub due: Option<String>,
    pub tags: Option<Vec<String>>,
    /// All of the task's contacts; an empty list unlinks every one.
    pub contacts: Option<Vec<ContactRef>>,
    pub completed: Option<bool>,
    pub sort: Option<i64>,
}

/// A change the board refuses, with the sentence the user reads.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct Invalid(pub String);

/// The current instant as an iCalendar UTC date-time.
#[must_use]
pub fn now() -> String {
    Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string()
}

impl Task {
    /// Reads the board's view of an item.
    #[must_use]
    pub fn read(item: &Item) -> Task {
        let text = |name: &str| {
            item.first(name)
                .map_or_default(|(_, value)| ical::unescape(&value))
        };
        let tags = item
            .all("CATEGORIES")
            .iter()
            .flat_map(|line| ical::split_list(line.split_once(':').map_or("", |(_, v)| v)))
            .fold(Vec::new(), |mut tags: Vec<String>, tag| {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
                tags
            });
        let status = item.first("STATUS").map(|(_, value)| value);
        let cancelled = status.as_deref() == Some("CANCELLED");
        Task {
            uid: text("UID"),
            title: text("SUMMARY"),
            note: text("DESCRIPTION"),
            due: item
                .first("DUE")
                .and_then(|(params, value)| read_due(&params, &value)),
            completed: cancelled
                || status.as_deref() == Some("COMPLETED")
                || item.first("COMPLETED").is_some(),
            cancelled,
            repeats: item.repeats(),
            tags,
            contacts: item
                .all("CONTACT")
                .iter()
                .map(|line| {
                    let prop = ical::split(line);
                    ContactRef {
                        name: ical::unescape(prop.value),
                        href: ical::param(prop.params, "ALTREP").unwrap_or_default(),
                    }
                })
                .collect(),
            sort: sort_order(item),
            modified: ["LAST-MODIFIED", "DTSTAMP", "CREATED"]
                .iter()
                .find_map(|name| item.first(name))
                .map_or_default(|(_, value)| extended(&value)),
        }
    }
}

/// A UTC stamp `YYYYMMDDTHHMMSSZ` in the extended form the API speaks; any
/// other value as it is.
fn extended(stamp: &str) -> String {
    let b = stamp.as_bytes();
    let shaped = b.len() == 16
        && b[8] == b'T'
        && b[15] == b'Z'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 8 || i == 15 || c.is_ascii_digit());
    if !shaped {
        return stamp.to_owned();
    }
    format!(
        "{}-{}-{}T{}:{}:{}Z",
        &stamp[..4],
        &stamp[4..6],
        &stamp[6..8],
        &stamp[9..11],
        &stamp[11..13],
        &stamp[13..15]
    )
}

/// The stored manual order, or Nextcloud's default for an item without one:
/// the seconds from 2001-01-01 to its creation.
fn sort_order(item: &Item) -> i64 {
    if let Some(order) = item
        .first(SORT_ORDER)
        .and_then(|(_, value)| value.trim().parse().ok())
    {
        return order;
    }
    item.first("CREATED")
        .and_then(|(_, value)| default_sort(&value))
        .unwrap_or(0)
}

/// Seconds between 2001-01-01T00:00:00Z and an iCalendar UTC date-time.
#[must_use]
pub fn default_sort(stamp: &str) -> Option<i64> {
    const APPLE_EPOCH: i64 = 978_307_200;
    let stamp = stamp.trim_end_matches('Z');
    let created = DateTime::strptime("%Y%m%dT%H%M%S", stamp).ok()?;
    let seconds = TimeZone::UTC.to_timestamp(created).ok()?.as_second();
    Some(seconds - APPLE_EPOCH)
}

/// A `DUE` or `DTSTART` value as the API speaks it: a day, an instant in UTC,
/// or a wall-clock time whose zone this machine does not know.
pub(crate) fn read_due(params: &str, value: &str) -> Option<String> {
    let digits = |from: usize, to: usize| value.get(from..to).filter(|s| is_digits(s));
    let day = format!("{}-{}-{}", digits(0, 4)?, digits(4, 6)?, digits(6, 8)?);
    if value.len() == 8 {
        return Some(day);
    }
    let time = format!("{}:{}:{}", digits(9, 11)?, digits(11, 13)?, digits(13, 15)?);
    if value.ends_with('Z') {
        return Some(format!("{day}T{time}Z"));
    }
    let zone = params
        .split(';')
        .find_map(|param| param.strip_prefix("TZID="))
        .and_then(|tzid| TimeZone::get(tzid.trim_matches('"')).ok());
    let instant = zone.and_then(|zone| {
        let local = DateTime::strptime("%Y%m%dT%H%M%S", value).ok()?;
        zone.to_timestamp(local).ok()
    });
    Some(match instant {
        Some(instant) => instant.strftime("%Y-%m-%dT%H:%M:%SZ").to_string(),
        None => format!("{day}T{time}"),
    })
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Turns the API's due value into `(params, value)` of a `DUE` line.
pub(crate) fn write_due(due: &str) -> Result<(&'static str, String), Invalid> {
    let invalid = || Invalid(format!("not a due date: {due}"));
    let bytes = due.as_bytes();
    let shaped = |pattern: &str| {
        bytes.len() == pattern.len()
            && bytes.iter().zip(pattern.bytes()).all(|(b, p)| match p {
                b'9' => b.is_ascii_digit(),
                other => *b == other,
            })
    };
    let day = || due[..10].replace('-', "");
    if shaped("9999-99-99") {
        return Ok(("VALUE=DATE", day()));
    }
    let seconds = if shaped("9999-99-99T99:99Z") {
        "00"
    } else if shaped("9999-99-99T99:99:99Z") {
        &due[17..19]
    } else {
        return Err(invalid());
    };
    Ok((
        "",
        format!("{}T{}{}{seconds}Z", day(), &due[11..13], &due[14..16]),
    ))
}

/// A contact as `(params, value)` of a `CONTACT` line.
fn contact_line(contact: &ContactRef) -> Result<(String, String), Invalid> {
    let name = contact.name.trim();
    if name.is_empty() {
        return Err(Invalid("a contact needs a name".into()));
    }
    let href = contact.href.trim();
    if href.is_empty() {
        return Ok((String::new(), ical::escape(name)));
    }
    // The address stands between quotes in the parameter, and a parameter
    // value holds no quote and no control character (RFC 5545, 3.1).
    let web = href.starts_with("https://") || href.starts_with("http://");
    if !web || href.chars().any(|c| c == '"' || c.is_control()) {
        return Err(Invalid(format!("not the address of a contact: {href}")));
    }
    Ok((format!("ALTREP=\"{href}\""), ical::escape(name)))
}

/// Sets the text property `name` to `value`, keeping the parameters of the
/// line it replaces: all of them where the value stays — the line is then
/// left as received — and all but `ALTREP` where it changes. `LANGUAGE` and
/// any parameter the board does not know go on describing the line;
/// `ALTREP` points at another form of the old value (RFC 5545, 3.2.1) and
/// would contradict the new one.
fn set_text(item: &mut Item, name: &str, value: &str) {
    let params = match item.first(name) {
        Some((params, old)) if old == value => params,
        Some((params, _)) => ical::without_param(&params, "ALTREP"),
        None => String::new(),
    };
    item.set(name, &params, value);
}

/// Applies `changes` to `item`; true when the item differs afterwards.
pub fn apply(item: &mut Item, changes: &Changes, now: &str) -> Result<bool, Invalid> {
    let before = item.logical_lines();
    if let Some(title) = &changes.title {
        let title = title.trim();
        if title.is_empty() {
            return Err(Invalid("a task needs a title".into()));
        }
        set_text(item, "SUMMARY", &ical::escape(title));
    }
    if let Some(note) = &changes.note {
        if note.trim().is_empty() {
            item.remove("DESCRIPTION");
        } else {
            set_text(item, "DESCRIPTION", &ical::escape(note.trim_end()));
        }
    }
    if let Some(due) = &changes.due {
        let old = item.first("DUE");
        let start_mirrors_due = old.is_some() && item.first("DTSTART") == old;
        if due.is_empty() {
            item.remove("DUE");
            if start_mirrors_due {
                item.remove("DTSTART");
            }
        } else {
            let (params, value) = write_due(due)?;
            item.set("DUE", params, &value);
            if start_mirrors_due {
                item.set("DTSTART", params, &value);
            }
        }
    }
    if let Some(tags) = &changes.tags {
        let tags: Vec<String> = tags
            .iter()
            .map(|tag| tag.trim())
            .filter(|tag| !tag.is_empty())
            .map(ical::escape)
            .collect();
        if tags.is_empty() {
            item.remove("CATEGORIES");
        } else {
            set_text(item, "CATEGORIES", &tags.join(","));
        }
    }
    if let Some(contacts) = &changes.contacts {
        let lines = contacts
            .iter()
            .map(contact_line)
            .collect::<Result<Vec<_>, _>>()?;
        item.set_all("CONTACT", &lines);
    }
    if let Some(completed) = changes.completed {
        let was = Task::read(item).completed;
        if completed && !was {
            item.set("STATUS", "", "COMPLETED");
            item.set("COMPLETED", "", now);
            item.set("PERCENT-COMPLETE", "", "100");
        } else if !completed && was {
            item.set("STATUS", "", "NEEDS-ACTION");
            item.remove("COMPLETED");
            item.remove("PERCENT-COMPLETE");
        }
    }
    if let Some(sort) = changes.sort {
        item.set(SORT_ORDER, "", &sort.to_string());
    }
    let changed = item.logical_lines() != before;
    if changed {
        item.set("LAST-MODIFIED", "", now);
        item.set("DTSTAMP", "", now);
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "20261205T120000Z";

    fn apple() -> Item {
        Item::parse(include_str!("../tests/data/apple_reminder.ics")).unwrap()
    }

    fn todo(body: &str) -> Item {
        Item::parse(&format!(
            "BEGIN:VCALENDAR\nBEGIN:VTODO\n{body}\nEND:VTODO\nEND:VCALENDAR\n"
        ))
        .unwrap()
    }

    #[test]
    fn reads_what_the_board_shows() {
        let task = Task::read(&apple());
        assert_eq!(task.uid, "5B8C0A52-7C1E-4C5A-9B0E-3F2A1D6E7F90");
        assert_eq!(task.title, "ANGEBOT Müller Weide");
        assert!(
            task.note
                .starts_with("Zufahrt über den Hof, Schlüssel bei Nachbarin; zwei")
        );
        assert!(task.note.contains('\n'));
        assert_eq!(task.tags, ["ANGEBOT", "Privat"]);
        assert_eq!(task.sort, 786_528_900);
        assert!(!task.completed);
        // The Apple item carries an RRULE.
        assert!(task.repeats);
        assert!(!Task::read(&todo("UID:1")).repeats);
        // 09:00 in Berlin in December is 08:00 UTC.
        assert_eq!(task.due.as_deref(), Some("2026-12-10T08:00:00Z"));
    }

    #[test]
    fn due_reads_a_day_an_instant_and_an_unknown_zone() {
        let due = |line: &str| Task::read(&todo(line)).due;
        assert_eq!(
            due("DUE;VALUE=DATE:20261210").as_deref(),
            Some("2026-12-10")
        );
        assert_eq!(
            due("DUE:20261210T080000Z").as_deref(),
            Some("2026-12-10T08:00:00Z")
        );
        assert_eq!(
            due("DUE:20261210T090000").as_deref(),
            Some("2026-12-10T09:00:00")
        );
        assert_eq!(
            due("DUE;TZID=Customized Time Zone:20261210T090000").as_deref(),
            Some("2026-12-10T09:00:00")
        );
        assert_eq!(due("DUE:garbage"), None);
        assert_eq!(due("UID:1"), None);
    }

    #[test]
    fn a_task_without_a_stored_order_sorts_by_its_creation_like_nextcloud() {
        let task = Task::read(&todo("CREATED:20010101T000100Z"));
        assert_eq!(task.sort, 60);
        assert_eq!(Task::read(&todo("UID:1")).sort, 0);
    }

    #[test]
    fn categories_on_several_lines_are_one_list() {
        let task = Task::read(&todo("CATEGORIES:A,B\nCATEGORIES:B,C\\, D"));
        assert_eq!(task.tags, ["A", "B", "C, D"]);
    }

    #[test]
    fn a_change_stamps_the_item_and_no_change_does_not() {
        let mut item = apple();
        let same = Changes {
            title: Some("ANGEBOT Müller Weide".into()),
            tags: Some(vec!["ANGEBOT".into(), "Privat".into()]),
            completed: Some(false),
            ..Changes::default()
        };
        assert_eq!(apply(&mut item, &same, NOW), Ok(false));
        assert_eq!(item, apple());

        let other = Changes {
            title: Some("TERMIN Müller Weide".into()),
            ..Changes::default()
        };
        assert_eq!(apply(&mut item, &other, NOW), Ok(true));
        assert_eq!(item.first("LAST-MODIFIED").unwrap().1, NOW);
        assert_eq!(item.first("DTSTAMP").unwrap().1, NOW);
        assert_eq!(item.first("SEQUENCE").unwrap().1, "3");
    }

    #[test]
    fn completing_and_reopening_write_the_three_completion_properties() {
        let mut item = apple();
        let done = Changes {
            completed: Some(true),
            ..Changes::default()
        };
        apply(&mut item, &done, NOW).unwrap();
        assert!(Task::read(&item).completed);
        assert_eq!(item.first("STATUS").unwrap().1, "COMPLETED");
        assert_eq!(item.first("COMPLETED").unwrap().1, NOW);
        assert_eq!(item.first("PERCENT-COMPLETE").unwrap().1, "100");

        let reopen = Changes {
            completed: Some(false),
            ..Changes::default()
        };
        apply(&mut item, &reopen, NOW).unwrap();
        assert!(!Task::read(&item).completed);
        assert_eq!(item.first("STATUS").unwrap().1, "NEEDS-ACTION");
        assert_eq!(item.first("COMPLETED"), None);
        assert_eq!(item.first("PERCENT-COMPLETE"), None);
    }

    #[test]
    fn a_cancelled_task_is_closed_and_reopens_like_a_completed_one() {
        let mut item = todo("UID:1\nSUMMARY:Linde fällen\nSTATUS:CANCELLED");
        let task = Task::read(&item);
        assert!(task.completed && task.cancelled);
        assert!(!Task::read(&todo("UID:1\nSTATUS:COMPLETED")).cancelled);
        assert!(!Task::read(&todo("UID:1\nSTATUS:NEEDS-ACTION")).completed);

        // Completing it changes nothing: it is closed already.
        let done = Changes {
            completed: Some(true),
            ..Changes::default()
        };
        assert_eq!(apply(&mut item, &done, NOW), Ok(false));
        let reopen = Changes {
            completed: Some(false),
            ..Changes::default()
        };
        assert_eq!(apply(&mut item, &reopen, NOW), Ok(true));
        assert_eq!(item.first("STATUS").unwrap().1, "NEEDS-ACTION");
        let task = Task::read(&item);
        assert!(!task.completed && !task.cancelled);
    }

    #[test]
    fn a_start_that_copied_the_due_date_follows_it_and_any_other_stays() {
        // Apple Reminders writes DTSTART as a copy of DUE.
        let mut item = apple();
        let day = Changes {
            due: Some("2026-12-24".into()),
            ..Changes::default()
        };
        apply(&mut item, &day, NOW).unwrap();
        assert_eq!(item.all("DUE"), ["DUE;VALUE=DATE:20261224"]);
        assert_eq!(item.all("DTSTART"), ["DTSTART;VALUE=DATE:20261224"]);

        let mut own_start = todo("DTSTART:20261201T080000Z\nDUE:20261210T080000Z");
        let instant = Changes {
            due: Some("2026-12-24T07:30Z".into()),
            ..Changes::default()
        };
        apply(&mut own_start, &instant, NOW).unwrap();
        assert_eq!(own_start.all("DUE"), ["DUE:20261224T073000Z"]);
        assert_eq!(own_start.all("DTSTART"), ["DTSTART:20261201T080000Z"]);

        let none = Changes {
            due: Some(String::new()),
            ..Changes::default()
        };
        apply(&mut item, &none, NOW).unwrap();
        assert_eq!(item.first("DUE"), None);
        assert_eq!(item.first("DTSTART"), None);
    }

    #[test]
    fn refuses_an_empty_title_and_a_malformed_due_date() {
        let mut item = apple();
        let blank = Changes {
            title: Some("  ".into()),
            ..Changes::default()
        };
        assert!(apply(&mut item, &blank, NOW).is_err());
        let bad = Changes {
            due: Some("10.12.2026".into()),
            ..Changes::default()
        };
        assert!(apply(&mut item, &bad, NOW).is_err());
        assert_eq!(item, apple());
    }

    #[test]
    fn tags_and_notes_are_escaped_and_emptied() {
        let mut item = todo("UID:1\nCATEGORIES:A\nDESCRIPTION:x");
        let changes = Changes {
            note: Some("a, b; c\nd".into()),
            tags: Some(vec!["Müller, Hans".into(), " ".into(), "B".into()]),
            ..Changes::default()
        };
        apply(&mut item, &changes, NOW).unwrap();
        assert_eq!(item.all("DESCRIPTION"), ["DESCRIPTION:a\\, b\\; c\\nd"]);
        assert_eq!(item.all("CATEGORIES"), ["CATEGORIES:Müller\\, Hans,B"]);
        let task = Task::read(&item);
        assert_eq!(task.note, "a, b; c\nd");
        assert_eq!(task.tags, ["Müller, Hans", "B"]);

        let clear = Changes {
            note: Some(String::new()),
            tags: Some(vec![]),
            ..Changes::default()
        };
        apply(&mut item, &clear, NOW).unwrap();
        assert_eq!(item.first("DESCRIPTION"), None);
        assert_eq!(item.first("CATEGORIES"), None);
    }

    #[test]
    fn contacts_are_contact_lines_with_the_vcard_as_altrep() {
        let mut item = todo("UID:1\nSUMMARY:x\nCONTACT:Jim Dolittle\\, ABC Industries");
        // A contact another client wrote as text is shown, without an address.
        assert_eq!(
            Task::read(&item).contacts,
            [ContactRef {
                name: "Jim Dolittle, ABC Industries".into(),
                href: String::new(),
            }]
        );

        let kim = ContactRef {
            name: "Kim Petersen; Hof".into(),
            href: "https://dav.example.org/books/kim/a%20b.vcf".into(),
        };
        let linked = Changes {
            contacts: Some(vec![kim.clone()]),
            ..Changes::default()
        };
        assert!(apply(&mut item, &linked, NOW).unwrap());
        assert_eq!(
            item.all("CONTACT"),
            ["CONTACT;ALTREP=\"https://dav.example.org/books/kim/a%20b.vcf\":Kim Petersen\\; Hof"]
        );
        assert_eq!(Task::read(&item).contacts, [kim]);
        // The same list again changes nothing, stamps included.
        assert!(!apply(&mut item, &linked, "20270101T000000Z").unwrap());

        let none = Changes {
            contacts: Some(Vec::new()),
            ..Changes::default()
        };
        assert!(apply(&mut item, &none, NOW).unwrap());
        assert_eq!(item.all("CONTACT"), Vec::<String>::new());
    }

    /// Applies `changes` to a task of these lines; its own lines afterwards.
    fn written(body: &str, changes: &Changes) -> Vec<String> {
        let mut item = todo(body);
        apply(&mut item, changes, NOW).unwrap();
        item.logical_lines()
    }

    #[test]
    fn a_text_line_the_board_rewrites_keeps_its_language_and_unknown_parameters() {
        let title = Changes {
            title: Some("Linde fällen".into()),
            ..Changes::default()
        };
        let lines = written(
            "UID:1\nSUMMARY;LANGUAGE=de;X-FOO=\"a;b\":Linde prüfen",
            &title,
        );
        assert!(lines.contains(&"SUMMARY;LANGUAGE=de;X-FOO=\"a;b\":Linde fällen".to_owned()));

        let note = Changes {
            note: Some("Hund an der Leine".into()),
            ..Changes::default()
        };
        let lines = written("UID:1\nDESCRIPTION;X-ORIGIN=phone;LANGUAGE=de:Hund", &note);
        assert!(
            lines.contains(&"DESCRIPTION;X-ORIGIN=phone;LANGUAGE=de:Hund an der Leine".to_owned())
        );

        let tags = Changes {
            tags: Some(vec!["ANGEBOT".into(), "Garten".into()]),
            ..Changes::default()
        };
        let lines = written("UID:1\nCATEGORIES;LANGUAGE=de:ANFRAGE,Garten", &tags);
        assert!(lines.contains(&"CATEGORIES;LANGUAGE=de:ANGEBOT,Garten".to_owned()));
    }

    #[test]
    fn an_altrep_goes_with_the_value_it_was_another_form_of() {
        let note = Changes {
            note: Some("Neue Notiz".into()),
            ..Changes::default()
        };
        let lines = written(
            "UID:1\nDESCRIPTION;ALTREP=\"cid:part1@example.org\";LANGUAGE=de:Alte Notiz",
            &note,
        );
        assert!(lines.contains(&"DESCRIPTION;LANGUAGE=de:Neue Notiz".to_owned()));
        let title = Changes {
            title: Some("Neu".into()),
            ..Changes::default()
        };
        let lines = written(
            "UID:1\nSUMMARY;ALTREP=\"https://example.org/a\":Alt",
            &title,
        );
        assert!(lines.contains(&"SUMMARY:Neu".to_owned()));
    }

    #[test]
    fn a_text_line_set_to_the_value_it_has_stays_as_it_was_parameters_and_all() {
        let body = "UID:1\nSUMMARY;LANGUAGE=de;ALTREP=\"cid:x\":Linde\n\
                    DESCRIPTION;ALTREP=\"cid:y\":Hund\nCATEGORIES;X-A=1:ANFRAGE";
        let mut item = todo(body);
        let same = Changes {
            title: Some("Linde".into()),
            note: Some("Hund".into()),
            tags: Some(vec!["ANFRAGE".into()]),
            ..Changes::default()
        };
        assert_eq!(apply(&mut item, &same, NOW), Ok(false));
        assert_eq!(item, todo(body));
    }

    #[test]
    fn a_due_date_is_written_as_the_board_writes_it_and_its_time_zone_stays() {
        // Decided (ARCHITECTURE.md §3): a date, or a UTC date-time. The
        // VTIMEZONE the old value named stays where it is, unused.
        let mut item = apple();
        let instant = Changes {
            due: Some("2026-12-24T07:30Z".into()),
            ..Changes::default()
        };
        apply(&mut item, &instant, NOW).unwrap();
        assert_eq!(item.all("DUE"), ["DUE:20261224T073000Z"]);
        assert_eq!(item.all("DTSTART"), ["DTSTART:20261224T073000Z"]);
        assert!(
            item.to_string()
                .contains("BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\n")
        );
    }

    #[test]
    fn refuses_a_contact_without_a_name_or_with_an_address_that_is_none() {
        let mut item = todo("UID:1\nSUMMARY:x");
        let with = |name: &str, href: &str| Changes {
            contacts: Some(vec![ContactRef {
                name: name.into(),
                href: href.into(),
            }]),
            ..Changes::default()
        };
        assert!(apply(&mut item, &with(" ", ""), NOW).is_err());
        for bad in [
            "/books/kim/a.vcf",
            "javascript:alert(1)",
            "https://dav.example.org/a\".vcf",
            "https://dav.example.org/a\n.vcf",
        ] {
            assert!(apply(&mut item, &with("Kim", bad), NOW).is_err(), "{bad:?}");
        }
        assert_eq!(item.all("CONTACT"), Vec::<String>::new());
    }
}
