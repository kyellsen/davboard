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
            "read_only": False,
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


def test_a_card_is_linked_to_a_contact_of_the_address_book(cli: Cli) -> None:
    cli.caldav.make_book(name="Kontakte")
    addresses = {name: cli.caldav.put_contact(name, card) for name, card in samples.vcards()}
    kept = cli.caldav.request("GET", f"{testserver.BOOK_PATH}thomsen.vcf")

    found = cli.ok("contacts", "thomsen")["contacts"]
    assert [(person["name"], person["org"]) for person in found] == [("Jo Thomsen", "Hof Thomsen")]
    jo = found[0]
    assert jo["href"] == addresses["thomsen.vcf"]
    assert jo["phones"] == [{"value": "+49 30 23125 102", "kinds": ["cell"]}]
    assert jo["addresses"] == ["Hofweg 2, 12345 Lindenau"]
    # A number and a mail address find people too; one letter finds nobody.
    assert len(cli.ok("contacts", "23125")["contacts"]) == len(samples.PEOPLE)
    assert cli.ok("contacts", "j") == {"contacts": []}

    card = cli.ok("cards", "--column", "TERMIN")["cards"][0]
    assert card["contacts"] == []
    # Linked by the path alone, the task carries the whole address.
    linked = cli.ok("edit", card["uid"], "--add-contact", f"{testserver.BOOK_PATH}thomsen.vcf")
    assert linked["contacts"] == [{"name": "Jo Thomsen", "href": jo["href"]}]
    listed = cli.ok("cards", "--column", "TERMIN")
    assert listed["people"] == [jo]
    assert listed["problems"] == []
    stored = cli.caldav.request("GET", card["href"]).decode().replace("\r\n ", "")
    assert f'CONTACT;ALTREP="{jo["href"]}":Jo Thomsen' in stored

    code, failure = cli.run("edit", card["uid"], "--add-contact", "/demo/contacts/nobody.vcf")
    assert (code, failure["error"]) == (7, "invalid")
    # Linking the same contact again changes nothing; the name unlinks it.
    again = cli.ok("edit", card["uid"], "--add-contact", jo["href"])
    assert again["contacts"] == linked["contacts"]
    assert cli.ok("edit", card["uid"], "--remove-contact", "jo thomsen")["contacts"] == []
    assert "CONTACT" not in cli.caldav.request("GET", card["href"]).decode()

    # The address book was read and nothing else.
    assert cli.caldav.request("GET", f"{testserver.BOOK_PATH}thomsen.vcf") == kept


def test_an_appointment_is_made_for_a_card_and_deleted_again(cli: Cli) -> None:
    card = cli.ok("cards", "--column", "TERMIN")["cards"][0]
    before = cli.caldav.request("GET", card["href"])

    # No calendar holds appointments yet, and none is chosen.
    assert cli.ok("calendars") == []
    code, failure = cli.run("schedule", card["uid"], "--start", "2027-02-03")
    assert (code, failure["error"]) == (7, "invalid")

    cli.caldav.make_calendar(name="Termine")
    offered = {
        "chosen": False,
        "href": testserver.CALENDAR_PATH,
        "name": "Termine",
        "color": "#b5651d",
    }
    assert cli.ok("calendars") == [offered]
    code, failure = cli.run("calendars", "use", "Nirgends")
    assert (code, failure["error"]) == (6, "not_found")
    assert cli.ok("calendars", "use", "termine") == [{**offered, "chosen": True}]

    made = cli.ok(
        "schedule",
        card["uid"],
        "--start",
        "2027-02-03T08:00:00Z",
        "--end",
        "2027-02-03T10:30:00Z",
        "--location",
        "Hofweg 2, 12345 Lindenau",
    )
    assert (made["title"], made["task"]) == (card["title"], card["uid"])
    assert (made["start"], made["end"]) == ("2027-02-03T08:00:00Z", "2027-02-03T10:30:00Z")
    assert made["href"].startswith(testserver.CALENDAR_PATH)
    whole_day = cli.ok("schedule", card["uid"], "--start", "2027-02-05")
    assert (whole_day["start"], whole_day["end"]) == ("2027-02-05", "2027-02-05")

    # The card lists its appointments, the earliest first; the task is as it was.
    listed = cli.ok("cards", "--column", "TERMIN")
    assert listed["calendar"] == testserver.CALENDAR_PATH
    assert listed["events"] == {card["uid"]: [made, whole_day]}
    assert cli.caldav.request("GET", card["href"]) == before
    event = cli.caldav.request("GET", made["href"]).decode()
    assert f"RELATED-TO:{card['uid']}" in event
    assert "LOCATION:Hofweg 2\\, 12345 Lindenau" in event

    code, failure = cli.run("schedule", card["uid"], "--start", "2027-02-03", "--end", "2027-02-01")
    assert (code, failure["error"]) == (7, "invalid")
    code, failure = cli.run("unschedule", made["uid"], "--if-etag", "stale")
    assert (code, failure["error"]) == (5, "conflict")
    assert cli.ok("unschedule", made["uid"]) == {
        "deleted": made["uid"],
        "title": card["title"],
        "start": made["start"],
    }
    assert cli.ok("cards", "--column", "TERMIN")["events"] == {card["uid"]: [whole_day]}
    code, failure = cli.run("unschedule", made["uid"])
    assert (code, failure["error"]) == (6, "not_found")

    # Without the calendar the appointment stays where it is and is not shown.
    assert cli.ok("calendars", "clear") == [offered]
    assert cli.ok("cards", "--column", "TERMIN")["events"] == {}
    assert cli.caldav.request("GET", whole_day["href"])


