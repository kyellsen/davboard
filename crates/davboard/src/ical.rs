//! A line-preserving editor for the VTODO of a calendar object — and, for an
//! appointment the board made or reads, the VEVENT.
//!
//! A repeating task whose single dates were changed is one object with
//! several VTODOs: the series, and one per changed date, marked with a
//! `RECURRENCE-ID`. What is read and written here is the series; the lines of
//! the others are never touched.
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

/// A calendar object that carries a VTODO, or a VEVENT where it was read as
/// one (`parse_event`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    lines: Vec<Line>,
    /// The component the properties are read from and written to.
    kind: &'static str,
}

/// Why a calendar object cannot be edited as a task.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    /// The object holds no `BEGIN:VTODO` … `END:VTODO` pair.
    #[error("the calendar object holds no VTODO")]
    NoTodo,
    /// The object holds no `BEGIN:VEVENT` … `END:VEVENT` pair.
    #[error("the calendar object holds no VEVENT")]
    NoEvent,
}

impl Item {
    /// Reads a calendar object as a task; line ends may be CRLF or bare LF.
    pub fn parse(text: &str) -> Result<Item, ParseError> {
        Item::read(text, "VTODO").ok_or(ParseError::NoTodo)
    }

    /// Reads a calendar object as an appointment: its VEVENT, of several the
    /// series.
    pub fn parse_event(text: &str) -> Result<Item, ParseError> {
        Item::read(text, "VEVENT").ok_or(ParseError::NoEvent)
    }

    fn read(text: &str, kind: &'static str) -> Option<Item> {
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
        let item = Item { lines, kind };
        item.component().is_some().then_some(item)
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

    /// A new calendar object with an empty VEVENT.
    #[must_use]
    pub fn new_event(uid: &str, now: &str) -> Item {
        let text = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//davboard//EN\r\nBEGIN:VEVENT\r\n\
             UID:{uid}\r\nCREATED:{now}\r\nDTSTAMP:{now}\r\nLAST-MODIFIED:{now}\r\n\
             END:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        Item::parse_event(&text).expect("the skeleton holds a VEVENT")
    }

    /// The index ranges of every component of this item's kind: each one's
    /// `BEGIN` line and its `END` line.
    fn components(&self) -> Vec<(usize, usize)> {
        let is = |line: &Line, name: &str| {
            line.name == name && unfold(&line.raw)[name.len() + 1..].eq_ignore_ascii_case(self.kind)
        };
        let mut found = Vec::new();
        let mut begin = None;
        for (index, line) in self.lines.iter().enumerate() {
            match begin {
                None if is(line, "BEGIN") => begin = Some(index),
                Some(start) if is(line, "END") => {
                    found.push((start, index));
                    begin = None;
                }
                _ => {}
            }
        }
        found
    }

    /// The component the properties are read from and written to. Of
    /// several it is the series: the one without a `RECURRENCE-ID`, or the
    /// first where every one carries one.
    fn component(&self) -> Option<(usize, usize)> {
        let all = self.components();
        all.iter()
            .copied()
            .find(|&range| self.own_in(range, "RECURRENCE-ID").is_empty())
            .or_else(|| all.first().copied())
    }

    /// The indices of the lines called `name` that are the component's own
    /// between `begin` and `end`, nested components (a VALARM) left out.
    fn own_in(&self, (begin, end): (usize, usize), name: &str) -> Vec<usize> {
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

    /// The indices of the VTODO's own lines called `name`.
    fn own(&self, name: &str) -> Vec<usize> {
        self.own_in(self.component().expect("checked in parse"), name)
    }

    /// Whether the task repeats: its series carries an `RRULE` or an
    /// `RDATE`, or single dates of it stand beside it.
    #[must_use]
    pub fn repeats(&self) -> bool {
        !self.own("RRULE").is_empty() || !self.own("RDATE").is_empty() || self.has_changed_dates()
    }

    /// Whether the object holds more than one component of its kind: a
    /// series and the single dates of it that another client changed.
    #[must_use]
    pub fn has_changed_dates(&self) -> bool {
        self.components().len() > 1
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
                let at = self.slot();
                self.lines.insert(at, line);
            }
        }
    }

    /// Where a new property goes: in front of the component's first nested
    /// component, or its end.
    fn slot(&self) -> usize {
        let (begin, end) = self.component().expect("checked in parse");
        (begin + 1..end)
            .find(|&i| self.lines[i].name == "BEGIN")
            .unwrap_or(end)
    }

