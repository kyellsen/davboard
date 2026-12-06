//! An appointment made from a task: a VEVENT in a calendar of the account
//! that says which task it belongs to.
//!
//! The board makes it, shows it and can delete it — and never changes it.
//! Once stored it is the calendar's: the phone moves it, another client
//! gives it an alarm, and the board reads whatever it says now. The link is
//! one line of the event, `RELATED-TO:<the task's UID>`; the task carries
//! nothing, so a task list read by another client looks as it did.

use jiff::{Span, civil};
use serde::{Deserialize, Serialize};

use crate::{
    dav::Resource,
    ical::{self, Item},
    task::{self, Invalid},
};

/// What the board shows of an appointment.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Event {
    pub href: String,
    pub etag: String,
    pub uid: String,
    pub title: String,
    /// `YYYY-MM-DD` for whole days; else an instant `…THH:MM:SSZ`, or a
    /// wall-clock time `…THH:MM:SS` whose zone this machine does not know.
    pub start: String,
    /// The last day of whole days, or the instant it ends; `None` where the
    /// event says neither.
    pub end: Option<String>,
    pub location: String,
    /// The UID of the task it belongs to.
    pub task: String,
}

/// An appointment to make.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct NewEvent {
    /// `YYYY-MM-DD` for a whole day, or `YYYY-MM-DDTHH:MM[:SS]Z`.
    pub start: String,
    /// In the shape of `start`: the last day, or the instant it ends. Empty
    /// for that one day, or for an hour.
    pub end: String,
    pub location: String,
}

const DAY: &str = "%Y%m%d";
const INSTANT: &str = "%Y%m%dT%H%M%SZ";

impl Event {
    /// Reads an appointment; `None` where the object holds no event, the
    /// event names no task or no start.
    #[must_use]
    pub fn read(resource: &Resource) -> Option<Event> {
        let item = Item::parse_event(&resource.data).ok()?;
        let text = |name: &str| {
            item.first(name)
                .map_or_default(|(_, value)| ical::unescape(&value))
        };
        let (start_params, start_value) = item.first("DTSTART")?;
        let whole_days = start_value.len() == 8;
        let end = item.first("DTEND").and_then(|(params, value)| {
            if whole_days {
                // A whole-day event ends on the day after its last one.
                let after = civil::Date::strptime(DAY, &value).ok()?;
                Some(after.yesterday().ok()?.strftime("%Y-%m-%d").to_string())
            } else {
                task::read_due(&params, &value)
            }
        });
        let task = text("RELATED-TO");
        if task.is_empty() {
            return None;
        }
        Some(Event {
            href: resource.href.clone(),
            etag: resource.etag.clone(),
            uid: text("UID"),
            title: text("SUMMARY"),
            start: task::read_due(&start_params, &start_value)?,
            end,
            location: text("LOCATION"),
            task,
        })
    }
}

