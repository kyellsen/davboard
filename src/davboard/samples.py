"""The demo's tasks: a tree-care business's week, dated around a given day.

Called by: ``python -m davboard demo`` and the tests.

The titles are German on purpose: the stage keywords the board reads from a
title (ANFRAGE, ANGEBOT, TERMIN) are the words the business uses, and the demo
shows the board as it will look in use. The people are invented, and so are
their numbers and addresses: the mail domain is ``example.org``, the phone
numbers are from the range reserved for fiction.
"""

from dataclasses import dataclass
from datetime import date, timedelta

# (title, tags, days until due or None, note, completed)
Sample = tuple[str, list[str], int | None, str, bool]

TASKS: list[Sample] = [
    ("ANFRAGE Petersen Kirschbaum", ["ANFRAGE"], 2, "Ruft zurück, Rückschnitt am Haus", False),
    ("ANFRAGE Kita Sonnenweg Spielplatz", [], None, "Totholz über der Schaukel", False),
    ("ANGEBOT Müller Weide", ["ANGEBOT", "Privat"], -1, "Zufahrt über den Hof", False),
    (
        "ANGEBOT Gemeinde Lindenallee",
        ["ANGEBOT", "Kommune"],
        5,
        "Ausschreibung: https://example.org/lindenallee\nRückfragen an bauamt@example.org",
        False,
    ),
    ("TERMIN Thomsen Fällung Fichte", ["TERMIN"], 0, "Hubsteiger bestellt", False),
    ("RECHNUNG Schmidt Kronenpflege", [], 7, "", False),
    ("Kettensäge zur Wartung", ["Werkstatt"], 3, "", False),
    ("Seilprüfung dokumentieren", [], None, "", False),
    ("Baumkataster Friedhof ergänzen", ["TERMIN", "Kommune"], 9, "", False),
    ("ANGEBOT Lorenzen Obstbaumschnitt", ["ANGEBOT"], -6, "", True),
]

# The demo's second list, so that switching lists has somewhere to go.
PRIVATE_LIST = ("privat", "Privat", "#2f9e6e", ["HEUTE", "WOCHE"])
PRIVATE_TASKS: list[Sample] = [
    ("HEUTE Altglas wegbringen", ["HEUTE"], 0, "", False),
    ("HEUTE Geschenk für Oma bestellen", ["HEUTE"], 1, "", False),
    ("WOCHE Fahrrad zur Inspektion", ["WOCHE"], 4, "Bremsen quietschen", False),
    ("Steuerunterlagen sortieren", [], 12, "", False),
    ("Zahnarzttermin ausmachen", [], None, "", True),
]

# A third list, the allotment club's, which the demo user may read and not
# write: the board shows it and changes nothing on it.
SHARED_LIST = ("Verein", "#8a6d3b", ["OFFEN"])
SHARED_TASKS: list[Sample] = [
    ("OFFEN Vereinsheim streichen", ["OFFEN"], 6, "", False),
    ("OFFEN Sommerfest planen", ["OFFEN"], 20, "Zelt und Bänke", False),
    ("Kassenbericht prüfen", [], 3, "", False),
]

CREATED = "20261101T080000Z"


@dataclass(frozen=True)
class Person:
    """A contact of the demo's address book."""

    key: str
    name: str
    organisation: str
    phone: str
    mail: str
    street: str
    postcode: str
    town: str


PEOPLE: list[Person] = [
    Person(
        "petersen",
        "Kim Petersen",
        "",
        "+49 30 23125 101",
        "kim.petersen@example.org",
        "Am Anger 4a",
        "12345",
        "Lindenau",
    ),
    Person(
        "thomsen",
        "Jo Thomsen",
        "Hof Thomsen",
        "+49 30 23125 102",
        "jo@example.org",
        "Hofweg 2",
        "12345",
        "Lindenau",
    ),
    Person(
        "gemeinde",
        "Bauamt",
        "Gemeinde Lindenau",
        "+49 30 23125 103",
        "bauamt@example.org",
        "Markt 1",
        "12345",
        "Lindenau",
    ),
]

# Which of TASKS is about whom: the task's number, the person's key.
LINKED: dict[int, str] = {1: "petersen", 4: "gemeinde", 5: "thomsen"}

# The task the demo's appointment is made for, and when on the day it is due.
APPOINTMENT_FOR = 5
APPOINTMENT_HOURS = (8, 11)


def escape(text: str) -> str:
    """Escape an iCalendar TEXT value."""
    for plain, escaped in (("\\", "\\\\"), (";", "\\;"), (",", "\\,"), ("\n", "\\n")):
        text = text.replace(plain, escaped)
    return text


def vcards() -> list[tuple[str, str]]:
    """The demo's contacts as ``(file name, vCard)``."""
    cards = []
    for person in PEOPLE:
        given, _, family = person.name.rpartition(" ")
        lines = [
            "BEGIN:VCARD",
            "VERSION:3.0",
            f"UID:davboard-demo-{person.key}",
            f"FN:{escape(person.name)}",
            f"N:{escape(family)};{escape(given)};;;",
            f"TEL;TYPE=CELL:{person.phone}",
            f"EMAIL;TYPE=INTERNET:{person.mail}",
            f"ADR;TYPE=WORK:;;{escape(person.street)};{escape(person.town)};;{person.postcode};",
        ]
        if person.organisation:
            lines.append(f"ORG:{escape(person.organisation)}")
        lines += ["END:VCARD", ""]
        cards.append((f"{person.key}.vcf", "\r\n".join(lines)))
    return cards


