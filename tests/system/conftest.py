"""What the system tests of the running board share: Radicale, and the binary on it.

`just test-system` builds the frontend and the debug binary first
(local.just, `test-system-local`). `test_board.py` talks to the process over
HTTP, `test_page.py` drives its page in a browser.

The test files take the fixtures by name and import the rest as
`tests.system.conftest`: the name pytest gives this file, from the repository
root, under `--import-mode=importlib`.
"""

import json
import re
import subprocess
import urllib.error
import urllib.request
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import date
from pathlib import Path
from typing import Any

import pytest

from davboard import samples, testserver

BINARY = Path(__file__).resolve().parents[2] / "target" / "debug" / "davboard"
COLUMNS = ["ANFRAGE", "ANGEBOT", "TERMIN"]
TOKEN_HEADER = "x-davboard-token"


@dataclass(frozen=True)
class Board:
    """The running binary and the CalDAV server behind it."""

    port: int
    token: str
    caldav: testserver.Server

    def call(
        self, method: str, path: str, body: object = None, **headers: str
    ) -> tuple[int, dict[str, Any]]:
        """One request to the board; the token goes along unless a header overrides it."""
        sent = {TOKEN_HEADER: self.token, "Content-Type": "application/json", **headers}
        request = urllib.request.Request(
            f"http://127.0.0.1:{self.port}{path}",
            data=None if body is None else json.dumps(body).encode(),
            method=method,
            headers={name: value for name, value in sent.items() if value},
        )
        try:
            with urllib.request.urlopen(request, timeout=10) as response:
                return response.status, json.loads(response.read())
        except urllib.error.HTTPError as error:
            return error.code, json.loads(error.read() or b"{}")

    def card(self, title: str) -> dict[str, Any]:
        """The card with this title, as the board serves it now."""
        _, view = self.call("GET", "/api/board")
        return next(card for card in view["cards"] if card["title"] == title)


def html(port: int) -> str:
    with urllib.request.urlopen(f"http://127.0.0.1:{port}/", timeout=10) as response:
        return str(response.read().decode())


@contextmanager
def started(caldav: testserver.Server, environment: dict[str, str]) -> Iterator[Board]:
    """The binary, running with exactly this environment and nothing inherited.

    It must need no more than its own variables, and no real account, keyring
    or configuration directory can leak in.
    """
    assert BINARY.is_file(), f"{BINARY} is missing — `just test-system` builds it"
    port = testserver.free_port()
    environment = {**environment, "DAVBOARD_PORT": str(port), "DAVBOARD_NO_BROWSER": "1"}
    process = subprocess.Popen([BINARY], env=environment, stdout=subprocess.DEVNULL)
    try:
        testserver.wait_until_listening(port)
        token = re.search(r'name="davboard-token" content="([0-9a-f]{64})"', html(port))
        assert token, "the page carries no token"
        yield Board(port=port, token=token.group(1), caldav=caldav)
    finally:
        process.terminate()
        process.wait(timeout=10)


@pytest.fixture
def caldav() -> Iterator[testserver.Server]:
    """A CalDAV server holding the sample tasks, and a columns file for them."""
    with testserver.running() as server:
        for name, calendar in samples.calendars(date(2027, 1, 30)):
            server.put(name, calendar)
        settings = server.folder / "settings"
        settings.mkdir()
        (settings / "davboard.json").write_text(json.dumps({"columns": COLUMNS}), encoding="utf-8")
        yield server


@pytest.fixture
def board(caldav: testserver.Server) -> Iterator[Board]:
    """The board on an account the environment gives whole, as the demo runs it."""
    with started(caldav, caldav.environment()) as running:
        yield running


@pytest.fixture
def signed_out(caldav: testserver.Server) -> Iterator[Board]:
    """The board as a first start finds it: no account, and no keyring to ask."""
    environment = {
        "DAVBOARD_CONFIG_DIR": str(caldav.folder / "config"),
        "DAVBOARD_NO_KEYRING": "1",
    }
    with started(caldav, environment) as running:
        yield running