/// The calendar object of a new appointment for the task `task`.
pub fn build(
    uid: &str,
    task: &str,
    title: &str,
    new: &NewEvent,
    now: &str,
) -> Result<Item, Invalid> {
    let (params, start) = task::write_due(new.start.trim())
        .map_err(|_| Invalid(format!("not a start of an appointment: {}", new.start)))?;
    let whole_days = !params.is_empty();
    let unreadable = || Invalid(format!("not an end of an appointment: {}", new.end));
    let end = if new.end.trim().is_empty() {
        None
    } else {
        let (end_params, end) = task::write_due(new.end.trim()).map_err(|_| unreadable())?;
        if end_params != params {
            return Err(Invalid(
                "start and end are both whole days, or both a time of day".into(),
            ));
        }
        Some(end)
    };
    let too_early = || Invalid("an appointment ends after it starts".into());
    let end = if whole_days {
        let first = civil::Date::strptime(DAY, &start).map_err(|_| unreadable())?;
        let last = match &end {
            Some(end) => civil::Date::strptime(DAY, end).map_err(|_| unreadable())?,
            None => first,
        };
        if last < first {
            return Err(too_early());
        }
        last.tomorrow()
            .map_err(|_| unreadable())?
            .strftime(DAY)
            .to_string()
    } else {
        let from = civil::DateTime::strptime(INSTANT, &start).map_err(|_| unreadable())?;
        let until = match &end {
            Some(end) => civil::DateTime::strptime(INSTANT, end).map_err(|_| unreadable())?,
            None => from
                .checked_add(Span::new().hours(1))
                .map_err(|_| unreadable())?,
        };
        if until <= from {
            return Err(too_early());
        }
        until.strftime(INSTANT).to_string()
    };
    let mut item = Item::new_event(uid, now);
    item.set("SUMMARY", "", &ical::escape(title.trim()));
    item.set("DTSTART", params, &start);
    item.set("DTEND", params, &end);
    let location = new.location.trim();
    if !location.is_empty() {
        item.set("LOCATION", "", &ical::escape(location));
    }
    item.set("RELATED-TO", "", &ical::escape(task));
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "20261205T120000Z";

    fn made(start: &str, end: &str) -> Result<Event, Invalid> {
        let new = NewEvent {
            start: start.into(),
            end: end.into(),
            location: "Am Anger 4a, 12345 Lindenau".into(),
        };
        let item = build("event-1", "task-1", "TERMIN Thomsen Fichte", &new, NOW)?;
        Ok(Event::read(&Resource {
            href: "/kim/cal/event-1.ics".into(),
            etag: "\"1\"".into(),
            data: item.to_string(),
        })
        .expect("what was built reads back"))
    }

    #[test]
    fn an_appointment_names_its_task_and_reads_back_as_made() {
        let event = made("2026-12-10T08:00Z", "2026-12-10T10:30:00Z").unwrap();
        assert_eq!(
            event,
            Event {
                href: "/kim/cal/event-1.ics".into(),
                etag: "\"1\"".into(),
                uid: "event-1".into(),
                title: "TERMIN Thomsen Fichte".into(),
                start: "2026-12-10T08:00:00Z".into(),
                end: Some("2026-12-10T10:30:00Z".into()),
                location: "Am Anger 4a, 12345 Lindenau".into(),
                task: "task-1".into(),
            }
        );
    }

    #[test]
    fn without_an_end_it_takes_an_hour_or_the_one_day() {
        let hour = made("2026-12-10T23:30:00Z", "").unwrap();
        assert_eq!(hour.end.as_deref(), Some("2026-12-11T00:30:00Z"));

        let day = made("2026-12-31", "").unwrap();
        assert_eq!(
            (day.start.as_str(), day.end.as_deref()),
            ("2026-12-31", Some("2026-12-31"))
        );
    }

    #[test]
    fn whole_days_end_on_the_day_after_the_last_one() {
        let new = NewEvent {
            start: "2026-12-30".into(),
            end: "2027-01-02".into(),
            ..NewEvent::default()
        };
        let item = build("e", "t", "x", &new, NOW).unwrap();
        assert_eq!(
            item.first("DTSTART").unwrap(),
            ("VALUE=DATE".to_owned(), "20261230".to_owned())
        );
        assert_eq!(
            item.first("DTEND").unwrap(),
            ("VALUE=DATE".to_owned(), "20270103".to_owned())
        );
        // No place was given, so the event has none.
        assert!(item.first("LOCATION").is_none());
    }

    #[test]
    fn refuses_an_end_before_the_start_and_days_mixed_with_times() {
        assert!(made("2026-12-10T08:00Z", "2026-12-10T08:00Z").is_err());
        assert!(made("2026-12-10", "2026-12-09").is_err());
        assert!(made("2026-12-10", "2026-12-10T09:00Z").is_err());
        assert!(made("tomorrow", "").is_err());
        assert!(made("2026-12-10", "soon").is_err());
    }

    #[test]
    fn reads_an_event_the_phone_moved_into_its_own_time_zone() {
        let data = "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Europe/Berlin\nEND:VTIMEZONE\n\
                    BEGIN:VEVENT\nUID:e\nSUMMARY:Besichtigung\n\
                    DTSTART;TZID=Europe/Berlin:20261210T090000\n\
                    DTEND;TZID=Europe/Berlin:20261210T100000\nRELATED-TO:task-1\n\
                    BEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:x\nEND:VALARM\n\
                    END:VEVENT\nEND:VCALENDAR\n";
        let resource = |data: &str| Resource {
            href: "/e.ics".into(),
            etag: String::new(),
            data: data.into(),
        };
        let event = Event::read(&resource(data)).unwrap();
        assert_eq!(event.start, "2026-12-10T08:00:00Z");
        assert_eq!(event.end.as_deref(), Some("2026-12-10T09:00:00Z"));

        // An event that names no task is none of the board's.
        let unlinked = data.replace("RELATED-TO:task-1\n", "");
        assert_eq!(Event::read(&resource(&unlinked)), None);
    }
}
