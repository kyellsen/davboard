"""The command line of the built binary, as an agent uses it.

Every command answers in JSON and with an exit code per kind of failure; the
account comes from the environment, so no keyring and no account file is
touched. `just test-system` builds the binary first.
"""

import json
import subprocess
from collections.abc import Iterator
from dataclasses import dataclass
from datetime import date
from pathlib import Path
from typing import Any

import pytest

from davboard import samples, testserver

BINARY = Path(__file__).resolve().parents[2] / "target" / "debug" / "davboard"
COLUMNS = ["ANFRAGE", "ANGEBOT", "TERMIN"]

pytestmark = [pytest.mark.system, pytest.mark.timeout(60)]


@dataclass(frozen=True)
class Cli:
    """The binary and the environment it is run in."""

    environment: dict[str, str]
    caldav: testserver.Server

    def run(self, *arguments: str, stdin: str = "") -> tuple[int, Any]:
        """One command: its exit code and the JSON it printed — the answer, or the failure."""
        done = subprocess.run(
            [BINARY, *arguments],
            env=self.environment,
            input=stdin,
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        printed = done.stdout if done.returncode == 0 else done.stderr
        return done.returncode, json.loads(printed)

    def ok(self, *arguments: str) -> Any:
        code, answer = self.run(*arguments)
        assert code == 0, answer
        return answer


@pytest.fixture
def caldav() -> Iterator[testserver.Server]:
    with testserver.running() as server:
        for name, calendar in samples.calendars(date(2027, 1, 30)):
            server.put(name, calendar)
        yield server


@pytest.fixture
def cli(caldav: testserver.Server) -> Cli:
    assert BINARY.is_file(), f"{BINARY} is missing — `just test-system` builds it"
    cli = Cli(environment=caldav.environment(), caldav=caldav)
    assert cli.ok("columns", "set", *COLUMNS)["columns"] == COLUMNS
    return cli


@pytest.fixture
def signed_out(caldav: testserver.Server) -> Cli:
    """No account and no keyring: what an agent finds before anyone signed in."""
    environment = {
        "DAVBOARD_CONFIG_DIR": str(caldav.folder / "config"),
        "DAVBOARD_NO_KEYRING": "1",
    }
    return Cli(environment=environment, caldav=caldav)


def test_status_and_lists_describe_the_account(cli: Cli) -> None:
    status = cli.ok("status")
    assert (status["stage"], status["user"], status["list"]) == (
        "board",
        testserver.USER,
        testserver.LIST_PATH,
    )
    assert "password" not in json.dumps(status).lower()
    assert cli.ok("lists") == [
        {
            "chosen": True,
            "href": testserver.LIST_PATH,
            "name": "Tasks",
            "color": testserver.LIST_COLOUR,
        }
    ]


def test_cards_are_listed_by_column(cli: Cli) -> None:
    everything = cli.ok("cards", "--all")
    assert everything["columns"] == COLUMNS
    assert len(everything["cards"]) == len(samples.TASKS)

    quotations = cli.ok("cards", "--column", "angebot")["cards"]
    assert quotations
    assert {card["column"] for card in quotations} == {"ANGEBOT"}
    assert all(
        card["title"].startswith("ANGEBOT ") or "ANGEBOT" in card["tags"] for card in quotations
    )
    loose = cli.ok("cards", "--no-column")["cards"]
    assert {card["column"] for card in loose} == {None}
    assert not any(card["completed"] for card in loose)


def test_a_card_goes_through_its_whole_life(cli: Cli) -> None:
    card = cli.ok(
        "add", "Müller Weide", "--column", "ANGEBOT", "--due", "2027-02-03", "--tag", "Stammkunde"
    )
    uid = card["uid"]
    assert (card["title"], card["column"], card["due"]) == (
        "ANGEBOT Müller Weide",
        "ANGEBOT",
        "2027-02-03",
    )
    assert card["tags"] == ["ANGEBOT", "Stammkunde"]

    # The stage rules are the board's: the move rewrites keyword and tag.
    moved = cli.ok("move", uid, "--column", "termin")
    assert (moved["title"], moved["column"], moved["tags"]) == (
        "TERMIN Müller Weide",
        "TERMIN",
        ["TERMIN", "Stammkunde"],
    )
    first = cli.ok("cards", "--column", "TERMIN")["cards"][0]
    assert (
        cli.ok("move", uid, "--column", "TERMIN", "--before", first["uid"])["sort"] < first["sort"]
    )

    edited = cli.ok(
        "edit", uid, "--note", "Ruft zurück", "--add-tag", "Eilt", "--remove-tag", "stammkunde"
    )
    assert (edited["note"], edited["tags"]) == ("Ruft zurück", ["TERMIN", "Eilt"])
    cleared = cli.ok("edit", uid, "--note", "", "--due", "")
    assert (cleared["note"], cleared["due"]) == ("", None)
    assert cli.ok("complete", uid)["completed"] is True
    assert uid not in {card["uid"] for card in cli.ok("cards")["cards"]}
    assert cli.ok("reopen", uid)["completed"] is False
    assert cli.ok("move", uid, "--no-column")["title"] == "Müller Weide"

    stored = cli.caldav.request("GET", moved["href"]).decode()
    assert "SUMMARY:Müller Weide" in stored
    assert cli.ok("delete", uid) == {"deleted": uid, "title": "Müller Weide"}
    assert uid not in {card["uid"] for card in cli.ok("cards", "--all")["cards"]}


def test_columns_are_changed_from_the_command_line(cli: Cli) -> None:
    assert cli.ok("columns", "add", "RECHNUNG")["columns"] == [*COLUMNS, "RECHNUNG"]
    # RECHNUNG was a keyword without a column; now its card stands in it.
    assert [card["title"] for card in cli.ok("cards", "--column", "RECHNUNG")["cards"]] == [
        "RECHNUNG Schmidt Kronenpflege"
    ]
    assert cli.ok("columns", "rename", "RECHNUNG", "ABRECHNUNG")["columns"][-1] == "ABRECHNUNG"
    assert [card["title"] for card in cli.ok("cards", "--column", "ABRECHNUNG")["cards"]] == [
        "ABRECHNUNG Schmidt Kronenpflege"
    ]
    assert cli.ok("columns", "remove", "abrechnung")["columns"] == COLUMNS


def test_each_kind_of_failure_has_its_exit_code(cli: Cli) -> None:
    card = cli.ok("cards", "--no-column")["cards"][0]

    code, failure = cli.run("move", "no-such-card", "--column", "TERMIN")
    assert (code, failure["error"]) == (6, "not_found")
    code, failure = cli.run("move", card["uid"], "--column", "NIRGENDS")
    assert (code, failure["error"]) == (6, "not_found")
    assert "ANFRAGE, ANGEBOT, TERMIN" in failure["message"]
    code, failure = cli.run("edit", card["uid"], "--title", "Lost", "--if-etag", "stale")
    assert (code, failure["error"]) == (5, "conflict")
    code, failure = cli.run("columns", "add", "Zwei Worte")
    assert (code, failure["error"]) == (7, "invalid")
    code, failure = cli.run("use", "Nirgends")
    assert (code, failure["error"]) == (6, "not_found")
    # A usage error is clap's: plain text, exit code 2.
    assert (
        subprocess.run(
            [BINARY, "move"], env=cli.environment, capture_output=True, check=False
        ).returncode
        == 2
    )
    assert cli.ok("cards", "--no-column")["cards"][0] == card


def test_without_an_account_or_a_keyring_it_says_so_and_never_asks(signed_out: Cli) -> None:
    code, failure = signed_out.run("cards")
    assert (code, failure["error"]) == (3, "setup")
    assert "davboard login" in failure["message"]
    assert signed_out.ok("status")["stage"] == "login"

    # A sign-in from the shell needs a keyring to leave anything behind.
    code, failure = signed_out.run(
        "login",
        signed_out.caldav.url,
        "--user",
        testserver.USER,
        "--password-stdin",
        stdin="secret\n",
    )
    assert (code, failure["error"]) == (4, "keyring")
    assert not (signed_out.caldav.folder / "config").exists()


def test_a_server_that_is_down_is_a_server_failure(caldav: testserver.Server) -> None:
    environment = {
        **caldav.environment(),
        "DAVBOARD_URL": f"http://127.0.0.1:{testserver.free_port()}/",
    }

    code, failure = Cli(environment=environment, caldav=caldav).run("cards")

    assert (code, failure["error"]) == (1, "server")
