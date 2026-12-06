//! A person as an address book holds them — read, never written.
//!
//! The board links a task to a vCard and shows who that is and how to reach
//! them. It changes no contact: the address book belongs to the phone and to
//! whatever else edits it, and a board that only reads cannot damage a line
//! there. So this is a reader of the few properties a card on the board
//! shows, tolerant of vCard 3.0 and 4.0 and of what clients make of both.

use serde::Serialize;

use crate::ical;

/// A way to reach someone, with what the address book says it is for.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Reach {
    pub value: String,
    /// `cell`, `work`, `home` …, lower-cased, as the address book has them;
    /// empty where it says nothing.
    pub kinds: Vec<String>,
}

/// What the board shows of a contact.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Person {
    /// The vCard's address, as a task's `CONTACT` line names it.
    pub href: String,
    pub name: String,
    /// The organisation, where the card names one beside the person.
    pub org: String,
    pub phones: Vec<Reach>,
    pub emails: Vec<Reach>,
    /// Postal addresses, each on one line.
    pub addresses: Vec<String>,
    pub urls: Vec<String>,
}

/// Type words that say nothing about what a number or an address is for.
const NOISE: [&str; 5] = ["pref", "voice", "internet", "x-internet", "text"];

/// One content line of a vCard, unfolded.
struct Prop<'a> {
    name: String,
    params: &'a str,
    value: &'a str,
}

/// The kinds a parameter text names: `TYPE=CELL,VOICE`, `TYPE=cell;TYPE=voice`
/// and vCard 2.1's bare `CELL;VOICE` alike.
fn kinds(params: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for part in params.split(';') {
        let words = match part.split_once('=') {
            Some((key, value)) if key.eq_ignore_ascii_case("TYPE") => value,
            Some(_) => continue,
            None => part,
        };
        for word in words.trim_matches('"').split(',') {
            let word = word.trim().to_lowercase();
            if !word.is_empty() && !NOISE.contains(&word.as_str()) && !found.contains(&word) {
                found.push(word);
            }
        }
    }
    found
}

/// The parts of a structured value (`N`, `ADR`, `ORG`), split at its
/// unescaped semicolons and read back as text.
fn parts(value: &str) -> Vec<String> {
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
            ';' => parts.push(std::mem::take(&mut current)),
            other => current.push(other),
        }
    }
    parts.push(current);
    parts
        .iter()
        .map(|part| ical::unescape(part).trim().to_owned())
        .collect()
}