def test_columns_are_changed_from_the_command_line(cli: Cli) -> None:
    # A first word in capitals that names no column is offered as one, from
    # three letters on: a word of two is an abbreviation more often than not.
    cli.ok("add", "PV Anlage planen")
    suggestions = cli.ok("columns")["suggestions"]
    assert "RECHNUNG" in suggestions
    assert "PV" not in suggestions
    assert cli.ok("columns", "add", "RECHNUNG")["columns"] == [*COLUMNS, "RECHNUNG"]
    # RECHNUNG named no column and was no keyword; now its card stands in it.
    assert [card["title"] for card in cli.ok("cards", "--column", "RECHNUNG")["cards"]] == [
        "RECHNUNG Schmidt Kronenpflege"
    ]
    assert cli.ok("columns", "rename", "RECHNUNG", "ABRECHNUNG")["columns"][-1] == "ABRECHNUNG"
    assert [card["title"] for card in cli.ok("cards", "--column", "ABRECHNUNG")["cards"]] == [
        "ABRECHNUNG Schmidt Kronenpflege"
    ]
    assert cli.ok("columns", "remove", "abrechnung")["columns"] == COLUMNS


def test_the_stage_rule_is_switched_from_the_command_line(cli: Cli) -> None:
    list_href = cli.ok("status")["list"]
    assert cli.ok("stage-rule") == {"list": list_href, "stage_rule": "title"}
    etags = {card["uid"]: card["etag"] for card in cli.ok("cards", "--all")["cards"]}

    # The switch rewrites no card, and loading under the tags rule writes nothing.
    assert cli.ok("stage-rule", "set", "tags") == {"list": list_href, "stage_rule": "tags"}
    shown = cli.ok("cards", "--all")
    assert shown["stage_rule"] == "tags"
    assert {card["uid"]: card["etag"] for card in shown["cards"]} == etags
    assert all(card["keyword"] is None for card in shown["cards"])
    assert cli.ok("columns")["stage_rule"] == "tags"

    # A card created in a column gets the tag and no word; a move changes only tags.
    card = cli.ok("add", "Müller Weide", "--column", "ANGEBOT", "--tag", "Stammkunde")
    assert (card["title"], card["column"], card["tags"]) == (
        "Müller Weide",
        "ANGEBOT",
        ["ANGEBOT", "Stammkunde"],
    )
    moved = cli.ok("move", card["uid"], "--column", "termin")
    assert (moved["title"], moved["column"], moved["tags"]) == (
        "Müller Weide",
        "TERMIN",
        ["TERMIN", "Stammkunde"],
    )
    assert "SUMMARY:Müller Weide\r\n" in cli.caldav.request("GET", moved["href"]).decode()

    # Only the two rules are names; anything else is a usage error.
    assert (
        subprocess.run(
            [BINARY, "stage-rule", "set", "both"],
            env=cli.environment,
            capture_output=True,
            check=False,
        ).returncode
        == 2
    )
    assert cli.ok("stage-rule", "set", "title")["stage_rule"] == "title"
    assert cli.ok("stage-rule")["stage_rule"] == "title"


