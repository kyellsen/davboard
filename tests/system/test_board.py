"""The built binary, end to end: browser side over HTTP, CalDAV side on Radicale.

What the Rust tests cannot reach is here: the process as it is started, and
the guards on its routes. The binary and the server behind it come from
`conftest.py`; the page itself is driven in `test_page.py`.
"""

import socket
import time
from datetime import date

import pytest
from tests.system.conftest import COLUMNS, TOKEN_HEADER, Board

from davboard import samples, testserver

pytestmark = [pytest.mark.system, pytest.mark.timeout(60)]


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
    # Rule 3, the catch-all: RECHNUNG is in capitals but names no column, so
    # it is no keyword, and loading wrote no tag for it.
    assert by_title["RECHNUNG Schmidt Kronenpflege"] is None
    assert board.card("RECHNUNG Schmidt Kronenpflege")["tags"] == []
    assert by_title["Seilprüfung dokumentieren"] is None


def test_the_page_links_a_contact_and_makes_an_appointment(board: Board) -> None:
    board.caldav.make_book(name="Kontakte")
    for name, vcard in samples.vcards():
        board.caldav.put_contact(name, vcard)
    board.caldav.make_calendar(name="Termine")
    card = board.card("TERMIN Thomsen Fällung Fichte")

    status, found = board.call("POST", "/api/contacts/search", {"text": "thomsen"})
    assert (status, [person["name"] for person in found["contacts"]]) == (200, ["Jo Thomsen"])
    jo = found["contacts"][0]
    status, view = board.call(
        "PATCH",
        "/api/tasks",
        {
            "href": card["href"],
            "etag": card["etag"],
            "changes": {"contacts": [{"name": jo["name"], "href": jo["href"]}]},
        },
    )
    assert status == 200, view
    assert view["people"] == {jo["href"]: jo}
    assert board.card(card["title"])["contacts"] == [{"name": "Jo Thomsen", "href": jo["href"]}]

    status, offered = board.call("GET", "/api/calendars")
    assert (status, [entry["name"] for entry in offered["calendars"]]) == (200, ["Termine"])
    status, view = board.call("POST", "/api/events", {"href": card["href"], "event": {}})
    assert status == 422, view
    status, view = board.call("PUT", "/api/calendar", {"href": testserver.CALENDAR_PATH})
    assert (status, view["calendar"]) == (200, testserver.CALENDAR_PATH)
    status, view = board.call(
        "POST",
        "/api/events",
        {"href": card["href"], "event": {"start": "2027-02-03T08:00:00Z", "location": "Lindenau"}},
    )
    assert status == 200, view
    (event,) = view["events"][card["uid"]]
    assert (event["start"], event["end"], event["location"]) == (
        "2027-02-03T08:00:00Z",
        "2027-02-03T09:00:00Z",
        "Lindenau",
    )

    status, _ = board.call("DELETE", "/api/events", {"href": event["href"], "etag": "stale"})
    assert status == 409
    status, view = board.call(
        "DELETE", "/api/events", {"href": event["href"], "etag": event["etag"]}
    )
    assert (status, view["events"]) == (200, {})
    status, view = board.call("PUT", "/api/calendar", {"href": None})
    assert (status, view["calendar"]) == (200, None)


def test_cards_carry_their_last_change_and_completed_ones_come_last(board: Board) -> None:
    _, view = board.call("GET", "/api/board")

    done = [card["completed"] for card in view["cards"]]
    assert done == sorted(done)
    assert all(card["modified"].endswith("Z") for card in view["cards"])


