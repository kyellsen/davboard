"""Start the throwaway CalDAV server. Called by: just demo, the Rust tests.

python -m davboard serve            an empty task list; prints one line,
                                    ``READY <url> <list path>``, and runs
                                    until its standard input closes
python -m davboard demo -- <cmd>    two task lists with sample tasks and
                                    a third the account may only read, an
                                    address book the tasks link to, a
                                    calendar with an appointment, and a
                                    settings directory with the lists'
                                    columns; runs <cmd> with the board's
                                    environment pointing at all of it,
                                    and stops when <cmd> ends
"""

import contextlib
import json
import os
import subprocess
import sys
from datetime import date

from davboard import samples, testserver

DEMO_COLUMNS = ["ANFRAGE", "ANGEBOT", "TERMIN"]


def serve() -> int:
    with testserver.running() as server:
        print(f"READY {server.url} {testserver.LIST_PATH}", flush=True)
        with contextlib.suppress(KeyboardInterrupt):
            sys.stdin.read()
    return 0


def demo(command: list[str]) -> int:
    with testserver.running() as server:
        today = date.today()
        server.make_book(name="Kontakte")
        addresses = {
            person.key: server.put_contact(name, card)
            for person, (name, card) in zip(samples.PEOPLE, samples.vcards(), strict=True)
        }
        people = {person.key: person for person in samples.PEOPLE}
        contacts = {
            number: samples.contact_line(people[key], addresses[key])
            for number, key in samples.LINKED.items()
        }
        for name, calendar in samples.calendars(today, contacts=contacts):
            server.put(name, calendar)
        server.make_calendar(name="Termine")
        name, event = samples.appointment(today)
        server.put(name, event, testserver.CALENDAR_PATH)
        folder, title, colour, columns = samples.PRIVATE_LIST
        private = f"/{testserver.USER}/{folder}/"
        server.make_list(private, title, colour)
        for name, calendar in samples.calendars(today, samples.PRIVATE_TASKS, "davboard-privat"):
            server.put(name, calendar, private)
        for name, calendar in samples.repeating(today):
            server.put(name, calendar, private)
        # Made and filled by its owner; the demo user may only read it.
        title, colour, shared_columns = samples.SHARED_LIST
        shared, owner = testserver.SHARED_PATH, testserver.OWNER
        server.make_list(shared, title, colour, user=owner)
        for name, calendar in samples.calendars(today, samples.SHARED_TASKS, "davboard-verein"):
            server.put(name, calendar, shared, user=owner)
        environment = server.environment()
        settings = server.folder / "settings"
        settings.mkdir()
        (settings / "davboard.json").write_text(
            json.dumps(
                {
                    "lists": {
                        testserver.LIST_PATH.rstrip("/"): {
                            "columns": DEMO_COLUMNS,
                            "calendar": testserver.CALENDAR_PATH,
                        },
                        private.rstrip("/"): {"columns": columns},
                        shared.rstrip("/"): {"columns": shared_columns},
                    }
                }
            ),
            encoding="utf-8",
        )
        print(f"demo CalDAV server on {server.url} — nothing here is kept", flush=True)
        try:
            return subprocess.run(
                command, env={**os.environ, **environment}, check=False
            ).returncode
        except KeyboardInterrupt:
            return 130


def main() -> int:
    match sys.argv[1:]:
        case ["serve"]:
            return serve()
        case ["demo", "--", *command] if command:
            return demo(command)
        case _:
            print(__doc__)
            return 2


if __name__ == "__main__":
    sys.exit(main())