def test_a_repeating_task_is_marked_and_neither_ended_nor_rewritten(cli: Cli) -> None:
    for name, calendar in samples.repeating(date(2027, 1, 30), "chore"):
        cli.caldav.put(name, calendar)
    cards = {card["title"]: card for card in cli.ok("cards")["cards"]}
    weekly, moved = cards["Blumen gießen"], cards["Altpapier rausstellen"]
    assert weekly["repeats"] and moved["repeats"]
    assert not cards["Seilprüfung dokumentieren"]["repeats"]

    # Completed here, the series would end; it is edited and moved like any card.
    code, failure = cli.run("complete", weekly["uid"])
    assert (code, failure["error"]) == (7, "repeating")
    assert "tasks app" in failure["message"]
    assert cli.ok("move", weekly["uid"], "--column", "TERMIN")["title"] == "TERMIN Blumen gießen"

    # With a changed single date the board changes nothing of it — and can delete it.
    before = cli.caldav.request("GET", moved["href"])
    for command in (
        ["complete", moved["uid"]],
        ["edit", moved["uid"], "--title", "Altpapier"],
        ["move", moved["uid"], "--column", "TERMIN"],
    ):
        code, failure = cli.run(*command)
        assert (code, failure["error"]) == (7, "changed_dates"), command
    assert cli.caldav.request("GET", moved["href"]) == before
    assert cli.ok("delete", moved["uid"])["deleted"] == moved["uid"]


def test_a_list_the_account_may_only_read_is_marked_and_no_write_reaches_it(cli: Cli) -> None:
    shared, owner = testserver.SHARED_PATH, testserver.OWNER
    name, calendar = samples.calendars(date(2027, 1, 30))[0]
    cli.caldav.make_list(shared, "Shared", "#8a6d3b", user=owner)
    cli.caldav.put(name, calendar, shared, user=owner)
    before = cli.caldav.request("GET", f"{shared}{name}")

    rights = {listed["href"]: listed["read_only"] for listed in cli.ok("lists")}
    assert rights == {testserver.LIST_PATH: False, shared: True}

    # An account from the environment keeps nothing between two commands, so
    # here it is the server that refuses; a stored account is refused before
    # that, as `read_only` (the Rust tests in `tests/caldav.rs`).
    on_shared = Cli(environment={**cli.environment, "DAVBOARD_LIST": shared}, caldav=cli.caldav)
    card = on_shared.ok("cards")["cards"][0]
    assert card["title"] == "ANFRAGE Petersen Kirschbaum"
    for command in (
        ["add", "Kette schärfen"],
        ["edit", card["uid"], "--note", "Rückruf"],
        ["complete", card["uid"]],
        ["delete", card["uid"]],
    ):
        code, failure = on_shared.run(*command)
        assert (code, failure["error"]) == (1, "denied"), command
        assert failure["message"] == "The server did not allow the change."
    assert cli.caldav.request("GET", f"{shared}{name}") == before


def test_a_list_is_given_a_colour_and_one_it_may_only_read_is_not(cli: Cli) -> None:
    shared, owner = testserver.SHARED_PATH, testserver.OWNER
    cli.caldav.make_list(shared, "Shared", "#8a6d3b", user=owner)

    assert cli.ok("lists", "color", "tasks", "#2E8540") == {
        "chosen": True,
        "href": testserver.LIST_PATH,
        "name": "Tasks",
        "color": "#2e8540",
        "read_only": False,
    }
    colours = {listed["href"]: listed["color"] for listed in cli.ok("lists")}
    assert colours == {testserver.LIST_PATH: "#2e8540", shared: "#8a6d3b"}

    # The overview says the list is only to be read: refused before any write.
    code, failure = cli.run("lists", "color", "Shared", "#d32f2f")
    assert (code, failure["error"]) == (7, "read_only")
    code, failure = cli.run("lists", "color", "Tasks", "green")
    assert (code, failure["error"]) == (7, "invalid")
    code, failure = cli.run("lists", "color", "Nirgends", "#d32f2f")
    assert (code, failure["error"]) == (6, "not_found")
    colours = {listed["href"]: listed["color"] for listed in cli.ok("lists")}
    assert colours == {testserver.LIST_PATH: "#2e8540", shared: "#8a6d3b"}


def test_a_list_is_given_a_colour_when_no_list_is_chosen(caldav: testserver.Server) -> None:
    """It went through the chosen list and failed with `setup` when there was none."""
    environment = {k: v for k, v in caldav.environment().items() if k != "DAVBOARD_LIST"}
    unchosen = Cli(environment=environment, caldav=caldav)
    code, failure = unchosen.run("cards")
    assert (code, failure["error"]) == (3, "setup")

    answer = unchosen.ok("lists", "color", "Tasks", "#9c50c4")

    assert (answer["href"], answer["color"], answer["chosen"]) == (
        testserver.LIST_PATH,
        "#9c50c4",
        False,
    )
    assert [listed["color"] for listed in unchosen.ok("lists")] == ["#9c50c4"]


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
