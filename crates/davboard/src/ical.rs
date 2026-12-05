//! A line-preserving editor for the one VTODO in a calendar object.
//!
//! The board owns a handful of properties of a task and must leave every other
//! line of the item as the last client wrote it. Both iCalendar crates that
//! were tried (`calcard`, `icalendar`) rebuild the whole object on output and
//! rewrite lines they were never asked to touch — parameter order, RRULE part
//! order, quoting, even an escaped comma inside Apple's `geo:` URI. So this
//! module does not model iCalendar at all: it keeps the item as its content
//! lines, raw and still folded, and replaces, inserts or removes only the
//! lines of the property it is told to set. `ARCHITECTURE.md` §3 has the
//! measurement.

use std::fmt;

/// One content line: the raw text as received (folds included) and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    /// The physical lines of this content line, joined with CRLF.
    raw: String,
    /// The property name, upper-cased; `BEGIN` and `END` for delimiters.
    name: String,
}

/// A property of the VTODO, split into its parameter text and its raw value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prop<'a> {
    /// Everything between the name and the colon, without the leading `;`.
    pub params: &'a str,
    /// The value as written, still escaped.
    pub value: &'a str,
}

/// A calendar object that carries a VTODO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    lines: Vec<Line>,
}

/// Why a calendar object cannot be edited as a task.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    /// The object holds no `BEGIN:VTODO` … `END:VTODO` pair.
    #[error("the calendar object holds no VTODO")]
    NoTodo,
}

impl Item {
    /// Reads a calendar object; line ends may be CRLF or bare LF.
    pub fn parse(text: &str) -> Result<Item, ParseError> {
        let mut lines: Vec<Line> = Vec::new();
        for physical in text.split('\n') {
            let physical = physical.strip_suffix('\r').unwrap_or(physical);
            if physical.starts_with([' ', '\t'])
                && let Some(last) = lines.last_mut()
            {
                last.raw.push_str("\r\n");
                last.raw.push_str(physical);
                continue;
            }
            if physical.is_empty() {
                continue;
            }
            lines.push(Line {
                raw: physical.to_owned(),
                name: String::new(),
            });
        }
        for line in &mut lines {
            let logical = unfold(&line.raw);
            let end = logical.find([';', ':']).unwrap_or(logical.len());
            line.name = logical[..end].to_ascii_uppercase();
        }
        let item = Item { lines };
        if item.todo().is_none() {
            return Err(ParseError::NoTodo);
        }
        Ok(item)
    }

    /// A new calendar object with an empty VTODO.
    #[must_use]
    pub fn new(uid: &str, now: &str) -> Item {
        let text = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//davboard//EN\r\nBEGIN:VTODO\r\n\
             UID:{uid}\r\nCREATED:{now}\r\nDTSTAMP:{now}\r\nLAST-MODIFIED:{now}\r\n\
             STATUS:NEEDS-ACTION\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"
        );
        Item::parse(&text).expect("the skeleton holds a VTODO")
    }

    /// The index range of the first VTODO: its `BEGIN` line and its `END` line.
    fn todo(&self) -> Option<(usize, usize)> {
        let is = |line: &Line, name: &str| {
            line.name == name && unfold(&line.raw)[name.len() + 1..].eq_ignore_ascii_case("VTODO")
        };
        let begin = self.lines.iter().position(|l| is(l, "BEGIN"))?;
        let end = begin + self.lines[begin..].iter().position(|l| is(l, "END"))?;
        Some((begin, end))
    }

    /// The indices of the VTODO's own lines called `name`, nested components
    /// (a VALARM) left out.
    fn own(&self, name: &str) -> Vec<usize> {
        let (begin, end) = self.todo().expect("checked in parse");
        let mut depth = 0usize;
        let mut found = Vec::new();
        for (index, line) in self.lines.iter().enumerate().take(end).skip(begin + 1) {
            match line.name.as_str() {
                "BEGIN" => depth += 1,
                "END" => depth = depth.saturating_sub(1),
                found_name if depth == 0 && found_name == name => found.push(index),
                _ => {}
            }
        }
        found
    }

    /// Every value of the property `name` in the VTODO, unfolded.
    #[must_use]
    pub fn all(&self, name: &str) -> Vec<String> {
        self.own(name)
            .into_iter()
            .map(|index| unfold(&self.lines[index].raw))
            .collect()
    }

    /// The first property `name` of the VTODO as `(params, value)`, unfolded.
    #[must_use]
    pub fn first(&self, name: &str) -> Option<(String, String)> {
        let logical = self.all(name).into_iter().next()?;
        let prop = split(&logical);
        Some((prop.params.to_owned(), prop.value.to_owned()))
    }

    /// Makes `name` appear exactly once, as `NAME[;params]:value`.
    ///
    /// A line that already says so stays byte for byte as it is; otherwise the
    /// first occurrence is replaced in place and a new property goes in front
    /// of the VTODO's first nested component, or its end.
    pub fn set(&mut self, name: &str, params: &str, value: &str) {
        let logical = if params.is_empty() {
            format!("{name}:{value}")
        } else {
            format!("{name};{params}:{value}")
        };
        let found = self.own(name);
        for &index in found.iter().skip(1).rev() {
            self.lines.remove(index);
        }
        let line = Line {
            raw: fold(&logical),
            name: name.to_owned(),
        };
        match found.first() {
            Some(&index) if unfold(&self.lines[index].raw) == logical => {}
            Some(&index) => self.lines[index] = line,
            None => {
                let (begin, end) = self.todo().expect("checked in parse");
                let at = (begin + 1..end)
                    .find(|&i| self.lines[i].name == "BEGIN")
                    .unwrap_or(end);
                self.lines.insert(at, line);
            }
        }
    }

    /// Removes every property `name` from the VTODO.
    pub fn remove(&mut self, name: &str) {
        for index in self.own(name).into_iter().rev() {
            self.lines.remove(index);
        }
    }

    /// The content lines unfolded, for comparing two versions of an item.
    #[must_use]
    pub fn logical_lines(&self) -> Vec<String> {
        self.lines.iter().map(|l| unfold(&l.raw)).collect()
    }
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for line in &self.lines {
            f.write_str(&line.raw)?;
            f.write_str("\r\n")?;
        }
        Ok(())
    }
}