def test_each_list_has_its_own_columns_and_switching_shows_the_other(board: Board) -> None:
    other = f"/{testserver.USER}/home/"
    board.caldav.make_list(other, "Home", "#2f9e6e")
    for name, calendar in samples.calendars(date.today(), samples.PRIVATE_TASKS, "home"):
        board.caldav.put(name, calendar, other)

    assert board.call("GET", "/api/board")[1]["columns"] == COLUMNS
    _, lists = board.call("GET", "/api/lists")
    assert [(entry["name"], entry["color"]) for entry in lists["lists"]] == [
        ("Home", "#2f9e6e"),
        ("Tasks", testserver.LIST_COLOUR),
    ]

    status, state = board.call("PUT", "/api/list", {"href": other})
    assert (status, state["list"], state["list_name"]) == (200, other, "Home")
    _, view = board.call("GET", "/api/board")
    assert (view["list"], view["columns"]) == (other, [])
    assert len(view["cards"]) == len(samples.PRIVATE_TASKS)
    _, view = board.call("PUT", "/api/columns", {"columns": ["HEUTE"]})
    assert view["columns"] == ["HEUTE"]

    board.call("PUT", "/api/list", {"href": testserver.LIST_PATH})
    _, view = board.call("GET", "/api/board")
    assert (view["list"], view["columns"]) == (testserver.LIST_PATH, COLUMNS)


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


def test_a_first_start_leads_from_sign_in_over_the_list_to_the_board(signed_out: Board) -> None:
    status, state = signed_out.call("GET", "/api/state")
    assert status == 200
    assert state["stage"] == "login"
    assert state["keyring"] is False
    status, answer = signed_out.call("GET", "/api/board")
    assert (status, answer["error"]) == (409, "setup")

    # Any CalDAV server: address, user name and app password, proven before stored.
    account = {"server": signed_out.caldav.url, "user": testserver.USER}
    status, answer = signed_out.call("POST", "/api/login/password", {**account, "password": ""})
    assert (status, answer["error"]) == (422, "invalid")
    status, state = signed_out.call(
        "POST", "/api/login/password", {**account, "password": testserver.PASSWORD}
    )
    assert status == 200
    assert (state["stage"], state["user"]) == ("list", testserver.USER)
    status, answer = signed_out.call("GET", "/api/board")
    assert (status, answer["error"]) == (409, "setup")

    status, lists = signed_out.call("GET", "/api/lists")
    assert status == 200
    assert lists == {
        "chosen": "",
        "lists": [
            {
                "href": testserver.LIST_PATH,
                "name": "Tasks",
                "color": testserver.LIST_COLOUR,
                "read_only": False,
            }
        ],
    }
    status, answer = signed_out.call("PUT", "/api/list", {"href": "/demo/elsewhere/"})
    assert status != 200
    status, state = signed_out.call("PUT", "/api/list", {"href": testserver.LIST_PATH})
    assert (status, state["stage"]) == (200, "board")

    status, view = signed_out.call("GET", "/api/board")
    assert status == 200
    assert len(view["cards"]) == len(samples.TASKS)
    # Without DAVBOARD_SETTINGS_DIR the columns live beside the account: none yet.
    assert view["columns"] == []

    # The account is on disk, the password is not.
    stored = (signed_out.caldav.folder / "config" / "account.json").read_text(encoding="utf-8")
    assert testserver.USER in stored
    assert "password" not in stored.lower()

    status, state = signed_out.call("POST", "/api/logout")
    assert (status, state["stage"], state["left_behind"]) == (200, "login", None)
    assert not (signed_out.caldav.folder / "config" / "account.json").exists()
    assert signed_out.call("GET", "/api/board")[0] == 409


def test_an_address_without_tls_is_refused_before_a_password_is_sent(signed_out: Board) -> None:
    login = {"server": "http://cloud.example/remote.php/dav", "user": "kim", "password": "secret"}

    status, answer = signed_out.call("POST", "/api/login/password", login)

    assert (status, answer["error"]) == (422, "invalid")
    assert "unencrypted" in answer["message"]
    assert signed_out.call("GET", "/api/state")[1]["stage"] == "login"


def test_an_account_from_the_environment_cannot_be_signed_out(board: Board) -> None:
    status, state = board.call("GET", "/api/state")
    assert (status, state["stage"], state["fixed"]) == (200, "board", True)

    assert board.call("POST", "/api/logout")[0] != 200
    assert board.call("GET", "/api/board")[0] == 200
