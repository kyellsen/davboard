"""The throwaway CalDAV server the Rust tests and the demo stand on.

Integration, not system: Radicale runs inside the test process on a loopback
port over a temporary directory, from the locked environment (AGENTS.md,
"Test tiers").
"""

import socket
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
