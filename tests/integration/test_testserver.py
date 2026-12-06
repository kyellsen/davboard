"""The throwaway CalDAV server the Rust tests and the demo stand on.

Integration, not system: Radicale runs inside the test process on a loopback
port over a temporary directory, from the locked environment (AGENTS.md,
"Test tiers").
"""

import re
import socket
import urllib.error
from datetime import date

import pytest

from davboard import samples, testserver


@pytest.mark.integration
def test_the_server_keeps_what_it_is_given_and_reports_the_task_list() -> None:
    with testserver.running() as server:
        for name, calendar in samples.calendars(date(2027, 1, 30)):
            server.put(name, calendar)

        stored = server.request("GET", f"{testserver.LIST_PATH}davboard-demo-01.ics").decode()
        listing = server.request(
            "PROPFIND", testserver.LIST_PATH, **{"Depth": "1", "Content-Type": "text/xml"}
        ).decode()

    assert "SUMMARY:ANFRAGE Petersen Kirschbaum" in stored
    assert listing.count(".ics</") == len(samples.TASKS)
    assert "VTODO" in listing


@pytest.mark.integration
def test_the_server_is_gone_when_the_block_ends() -> None:
    port = testserver.free_port()
    with testserver.running(port) as server:
        assert server.url == f"http://127.0.0.1:{port}/"
        folder = server.folder
        assert folder.is_dir()

    assert not folder.exists()
    with pytest.raises(OSError), socket.create_connection(("127.0.0.1", port), timeout=0.5):
        pass


@pytest.mark.integration
def test_the_environment_names_the_server_and_no_real_account() -> None:
    with testserver.running() as server:
        environment = server.environment()

    assert environment["DAVBOARD_URL"] == server.url
    assert environment["DAVBOARD_LIST"] == testserver.LIST_PATH
    assert environment["DAVBOARD_SETTINGS_DIR"].startswith(str(server.folder))


@pytest.mark.integration
def test_the_shared_list_is_read_by_the_demo_user_and_written_by_its_owner_alone() -> None:
    name, calendar = samples.calendars(date(2027, 1, 30))[0]
    privileges = '<propfind xmlns="DAV:"><prop><current-user-privilege-set/></prop></propfind>'
    xml = {"Depth": "0", "Content-Type": "text/xml"}
    shared, owner = testserver.SHARED_PATH, testserver.OWNER
    with testserver.running() as server:
        # Nobody but the owner makes it or writes it.
        with pytest.raises(urllib.error.HTTPError) as refused:
            server.make_list(shared, "Shared", "#8a6d3b")
        assert refused.value.code == 403
        server.make_list(shared, "Shared", "#8a6d3b", user=owner)
        server.put(name, calendar, shared, user=owner)
        for write in (
            lambda: server.put("other.ics", calendar, shared),
            lambda: server.put(name, calendar, shared),
            lambda: server.request("DELETE", f"{shared}{name}"),
        ):
            with pytest.raises(urllib.error.HTTPError) as refused:
                write()
            assert refused.value.code == 403

        # The demo user reads it, and is told that reading is all.
        assert "SUMMARY:" in server.request("GET", f"{shared}{name}").decode()
        on_shared = server.request("PROPFIND", shared, privileges, **xml).decode()
        on_own = server.request("PROPFIND", testserver.LIST_PATH, privileges, **xml).decode()

    def granted(answer: str) -> set[str]:
        return set(re.findall(r"<privilege>\s*<(?:\w+:)?([\w-]+)", answer))

    assert granted(on_shared) == {"read", "read-free-busy"}
    assert {"write", "write-content", "all"} <= granted(on_own)
