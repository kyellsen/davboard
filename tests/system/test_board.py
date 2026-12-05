"""The built binary, end to end: browser side over HTTP, CalDAV side on Radicale.

`just test-system` builds the frontend and the debug binary first
(local.just, `test-system-local`). What the Rust tests cannot reach is here:
the process as it is started, its page, and the guards on its routes.
"""

import json
import re
import socket
import subprocess
import time
import urllib.error
import urllib.request
from collections.abc import Iterator
from dataclasses import dataclass
from datetime import date
from pathlib import Path
from typing import Any

import pytest

from davboard import samples, testserver

BINARY = Path(__file__).resolve().parents[2] / "target" / "debug" / "davboard"
COLUMNS = ["ANFRAGE", "ANGEBOT", "TERMIN"]
TOKEN_HEADER = "x-davboard-token"

pytestmark = [pytest.mark.system, pytest.mark.timeout(60)]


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


def page(port: int) -> str:
    with urllib.request.urlopen(f"http://127.0.0.1:{port}/", timeout=10) as response:
        return str(response.read().decode())


@pytest.fixture
def board() -> Iterator[Board]:
    assert BINARY.is_file(), f"{BINARY} is missing — `just test-system` builds it"
    with testserver.running() as caldav:
        for name, calendar in samples.calendars(date(2027, 1, 30)):
            caldav.put(name, calendar)
        settings = caldav.folder / "settings"
        settings.mkdir()
        (settings / "davboard.json").write_text(json.dumps({"columns": COLUMNS}), encoding="utf-8")
        port = testserver.free_port()
        # The whole environment, nothing inherited: the binary must need no
        # more than its own variables, and no real account can leak in.
        environment = {
            **caldav.environment(),
            "DAVBOARD_PORT": str(port),
            "DAVBOARD_NO_BROWSER": "1",
        }
        process = subprocess.Popen([BINARY], env=environment, stdout=subprocess.DEVNULL)
        try:
            testserver.wait_until_listening(port)
            token = re.search(r'name="davboard-token" content="([0-9a-f]{64})"', page(port))
            assert token, "the page carries no token"
            yield Board(port=port, token=token.group(1), caldav=caldav)
        finally:
            process.terminate()
            process.wait(timeout=10)


def test_the_board_serves_the_list_in_its_columns(board: Board) -> None:
    status, view = board.call("GET", "/api/board")

    assert status == 200
    assert view["columns"] == COLUMNS
    assert view["list"] == testserver.LIST_PATH
    assert len(view["cards"]) == len(samples.TASKS)
    by_title = {card["title"]: card["column"] for card in view["cards"]}
    # Rule 1, the title: no tag, yet in the column its first word names.
    assert by_title["ANFRAGE Kita Sonnenweg Spielplatz"] == "ANFRAGE"
    # Rule 2, the tag: no keyword in the title.
    assert by_title["Baumkataster Friedhof ergänzen"] == "TERMIN"
    # Rule 3, the catch-all: RECHNUNG is a keyword but no column.
    assert by_title["RECHNUNG Schmidt Kronenpflege"] is None
    assert by_title["Seilprüfung dokumentieren"] is None


def test_a_write_reaches_the_server_and_a_stale_one_is_refused(board: Board) -> None:
    card = board.card("Seilprüfung dokumentieren")
    address = {"href": card["href"], "etag": card["etag"]}

    status, _ = board.call("PATCH", "/api/tasks", {**address, "changes": {"completed": True}})
    assert status == 200
    stored = board.caldav.request("GET", card["href"]).decode()
    assert "STATUS:COMPLETED" in stored
    assert "SUMMARY:Seilprüfung dokumentieren" in stored

    # The page still holds the version from before its own write.
    status, answer = board.call("PATCH", "/api/tasks", {**address, "changes": {"title": "Lost"}})
    assert status == 409
    assert answer["error"] == "conflict"
    assert "Lost" not in board.caldav.request("GET", card["href"]).decode()


def test_requests_without_the_page_s_token_are_refused(board: Board) -> None:
    card = board.card("Seilprüfung dokumentieren")
    delete = {"href": card["href"], "etag": card["etag"]}

    for headers in ({TOKEN_HEADER: ""}, {TOKEN_HEADER: "0" * 64}):
        assert board.call("GET", "/api/board", **headers)[0] == 403
        assert board.call("DELETE", "/api/tasks", delete, **headers)[0] == 403
    assert board.card("Seilprüfung dokumentieren")["etag"] == card["etag"]


def test_another_site_is_refused_even_with_the_token(board: Board) -> None:
    card = board.card("Seilprüfung dokumentieren")
    delete = {"href": card["href"], "etag": card["etag"]}

    assert board.call("DELETE", "/api/tasks", delete, Origin="https://example.org")[0] == 403
    assert board.call("DELETE", "/api/tasks", delete, Origin="null")[0] == 403
    own = f"http://127.0.0.1:{board.port}"
    assert board.call("GET", "/api/board", Origin=own)[0] == 200
    assert board.card("Seilprüfung dokumentieren")["etag"] == card["etag"]


def test_another_host_name_is_refused(board: Board) -> None:
    """DNS rebinding: a foreign name that resolves to 127.0.0.1 gets nothing, not even the page."""
    for path in ("/", "/api/board"):
        with socket.create_connection(("127.0.0.1", board.port), timeout=5) as connection:
            connection.sendall(
                f"GET {path} HTTP/1.1\r\nHost: evil.example:{board.port}\r\n"
                f"{TOKEN_HEADER}: {board.token}\r\nConnection: close\r\n\r\n".encode()
            )
            deadline = time.monotonic() + 5
            answer = b""
            while b"\r\n" not in answer and time.monotonic() < deadline:
                answer += connection.recv(4096)
        assert answer.split(b"\r\n", 1)[0].split()[1] == b"403", answer[:200]
