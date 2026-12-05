"""The demo's tasks: a tree-care business's week, dated around a given day.

Called by: ``python -m davboard demo`` and the tests.

The titles are German on purpose: the stage keywords the board reads from a
title (ANFRAGE, ANGEBOT, TERMIN) are the words the business uses, and the demo
shows the board as it will look in use. The people are invented.
"""

from datetime import date, timedelta

# (title, tags, days until due or None, note, completed)
Sample = tuple[str, list[str], int | None, str, bool]

TASKS: list[Sample] = [
    ("ANFRAGE Petersen Kirschbaum", ["ANFRAGE"], 2, "Ruft zurück, Rückschnitt am Haus", False),
    ("ANFRAGE Kita Sonnenweg Spielplatz", [], None, "Totholz über der Schaukel", False),
    ("ANGEBOT Müller Weide", ["ANGEBOT", "Privat"], -1, "Zufahrt über den Hof", False),
    ("ANGEBOT Gemeinde Lindenallee", ["ANGEBOT", "Kommune"], 5, "", False),
    ("TERMIN Hansen Fällung Fichte", ["TERMIN"], 0, "Hubsteiger bestellt", False),
    ("RECHNUNG Schmidt Kronenpflege", [], 7, "", False),
    ("Kettensäge zur Wartung", ["Werkstatt"], 3, "", False),
    ("Seilprüfung dokumentieren", [], None, "", False),
    ("Baumkataster Friedhof ergänzen", ["TERMIN", "Kommune"], 9, "", False),
    ("ANGEBOT Clausen Obstbaumschnitt", ["ANGEBOT"], -6, "", True),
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

CREATED = "20261101T080000Z"


def escape(text: str) -> str:
    """Escape an iCalendar TEXT value."""
    for plain, escaped in (("\\", "\\\\"), (";", "\\;"), (",", "\\,"), ("\n", "\\n")):
        text = text.replace(plain, escaped)
    return text


def calendars(
    today: date, tasks: list[Sample] | None = None, prefix: str = "davboard-demo"
) -> list[tuple[str, str]]:
    """Sample tasks as ``(file name, calendar object)``, due around ``today``."""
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
        if due_in is not None:
            lines.append(f"DUE;VALUE=DATE:{today + timedelta(days=due_in):%Y%m%d}")
        if completed:
            lines += ["STATUS:COMPLETED", f"COMPLETED:{CREATED}", "PERCENT-COMPLETE:100"]
        lines += ["END:VTODO", "END:VCALENDAR", ""]
        items.append((f"{uid}.ics", "\r\n".join(lines)))
    return items