    /// Makes `name` appear as exactly these `(params, value)` lines, in this
    /// order — for a property that may stand more than once (`CONTACT`).
    ///
    /// Lines that already say so stay byte for byte as they are; otherwise
    /// all of them are replaced, at the place of the first.
    pub fn set_all(&mut self, name: &str, props: &[(String, String)]) {
        let wanted: Vec<String> = props
            .iter()
            .map(|(params, value)| {
                if params.is_empty() {
                    format!("{name}:{value}")
                } else {
                    format!("{name};{params}:{value}")
                }
            })
            .collect();
        let found = self.own(name);
        let held: Vec<String> = found
            .iter()
            .map(|&index| unfold(&self.lines[index].raw))
            .collect();
        if held == wanted {
            return;
        }
        for &index in found.iter().rev() {
            self.lines.remove(index);
        }
        let at = found.first().copied().unwrap_or_else(|| self.slot());
        for (offset, logical) in wanted.iter().enumerate() {
            self.lines.insert(
                at + offset,
                Line {
                    raw: fold(logical),
                    name: name.to_owned(),
                },
            );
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
#[must_use]
pub fn split(logical: &str) -> Prop<'_> {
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

/// The parameters of a property's parameter text, each as written, split at
/// the semicolons outside quotes.
fn params_of(params: &str) -> Vec<&str> {
    let mut quoted = false;
    let mut start = 0;
    let mut parts = Vec::new();
    for (index, ch) in params.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                parts.push(&params[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&params[start..]);
    parts
}

/// Whether a parameter as written is called `name`, without regard to case.
fn is_param(part: &str, name: &str) -> bool {
    part.split_once('=')
        .is_some_and(|(key, _)| key.eq_ignore_ascii_case(name))
}

/// The value of the parameter `name` in a property's parameter text, without
/// its quotes; parameter names compare without regard to case.
#[must_use]
pub fn param(params: &str, name: &str) -> Option<String> {
    params_of(params)
        .into_iter()
        .find(|part| is_param(part, name))
        .and_then(|part| part.split_once('='))
        .map(|(_, value)| value.trim_matches('"').to_owned())
}

/// A property's parameter text without the parameter `name`; every other
/// parameter stays as written, in its place.
#[must_use]
pub fn without_param(params: &str, name: &str) -> String {
    params_of(params)
        .into_iter()
        .filter(|part| !part.is_empty() && !is_param(part, name))
        .collect::<Vec<_>>()
        .join(";")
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
        // Read as an appointment, its properties are the event's.
        let event = Item::parse_event(source).unwrap();
        assert_eq!(event.first("UID").unwrap().1, "1");
        let task = "BEGIN:VCALENDAR\nBEGIN:VTODO\nUID:1\nEND:VTODO\nEND:VCALENDAR\n";
        assert_eq!(Item::parse_event(task), Err(ParseError::NoEvent));
    }

    #[test]
    fn a_property_that_stands_more_than_once_is_set_as_a_whole() {
        let source = "BEGIN:VCALENDAR\nBEGIN:VTODO\nUID:1\nCONTACT:Kim\nSUMMARY:x\n\
                      CONTACT;ALTREP=\"https://dav.example.org/a.vcf\":Jo\nEND:VTODO\nEND:VCALENDAR\n";
        let pair = |params: &str, value: &str| (params.to_owned(), value.to_owned());
        let jo = pair("ALTREP=\"https://dav.example.org/a.vcf\"", "Jo");

        // What it says already stays as received.
        let mut same = Item::parse(source).unwrap();
        same.set_all("CONTACT", &[pair("", "Kim"), jo.clone()]);
        assert_eq!(same, Item::parse(source).unwrap());

        // Anything else replaces all of them, where the first one stood.
        let mut item = Item::parse(source).unwrap();
        item.set_all("CONTACT", &[jo.clone(), pair("", "Alex")]);
        assert_eq!(
            item.logical_lines()[2..6],
            [
                "UID:1",
                "CONTACT;ALTREP=\"https://dav.example.org/a.vcf\":Jo",
                "CONTACT:Alex",
                "SUMMARY:x",
            ]
        );
        item.set_all("CONTACT", &[]);
        assert_eq!(item.all("CONTACT"), Vec::<String>::new());
        item.set_all("CONTACT", &[jo]);
        assert_eq!(item.all("CONTACT").len(), 1);
    }

    /// A weekly task whose date of 14 December another client moved: the
    /// changed date stands first, as a VTODO of its own, then the series.
    const CHANGED_DATE: &str = "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//other client//EN\n\
        BEGIN:VTODO\nUID:1\nRECURRENCE-ID:20261214T080000Z\nSUMMARY:Hecke schneiden (verschoben)\n\
        DUE:20261215T080000Z\nX-FOREIGN;X-P=1:of the changed date\n\
        BEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:Reminder\nTRIGGER:-PT1H\nEND:VALARM\nEND:VTODO\n\
        BEGIN:VTODO\nUID:1\nSUMMARY:Hecke schneiden\nDUE:20261207T080000Z\nRRULE:FREQ=WEEKLY\n\
        X-FOREIGN:of the series\nEND:VTODO\nEND:VCALENDAR\n";

    #[test]
    fn of_several_vtodos_the_series_is_read_and_written_and_the_others_stay() {
        let source = crlf(CHANGED_DATE);
        let mut item = Item::parse(&source).unwrap();
        assert_eq!(item.first("SUMMARY").unwrap().1, "Hecke schneiden");
        assert_eq!(item.first("DUE").unwrap().1, "20261207T080000Z");
        assert_eq!(item.first("RECURRENCE-ID"), None);
        assert!(item.repeats() && item.has_changed_dates());

        item.set("SUMMARY", "", "Hecke und Buchs schneiden");
        item.set("CATEGORIES", "", "Garten");
        item.remove("DUE");
        let written = item.to_string();
        // The changed date's VTODO, alarm included, is as it was, byte for byte.
        let (changed, series) = source.split_at(source.find("END:VTODO\r\n").unwrap());
        assert!(written.starts_with(changed), "{written}");
        assert!(written.contains("SUMMARY:Hecke schneiden (verschoben)\r\nDUE:20261215T080000Z"));
        let written_series = &written[changed.len()..];
        assert_eq!(
            written_series,
            series
                .replace(
                    "SUMMARY:Hecke schneiden",
                    "SUMMARY:Hecke und Buchs schneiden"
                )
                .replace("DUE:20261207T080000Z\r\n", "")
                .replace(
                    "X-FOREIGN:of the series",
                    "X-FOREIGN:of the series\r\nCATEGORIES:Garten"
                )
        );
    }

    #[test]
    fn where_every_vtodo_is_a_changed_date_the_first_is_read() {
        let source = "BEGIN:VCALENDAR\nBEGIN:VTODO\nUID:1\nRECURRENCE-ID:20261214T080000Z\n\
                      SUMMARY:first\nEND:VTODO\nBEGIN:VTODO\nUID:1\n\
                      RECURRENCE-ID:20261221T080000Z\nSUMMARY:second\nEND:VTODO\nEND:VCALENDAR\n";
        let item = Item::parse(source).unwrap();
        assert_eq!(item.first("SUMMARY").unwrap().1, "first");
        assert!(item.repeats() && item.has_changed_dates());
    }

    #[test]
    fn a_task_repeats_by_its_rule_its_dates_or_its_changed_dates() {
        let todo = |body: &str| {
            Item::parse(&format!(
                "BEGIN:VCALENDAR\nBEGIN:VTODO\nUID:1\n{body}\nEND:VTODO\nEND:VCALENDAR\n"
            ))
            .unwrap()
        };
        assert!(todo("RRULE:FREQ=WEEKLY").repeats());
        assert!(todo("RDATE:20261214T080000Z,20261221T080000Z").repeats());
        assert!(!todo("RRULE:FREQ=WEEKLY").has_changed_dates());
        // An alarm's own repeat is not the task's.
        let alarm = todo("BEGIN:VALARM\nREPEAT:2\nRRULE:FREQ=DAILY\nEND:VALARM");
        assert!(!alarm.repeats() && !alarm.has_changed_dates());
        assert!(!Item::parse(&crlf(APPLE)).unwrap().has_changed_dates());
    }

    #[test]
    fn a_parameter_is_read_by_name_without_its_quotes() {
        let params = "CN=\"a;b\";altrep=\"https://dav.example.org/x.vcf\";X=1";
        assert_eq!(
            param(params, "ALTREP").as_deref(),
            Some("https://dav.example.org/x.vcf")
        );
        assert_eq!(param(params, "CN").as_deref(), Some("a;b"));
        assert_eq!(param(params, "TZID"), None);
        assert_eq!(without_param(params, "altrep"), "CN=\"a;b\";X=1");
        assert_eq!(without_param("ALTREP=\"cid:x\"", "ALTREP"), "");
        assert_eq!(without_param("", "ALTREP"), "");
    }
}
