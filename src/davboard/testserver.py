"""Radicale on a loopback port, with one task list, gone when the block ends.

Called by: ``python -m davboard`` (``__main__.py``) and the Python tests.

Radicale runs in a thread of this process, not as a child: whoever started
this process and kills it takes the server with it, so a test run that dies
leaves nothing listening.
"""

import socket
import tempfile
import threading
import time
import urllib.request
from base64 import b64encode
from collections.abc import Callable, Generator
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path

from radicale import config as radicale_config
from radicale import server as radicale_server

USER = "demo"
PASSWORD = "demo"  # Radicale runs with auth type "none"; any password passes
LIST_PATH = f"/{USER}/tasks/"

LIST_NAME = "Tasks"
LIST_COLOUR = "#0082c9"

# What the demo and the tests add beside the task list: an address book the
# tasks' contacts are looked up in, and a calendar appointments are made in.
BOOK_PATH = f"/{USER}/contacts/"
CALENDAR_PATH = f"/{USER}/calendar/"

# A task list the demo user may read and not write, as one shared with it
# read-only is. Nothing is there until ``OWNER`` — who may write everywhere —
# makes it (``Server.make_list(..., user=OWNER)``).
OWNER = "owner"
SHARED_PATH = f"/{USER}/shared/"

# Radicale's "owner_only" for everyone, spelled out, with the two rules above
# in front: the first section that matches a request decides.
RIGHTS = """\
[owner]
user: owner
collection: .*
permissions: RrWw

[shared]
user: .+
collection: {user}/shared(/.*)?
permissions: r

[root]
user: .+
collection:
permissions: R

[principal]
user: .+
collection: {user}
permissions: RW

[collections]
user: .+
collection: {user}/[^/]+
permissions: rw
"""

MKCALENDAR = """<?xml version="1.0" encoding="utf-8"?>
<C:mkcalendar xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"
              xmlns:I="http://apple.com/ns/ical/">
  <D:set><D:prop>
    <D:displayname>{name}</D:displayname>
    <I:calendar-color>{colour}</I:calendar-color>
    <C:supported-calendar-component-set><C:comp name="{component}"/></C:supported-calendar-component-set>
  </D:prop></D:set>
</C:mkcalendar>"""

MKBOOK = """<?xml version="1.0" encoding="utf-8"?>
<D:mkcol xmlns:D="DAV:" xmlns:CR="urn:ietf:params:xml:ns:carddav">
  <D:set><D:prop>
    <D:resourcetype><D:collection/><CR:addressbook/></D:resourcetype>
    <D:displayname>{name}</D:displayname>
  </D:prop></D:set>
</D:mkcol>"""


@dataclass(frozen=True)
class Server:
    """Where the running server is and what it stores under."""

    url: str
    folder: Path
    # Stops the server before the block ends, as a server that goes away
    # does; the block's end then has nothing left to stop.
    stop: Callable[[], None] = field(default=lambda: None, repr=False, compare=False)

    def environment(self) -> dict[str, str]:
        """The board's configuration for this server, as environment variables."""
        return {
            "DAVBOARD_URL": self.url,
            "DAVBOARD_USER": USER,
            "DAVBOARD_PASS": PASSWORD,
            "DAVBOARD_LIST": LIST_PATH,
            "DAVBOARD_SETTINGS_DIR": str(self.folder / "settings"),
            # A fixed account reads no account file; this keeps a signed-out
            # run (the variables above left out) off the real one as well.
            "DAVBOARD_CONFIG_DIR": str(self.folder / "config"),
        }

    def request(
        self, method: str, path: str, body: str = "", *, user: str = USER, **headers: str
    ) -> bytes:
        """Send one request, as the demo user or as ``user``; the response body."""
        credentials = b64encode(f"{user}:{PASSWORD}".encode()).decode()
        request = urllib.request.Request(
            self.url.rstrip("/") + path,
            data=body.encode() or None,
            method=method,
            headers={"Authorization": f"Basic {credentials}", **headers},
        )
        with urllib.request.urlopen(request, timeout=10) as response:
            return bytes(response.read())

    def put(
        self, name: str, calendar: str, list_path: str = LIST_PATH, *, user: str = USER
    ) -> None:
        """Store one calendar object in a task list."""
        content = {"Content-Type": "text/calendar"}
        self.request("PUT", f"{list_path}{name}", calendar, user=user, **content)

    def make_list(self, path: str, name: str, colour: str, *, user: str = USER) -> None:
        """Create one more task list beside the one at ``LIST_PATH``."""
        body = MKCALENDAR.format(name=name, colour=colour, component="VTODO")
        self.request("MKCALENDAR", path, body, user=user, **{"Content-Type": "text/xml"})

    def make_calendar(self, path: str = CALENDAR_PATH, name: str = "Calendar") -> None:
        """Create a calendar that holds appointments."""
        body = MKCALENDAR.format(name=name, colour="#b5651d", component="VEVENT")
        self.request("MKCALENDAR", path, body, **{"Content-Type": "text/xml"})

    def make_book(self, path: str = BOOK_PATH, name: str = "Contacts") -> None:
        """Create an address book."""
        self.request("MKCOL", path, MKBOOK.format(name=name), **{"Content-Type": "text/xml"})

    def put_contact(self, name: str, vcard: str, book: str = BOOK_PATH) -> str:
        """Store one vCard in an address book; the address a task links it by."""
        self.request("PUT", f"{book}{name}", vcard, **{"Content-Type": "text/vcard"})
        return f"{self.url.rstrip('/')}{book}{name}"


def free_port() -> int:
    """A port nothing listens on right now."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


@contextmanager
def running(port: int = 0) -> Generator[Server]:
    """Run Radicale with an empty task list at ``LIST_PATH`` for the block."""
    port = port or free_port()
    with tempfile.TemporaryDirectory(prefix="davboard-radicale-") as folder:
        rights = Path(folder) / "rights"
        rights.write_text(RIGHTS, encoding="utf-8")
        configuration = radicale_config.load()
        configuration.update(
            {
                "server": {"hosts": f"127.0.0.1:{port}"},
                "storage": {"filesystem_folder": folder},
                "auth": {"type": "none"},
                "rights": {"type": "from_file", "file": str(rights)},
                "logging": {"level": "error"},
            },
            "davboard test server",
            privileged=True,
        )
        stop_reader, stop_writer = socket.socketpair()
        thread = threading.Thread(
            target=radicale_server.serve, args=(configuration, stop_reader), daemon=True
        )
        thread.start()

        def stop() -> None:
            stop_writer.close()
            thread.join(timeout=5)

        server = Server(url=f"http://127.0.0.1:{port}/", folder=Path(folder), stop=stop)
        try:
            wait_until_listening(port)
            server.make_list(LIST_PATH, LIST_NAME, LIST_COLOUR)
            yield server
        finally:
            stop()
            stop_reader.close()


def wait_until_listening(port: int, seconds: float = 10.0) -> None:
    """Return once the port accepts a connection; raise when it never does."""
    deadline = time.monotonic() + seconds
    while True:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                return
        except OSError:
            if time.monotonic() > deadline:
                raise TimeoutError(f"Radicale did not listen on 127.0.0.1:{port}") from None
            time.sleep(0.05)