/// Splits an unfolded content line at the first colon outside a quoted
/// parameter value.
fn split(logical: &str) -> Prop<'_> {
    let mut quoted = false;
    let mut name_end = None;
    for (index, ch) in logical.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            ';' if !quoted && name_end.is_none() => name_end = Some(index),
            ':' if !quoted => {
                let params = name_end.map_or("", |start| &logical[start + 1..index]);
                return Prop {
                    params,
                    value: &logical[index + 1..],
                };
            }
            _ => {}
        }
    }
    Prop {
        params: "",
        value: "",
    }
}

/// Joins the physical lines of a folded content line.
fn unfold(raw: &str) -> String {
    let mut parts = raw.split("\r\n");
    let mut logical = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        logical.push_str(&part[1..]);
    }
    logical
}

/// Folds a content line at 75 octets, never inside a UTF-8 sequence.
fn fold(logical: &str) -> String {
    let mut raw = String::with_capacity(logical.len() + logical.len() / 70 * 3);
    let mut width = 0;
    for ch in logical.chars() {
        if width + ch.len_utf8() > 75 {
            raw.push_str("\r\n ");
            width = 1;
        }
        raw.push(ch);
        width += ch.len_utf8();
    }
    raw
}

/// Escapes a TEXT value (RFC 5545, 3.3.11).
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// Reads a TEXT value back.
#[must_use]
pub fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Splits a TEXT list (CATEGORIES) at its unescaped commas.
#[must_use]
pub fn split_list(value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                current.push(ch);
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            ',' => parts.push(std::mem::take(&mut current)),
            other => current.push(other),
        }
    }
    parts.push(current);
    parts
        .iter()
        .map(|part| unescape(part).trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An item as Apple Reminders and Nextcloud leave it: a time zone, an
    /// alarm with Apple's structured location, vendor properties, folds.
    pub(crate) const APPLE: &str = include_str!("../tests/data/apple_reminder.ics");

    fn crlf(text: &str) -> String {
        text.replace("\r\n", "\n").replace('\n', "\r\n")
    }

    #[test]
    fn an_untouched_item_is_written_byte_for_byte() {
        let source = crlf(APPLE);
        let item = Item::parse(&source).unwrap();
        assert_eq!(item.to_string(), source);
    }

    #[test]
    fn setting_owned_properties_leaves_every_other_line_as_it_was() {
        let source = crlf(APPLE);
        let mut item = Item::parse(&source).unwrap();
        item.set("SUMMARY", "", "TERMIN Müller Weide");
        item.set("CATEGORIES", "", "TERMIN,Privat");
        item.set("X-APPLE-SORT-ORDER", "", "42");
        item.set("STATUS", "", "COMPLETED");
        item.set("COMPLETED", "", "20261205T120000Z");
        item.remove("DESCRIPTION");
        let written = item.to_string();

        let owned = [
            "SUMMARY",
            "CATEGORIES",
            "X-APPLE-SORT-ORDER",
            "STATUS",
            "COMPLETED",
            "DESCRIPTION",
        ];
        let is_owned = |raw: &&str| {
            let name = raw.split([';', ':']).next().unwrap();
            owned.contains(&name)
        };
        // The physical lines, folds included: what a diff of the two files shows.
        let before: Vec<&str> = source.split("\r\n").collect();
        let after: Vec<&str> = written.split("\r\n").collect();
        let description_fold = [
            " Linde und Esche — sehr lange Zeile die umgebrochen wird damit die Faltung g",
            " etestet wird",
        ];
        let kept_before: Vec<&str> = before
            .iter()
            .filter(|l| !is_owned(l) && !description_fold.contains(l))
            .copied()
            .collect();
        let kept_after: Vec<&str> = after.iter().filter(|l| !is_owned(l)).copied().collect();
        assert_eq!(kept_after, kept_before);
        assert!(after.contains(&"SUMMARY:TERMIN Müller Weide"));
        assert!(after.contains(&"COMPLETED:20261205T120000Z"));
        assert!(!written.contains("DESCRIPTION:Zufahrt"));
        // The alarm's own DESCRIPTION is not the task's and survives.
        assert!(after.contains(&"DESCRIPTION:Reminder"));
    }

    #[test]
    fn setting_a_property_to_what_it_says_keeps_its_fold() {
        let source = "BEGIN:VCALENDAR\nBEGIN:VTODO\nSUMMARY:ab\n c\nEND:VTODO\nEND:VCALENDAR\n";
        let mut item = Item::parse(source).unwrap();
        item.set("SUMMARY", "", "abc");
        assert!(item.to_string().contains("SUMMARY:ab\r\n c\r\n"));
    }

    #[test]
    fn a_new_property_goes_before_the_alarm_and_duplicates_collapse() {
        let source = "BEGIN:VCALENDAR\nBEGIN:VTODO\nCATEGORIES:A\nUID:1\nCATEGORIES:B\n\
                      BEGIN:VALARM\nACTION:DISPLAY\nEND:VALARM\nEND:VTODO\nEND:VCALENDAR\n";
        let mut item = Item::parse(source).unwrap();
        item.set("CATEGORIES", "", "C");
        item.set("DUE", "VALUE=DATE", "20261210");
        assert_eq!(
            item.logical_lines(),
            [
                "BEGIN:VCALENDAR",
                "BEGIN:VTODO",
                "CATEGORIES:C",
                "UID:1",
                "DUE;VALUE=DATE:20261210",
                "BEGIN:VALARM",
                "ACTION:DISPLAY",
                "END:VALARM",
                "END:VTODO",
                "END:VCALENDAR",
            ]
        );
    }

    #[test]
    fn long_lines_fold_at_75_octets_between_characters() {
        let value = "ä".repeat(60);
        let mut item = Item::new("1", "20261205T120000Z");
        item.set("SUMMARY", "", &value);
        let written = item.to_string();
        assert!(written.split("\r\n").all(|line| line.len() <= 75));
        assert_eq!(
            Item::parse(&written).unwrap().first("SUMMARY").unwrap().1,
            value
        );
    }

    #[test]
    fn params_and_value_split_at_the_first_colon_outside_quotes() {
        let item = Item::parse(&crlf(APPLE)).unwrap();
        assert_eq!(
            item.first("DUE").unwrap(),
            (
                "TZID=Europe/Berlin".to_owned(),
                "20261210T090000".to_owned()
            )
        );
        let source = "BEGIN:VTODO\nATTENDEE;CN=\"a:b;c\":mailto:x@example.org\nEND:VTODO\n";
        let item = Item::parse(source).unwrap();
        assert_eq!(
            item.first("ATTENDEE").unwrap(),
            ("CN=\"a:b;c\"".to_owned(), "mailto:x@example.org".to_owned())
        );
    }

    #[test]
    fn text_escaping_round_trips() {
        let text = "Hof; Schlüssel, Nachbarin\\Tor\nzweite Zeile";
        assert_eq!(unescape(&escape(text)), text);
        assert_eq!(split_list("A\\, B,C , ,D"), ["A, B", "C", "D"]);
    }

    #[test]
    fn an_event_is_not_a_task() {
        let source = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:1\nEND:VEVENT\nEND:VCALENDAR\n";
        assert_eq!(Item::parse(source), Err(ParseError::NoTodo));
    }
}
