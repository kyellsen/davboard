"""Start the throwaway CalDAV server. Called by: just demo, the Rust tests.

python -m davboard serve            an empty task list; prints one line,
                                    ``READY <url> <list path>``, and runs
                                    until its standard input closes
python -m davboard demo -- <cmd>    two task lists with sample tasks and a
                                    settings directory with their columns;
                                    runs <cmd> with the board's
                                    environment pointing at both, and
                                    stops when <cmd> ends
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
        for name, calendar in samples.calendars(today):
            server.put(name, calendar)
        folder, title, colour, columns = samples.PRIVATE_LIST
        private = f"/{testserver.USER}/{folder}/"
        server.make_list(private, title, colour)
        for name, calendar in samples.calendars(today, samples.PRIVATE_TASKS, "davboard-privat"):
            server.put(name, calendar, private)
        environment = server.environment()
        settings = server.folder / "settings"
        settings.mkdir()
        (settings / "davboard.json").write_text(
            json.dumps(
                {
                    "lists": {
                        testserver.LIST_PATH.rstrip("/"): {"columns": DEMO_COLUMNS},
                        private.rstrip("/"): {"columns": columns},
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