def contact_line(person: Person, address: str) -> str:
    """The line that links a task to ``person``, whose vCard is at ``address``."""
    return f'CONTACT;ALTREP="{address}":{escape(person.name)}'


def appointment(today: date, prefix: str = "davboard-demo") -> tuple[str, str]:
    """The demo's appointment as ``(file name, calendar object)``, on ``today``."""
    title = TASKS[APPOINTMENT_FOR - 1][0]
    first, last = APPOINTMENT_HOURS
    uid = f"{prefix}-appointment"
    lines = [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//davboard//demo//EN",
        "BEGIN:VEVENT",
        f"UID:{uid}",
        f"DTSTAMP:{CREATED}",
        f"SUMMARY:{escape(title)}",
        f"DTSTART:{today:%Y%m%d}T{first:02d}0000Z",
        f"DTEND:{today:%Y%m%d}T{last:02d}0000Z",
        "LOCATION:Hofweg 2\\, 12345 Lindenau",
        f"RELATED-TO:{prefix}-{APPOINTMENT_FOR:02d}",
        "END:VEVENT",
        "END:VCALENDAR",
        "",
    ]
    return f"{uid}.ics", "\r\n".join(lines)


def calendars(
    today: date,
    tasks: list[Sample] | None = None,
    prefix: str = "davboard-demo",
    contacts: dict[int, str] | None = None,
) -> list[tuple[str, str]]:
    """Sample tasks as ``(file name, calendar object)``, due around ``today``.

    ``contacts`` gives a task, by its number, the line that links it to a
    contact (``contact_line``): the address is the server's, so the caller
    that knows the server makes it.
    """
    items = []
    for number, (title, tags, due_in, note, completed) in enumerate(tasks or TASKS, start=1):
        uid = f"{prefix}-{number:02d}"
        lines = [
            "BEGIN:VCALENDAR",
            "VERSION:2.0",
            "PRODID:-//davboard//demo//EN",
            "BEGIN:VTODO",
            f"UID:{uid}",
            f"CREATED:{CREATED}",
            f"DTSTAMP:{CREATED}",
            # Changed one after the other, so "last change" has an order to show.
            f"LAST-MODIFIED:202611{number:02d}T090000Z",
            f"SUMMARY:{escape(title)}",
            f"X-APPLE-SORT-ORDER:{number * 1000}",
        ]
        if tags:
            lines.append("CATEGORIES:" + ",".join(escape(tag) for tag in tags))
        if note:
            lines.append(f"DESCRIPTION:{escape(note)}")
        if contacts and number in contacts:
            lines.append(contacts[number])
        if due_in is not None:
            lines.append(f"DUE;VALUE=DATE:{today + timedelta(days=due_in):%Y%m%d}")
        if completed:
            lines += ["STATUS:COMPLETED", f"COMPLETED:{CREATED}", "PERCENT-COMPLETE:100"]
        lines += ["END:VTODO", "END:VCALENDAR", ""]
        items.append((f"{uid}.ics", "\r\n".join(lines)))
    return items


def repeating(today: date, prefix: str = "davboard-privat") -> list[tuple[str, str]]:
    """Two repeating tasks as ``(file name, calendar object)``.

    The first is one weekly task. The second is a weekly task whose next date
    another client moved by a day: one calendar object with two VTODOs, the
    changed date and the series — the kind the board shows and never writes.
    """
    head = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//davboard//demo//EN"]
    start = today + timedelta(days=2)

    def todo(uid: str, title: str, *more: str) -> list[str]:
        return [
            "BEGIN:VTODO",
            f"UID:{uid}",
            f"CREATED:{CREATED}",
            f"DTSTAMP:{CREATED}",
            f"SUMMARY:{escape(title)}",
            *more,
            "END:VTODO",
        ]

    def dates(first: date, due: date) -> list[str]:
        return [f"DTSTART;VALUE=DATE:{first:%Y%m%d}", f"DUE;VALUE=DATE:{due:%Y%m%d}"]

    weekly, moved = f"{prefix}-weekly", f"{prefix}-moved"
    next_week = start + timedelta(days=7)
    objects = {
        weekly: todo(weekly, "Blumen gießen", *dates(start, start), "RRULE:FREQ=WEEKLY"),
        moved: [
            *todo(
                moved,
                "Altpapier rausstellen (verschoben)",
                f"RECURRENCE-ID;VALUE=DATE:{next_week:%Y%m%d}",
                *dates(next_week + timedelta(days=1), next_week + timedelta(days=1)),
            ),
            *todo(moved, "Altpapier rausstellen", *dates(start, start), "RRULE:FREQ=WEEKLY"),
        ],
    }
    return [
        (f"{uid}.ics", "\r\n".join([*head, *lines, "END:VCALENDAR", ""]))
        for uid, lines in objects.items()
    ]