/// A postal address on one line: street, then postcode and town, then
/// region and country — whatever of them the card has.
fn address(value: &str) -> String {
    let field = parts(value);
    let at = |index: usize| field.get(index).map_or("", String::as_str);
    let town = [at(5), at(3)]
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    // A street of several lines reads as one.
    let street = [at(0), at(1), at(2)]
        .iter()
        .flat_map(|part| part.lines())
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    [street.as_str(), town.as_str(), at(4), at(6)]
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

/// The name a card goes by where it has no `FN`: given and family name.
fn structured_name(value: &str) -> String {
    let field = parts(value);
    let at = |index: usize| field.get(index).map_or("", String::as_str);
    [at(3), at(1), at(2), at(0), at(4)]
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

impl Person {
    /// Reads the first vCard of `text`; `None` where there is none, or it
    /// names nobody.
    #[must_use]
    pub fn read(href: &str, text: &str) -> Option<Person> {
        let mut lines: Vec<String> = Vec::new();
        for physical in text.split('\n') {
            let physical = physical.strip_suffix('\r').unwrap_or(physical);
            match lines.last_mut() {
                Some(last) if physical.starts_with([' ', '\t']) => last.push_str(&physical[1..]),
                _ if physical.is_empty() => {}
                _ => lines.push(physical.to_owned()),
            }
        }
        let mut person = Person {
            href: href.to_owned(),
            ..Person::default()
        };
        let mut inside = false;
        let mut structured = String::new();
        for line in &lines {
            let split = ical::split(line);
            let head = line.split([';', ':']).next().unwrap_or_default();
            // A group in front of the name (`item1.TEL`) is no part of it.
            let name = head.rsplit('.').next().unwrap_or(head).to_ascii_uppercase();
            let prop = Prop {
                name,
                params: split.params,
                value: split.value,
            };
            match (prop.name.as_str(), inside) {
                ("BEGIN", false) if prop.value.eq_ignore_ascii_case("VCARD") => inside = true,
                ("END", true) if prop.value.eq_ignore_ascii_case("VCARD") => break,
                (_, false) => {}
                (_, true) => person.take(&prop, &mut structured),
            }
        }
        if !inside {
            return None;
        }
        if person.name.is_empty() {
            person.name = [
                structured.as_str(),
                person.org.as_str(),
                person.emails.first().map_or("", |mail| mail.value.as_str()),
            ]
            .iter()
            .find(|candidate| !candidate.is_empty())
            .map(|name| (*name).to_owned())?;
        }
        // A card of a company alone names it once.
        if person.org == person.name {
            person.org.clear();
        }
        Some(person)
    }

    fn take(&mut self, prop: &Prop, structured: &mut String) {
        let text = || ical::unescape(prop.value).trim().to_owned();
        let reach = |value: String| Reach {
            value,
            kinds: kinds(prop.params),
        };
        match prop.name.as_str() {
            "FN" if self.name.is_empty() => self.name = text(),
            "N" => *structured = structured_name(prop.value),
            "ORG" if self.org.is_empty() => {
                self.org = parts(prop.value)
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
            }
            "TEL" => {
                // vCard 4.0 writes a number as a `tel:` address.
                let number = text();
                let number = number
                    .strip_prefix("tel:")
                    .map_or(number.as_str(), str::trim)
                    .to_owned();
                if !number.is_empty() {
                    self.phones.push(reach(number));
                }
            }
            "EMAIL" => {
                let mail = text();
                if !mail.is_empty() {
                    self.emails.push(reach(mail));
                }
            }
            "ADR" => {
                let line = address(prop.value);
                if !line.is_empty() {
                    self.addresses.push(line);
                }
            }
            "URL" => {
                // Only what a click may follow is passed on as a link.
                let url = text();
                if url.starts_with("https://") || url.starts_with("http://") {
                    self.urls.push(url);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HREF: &str = "https://dav.example.org/books/kim/1.vcf";

    #[test]
    fn reads_a_card_as_a_nextcloud_writes_it() {
        let card = "BEGIN:VCARD\r\nVERSION:3.0\r\nPRODID:-//Sabre//Sabre VObject 4.5.4//EN\r\n\
                    UID:1\r\nFN:Kim Petersen\r\nN:Petersen;Kim;;;\r\nORG:Hof Petersen;Obstbau\r\n\
                    TEL;TYPE=\"CELL,VOICE\":+49 151 2345678\r\nTEL;TYPE=WORK;TYPE=pref:030 23125 104\r\n\
                    item1.EMAIL;TYPE=INTERNET:kim@example.org\r\n\
                    ADR;TYPE=HOME:;;Am Anger 4a;Lindenau;;12345;Deutschland\r\n\
                    URL:https\\://example.org/hof\r\nURL:javascript:alert(1)\r\n\
                    PHOTO;ENCODING=b;TYPE=JPEG:/9j/4AAQSkZJRgABAQ\r\n AAAQABAAD\r\n\
                    NOTE:Hund auf dem\r\n  Hof\r\nEND:VCARD\r\n";
        let kind = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            Person::read(HREF, card).unwrap(),
            Person {
                href: HREF.into(),
                name: "Kim Petersen".into(),
                org: "Hof Petersen, Obstbau".into(),
                phones: vec![
                    Reach {
                        value: "+49 151 2345678".into(),
                        kinds: kind(&["cell"]),
                    },
                    Reach {
                        value: "030 23125 104".into(),
                        kinds: kind(&["work"]),
                    },
                ],
                emails: vec![Reach {
                    value: "kim@example.org".into(),
                    kinds: kind(&[]),
                }],
                addresses: vec!["Am Anger 4a, 12345 Lindenau, Deutschland".into()],
                urls: vec!["https://example.org/hof".into()],
            }
        );
    }

    #[test]
    fn reads_a_vcard_4_and_a_card_of_2_1() {
        let four = "BEGIN:VCARD\nVERSION:4.0\nFN:Jo Thomsen\n\
                    TEL;VALUE=uri;TYPE=\"voice,home\":tel:+49-4521-5745\n\
                    ADR;TYPE=work:;;Hofweg 2\\nHinterhaus;Lindenau;SH;12345;\nEND:VCARD\n";
        let jo = Person::read(HREF, four).unwrap();
        assert_eq!(jo.phones[0].value, "+49-4521-5745");
        assert_eq!(jo.phones[0].kinds, ["home"]);
        assert_eq!(jo.addresses, ["Hofweg 2, Hinterhaus, 12345 Lindenau, SH"]);

        let old = "BEGIN:VCARD\nVERSION:2.1\nN:Schmidt;Alex\nTEL;CELL;VOICE:0170 1\nEND:VCARD\n";
        let alex = Person::read(HREF, old).unwrap();
        assert_eq!(alex.name, "Alex Schmidt");
        assert_eq!(alex.phones[0].kinds, ["cell"]);
    }

    #[test]
    fn a_card_without_a_name_goes_by_its_company_then_its_mail() {
        let company = "BEGIN:VCARD\nORG:Gemeinde Lindenau\nEND:VCARD\n";
        let town = Person::read(HREF, company).unwrap();
        assert_eq!(
            (town.name.as_str(), town.org.as_str()),
            ("Gemeinde Lindenau", "")
        );

        let mail = "BEGIN:VCARD\nEMAIL:info@example.org\nEND:VCARD\n";
        assert_eq!(Person::read(HREF, mail).unwrap().name, "info@example.org");

        assert_eq!(Person::read(HREF, "BEGIN:VCARD\nEND:VCARD\n"), None);
        assert_eq!(Person::read(HREF, "BEGIN:VCALENDAR\nEND:VCALENDAR\n"), None);
    }
}
