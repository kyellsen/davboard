"""The page of the built binary, driven in a browser, judged on the CalDAV server.

The everyday gestures, each made as a user makes it — real pointer and key
events in headless Chromium — and each judged by what Radicale holds
afterwards where it writes, not by what the page shows. Anything else on
the page is still driven by hand (AGENTS.md §2a). `just test-system`
installs the browser first (local.just, `test-system-local`); without it the
`browser` fixture fails and names the command.
"""

import re
from collections.abc import Iterator
from contextlib import contextmanager

import pytest
from playwright.sync_api import Browser, Error, Locator, Page, expect, sync_playwright
from tests.system.conftest import COLUMNS, Board

from davboard import testserver

# A fourth column that no sample task stands in.
EMPTY = "ABNAHME"
# How long after a load the page does not load again on getting the focus
# back, in ms (`QUIET` in web/src/lib/Board.svelte), and a margin.
QUIET = 3000 + 300

pytestmark = [pytest.mark.system, pytest.mark.timeout(60)]


@pytest.fixture(scope="module")
def browser() -> Iterator[Browser]:
    """Headless Chromium, started once for the file."""
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        yield browser
        browser.close()


@pytest.fixture
def page(browser: Browser, board: Board) -> Iterator[Page]:
    """The board's page with the list on it, in English, wide enough for every column."""
    status, _ = board.call("PUT", "/api/columns", {"columns": [*COLUMNS, EMPTY]})
    assert status == 200
    # The page speaks the browser's language, and a fresh context has no
    # picture of an earlier visit: what it shows came from the server.
    context = browser.new_context(locale="en-US", viewport={"width": 1920, "height": 1080})
    # A gesture the page never answers fails as soon as an `expect` does.
    context.set_default_timeout(5000)
    page = context.new_page()
    # What the page throws and nobody catches fails the test it happened in:
    # the drag bug of 2026-12-05 was an error in the console before it was a
    # card in the wrong place.
    thrown: list[Error] = []
    page.on("pageerror", lambda error: thrown.append(error))
    page.goto(f"http://127.0.0.1:{board.port}/")
    expect(page.locator("article").first).to_be_visible()
    yield page
    context.close()
    assert not thrown, f"the page threw: {thrown}"


def held(board: Board) -> dict[str, dict[str, str]]:
    """Every task the CalDAV server holds now, asked directly: its properties, by its title."""
    calendar = board.caldav.request("GET", testserver.LIST_PATH).decode()
    tasks = {}
    for block in calendar.replace("\r\n", "\n").replace("\n ", "").split("BEGIN:VTODO\n")[1:]:
        task = {}
        for line in block.split("END:VTODO")[0].splitlines():
            name, _, value = line.partition(":")
            task[name.partition(";")[0]] = value
        tasks[task["SUMMARY"]] = task
    return tasks


def tags(task: dict[str, str]) -> set[str]:
    return set(task["CATEGORIES"].split(","))


@contextmanager
def answered(page: Page, method: str, path: str) -> Iterator[None]:
    """The block ends once the board has answered the page's `method` on `/api<path>`.

    The board answers a write after the CalDAV server took or refused it, so
    what the server holds can be read right behind the block.
    """
    with page.expect_response(
        lambda response: response.request.method == method and response.url.endswith(f"/api{path}")
    ):
        yield


def card(page: Page, title: str) -> Locator:
    """The card that shows `title`, wherever it stands.

    Found as the `article` it is: its role is the drag library's to give.
    """
    return page.locator("article").filter(has_text=title)


def stack(page: Page, column: str) -> Locator:
    """A column's stack of open cards: the one place the drag library drops a card on."""
    return page.get_by_role("list", name=column, exact=True)


def cards(page: Page, column: str) -> Locator:
    """The open cards of a column."""
    return stack(page, column).locator("article")


def centre(locator: Locator) -> tuple[float, float]:
    box = locator.bounding_box()
    assert box, "not on the page"
    return box["x"] + box["width"] / 2, box["y"] + box["height"] / 2


def test_a_card_dragged_into_another_column_takes_its_stage(page: Page, board: Board) -> None:
    """LOGBOOK.md 2026-12-05: a dragged card snapped back or vanished."""
    target = stack(page, "TERMIN")

    page.mouse.move(*centre(card(page, "Müller Weide")))
    page.mouse.down()
    page.mouse.move(*centre(target), steps=10)
    # The library looks where the card is every 180 ms; its place opens in the stack.
    expect(cards(page, "TERMIN").filter(has_text="Müller Weide")).to_be_attached()
    with answered(page, "POST", "/tasks/move"):
        page.mouse.up()

    tasks = held(board)
    assert "ANGEBOT Müller Weide" not in tasks
    assert tags(tasks["TERMIN Müller Weide"]) == {"TERMIN", "Privat"}
    expect(cards(page, "TERMIN").filter(has_text="Müller Weide")).to_be_visible()


def test_a_card_let_go_beside_the_stack_of_an_empty_column_lands_there(
    page: Page, board: Board
) -> None:
    """LOGBOOK.md 2026-12-06: it stayed in its old column, with only its order written."""
    crossed = cards(page, "TERMIN")
    add_line = page.get_by_role("textbox", name=f"Add a task in {EMPTY}")

    page.mouse.move(*centre(card(page, "Müller Weide")))
    page.mouse.down()
    # Over another stack on the way, so that leaving every stack can be seen:
    # the card's place opens there and closes again.
    page.mouse.move(*centre(stack(page, "TERMIN")), steps=10)
    expect(crossed).to_have_count(3)
    page.mouse.move(*centre(add_line), steps=10)
    expect(crossed).to_have_count(2)
    with answered(page, "POST", "/tasks/move"):
        page.mouse.up()

    tasks = held(board)
    assert "ANGEBOT Müller Weide" not in tasks
    assert tags(tasks[f"{EMPTY} Müller Weide"]) == {EMPTY, "Privat"}
    expect(cards(page, EMPTY).filter(has_text="Müller Weide")).to_be_visible()


def test_a_card_moved_with_the_keyboard_is_saved_and_the_keys_stay_alive(
    page: Page, board: Board
) -> None:
    """LOGBOOK.md 2026-12-05: Space, arrow, Space saved nothing and killed every shortcut."""
    titles = [
        "RECHNUNG Schmidt Kronenpflege",
        "Kettensäge zur Wartung",
        "Seilprüfung dokumentieren",
    ]
    assert _in_order(board, titles) == titles
    # The keyboard starts on the first card of the first lane.
    expect(card(page, "Schmidt Kronenpflege")).to_be_focused()

    page.keyboard.press("Space")
    page.keyboard.press("ArrowDown")
    with answered(page, "POST", "/tasks/move"):
        page.keyboard.press("Space")

    assert _in_order(board, titles) == [titles[1], titles[0], titles[2]]
    page.keyboard.press("?")
    expect(page.get_by_role("dialog", name="Keyboard shortcuts")).to_be_visible()


def _in_order(board: Board, titles: list[str]) -> list[str]:
    """`titles` in the order the server holds for them."""
    tasks = held(board)
    return sorted(titles, key=lambda title: float(tasks[title]["X-APPLE-SORT-ORDER"]))


def test_enter_keeps_a_typed_title_and_esc_discards_it(page: Page, board: Board) -> None:
    title = page.get_by_role("textbox", name="Title", exact=True)

    card(page, "Kettensäge zur Wartung").get_by_text("Kettensäge zur Wartung").click()
    page.keyboard.type(" entfällt")
    page.keyboard.press("Escape")
    expect(title).to_be_hidden()

    card(page, "Kettensäge zur Wartung").get_by_text("Kettensäge zur Wartung").click()
    page.keyboard.type(" am Montag")
    with answered(page, "PATCH", "/tasks"):
        page.keyboard.press("Enter")

    # The one write carries what Enter kept and nothing of what Esc dropped.
    tasks = held(board)
    assert "Kettensäge zur Wartung" not in tasks
    assert "Kettensäge zur Wartung am Montag" in tasks
    assert not [name for name in tasks if "entfällt" in name]


def test_the_add_line_of_a_column_creates_a_card_there(page: Page, board: Board) -> None:
    page.get_by_role("textbox", name="Add a task in ANGEBOT").click()
    page.keyboard.type("Hansen Linde")
    with answered(page, "POST", "/tasks"):
        page.keyboard.press("Enter")

    assert tags(held(board)["ANGEBOT Hansen Linde"]) == {"ANGEBOT"}
    expect(cards(page, "ANGEBOT").filter(has_text="Hansen Linde")).to_be_visible()


def test_a_card_just_made_on_the_add_line_drags_at_the_first_attempt(
    page: Page, board: Board
) -> None:
    """A card new in a column was not wired for dragging: the first drag did nothing."""
    page.get_by_role("textbox", name="Add a task in ANGEBOT").click()
    page.keyboard.type("Hansen Linde")
    with answered(page, "POST", "/tasks"):
        page.keyboard.press("Enter")
    made = cards(page, "ANGEBOT").filter(has_text="Hansen Linde")
    # The server's card, no longer the one the page showed while it was on its way.
    expect(made).to_have_attribute("data-href", re.compile(r"\.ics$"))

    page.mouse.move(*centre(made))
    page.mouse.down()
    page.mouse.move(*centre(stack(page, "TERMIN")), steps=10)
    expect(cards(page, "TERMIN").filter(has_text="Hansen Linde")).to_be_attached()
    with answered(page, "POST", "/tasks/move"):
        page.mouse.up()

    tasks = held(board)
    assert "ANGEBOT Hansen Linde" not in tasks
    assert tags(tasks["TERMIN Hansen Linde"]) == {"TERMIN"}


def test_the_checkbox_completes_a_card_and_it_leaves_the_open_ones(
    page: Page, board: Board
) -> None:
    open_cards = cards(page, "No column")
    expect(open_cards).to_have_count(3)

    with answered(page, "PATCH", "/tasks"):
        done = card(page, "Seilprüfung dokumentieren").get_by_role(
            "button", name="Complete", exact=True
        )
        done.click()

    assert held(board)["Seilprüfung dokumentieren"]["STATUS"] == "COMPLETED"
    expect(open_cards).to_have_count(2)
    expect(card(page, "Seilprüfung dokumentieren")).to_be_hidden()


def retitle_elsewhere(board: Board, title: str, new: str) -> None:
    """Another device retitles the task: straight to Radicale, behind the page's back."""
    href = board.card(title)["href"]
    changed = (
        board.caldav.request("GET", href).decode().replace(f"SUMMARY:{title}", f"SUMMARY:{new}")
    )
    board.caldav.request("PUT", href, changed, **{"Content-Type": "text/calendar"})


def come_back(page: Page) -> None:
    """The window gets the focus back and the tab is visible again.

    Headless Chromium has no window to focus and keeps every tab visible —
    `bring_to_front` fires neither event — so the two events the page
    listens for are dispatched where a browser fires them.
    """
    page.evaluate(
        "() => { document.dispatchEvent(new Event('visibilitychange'));"
        " window.dispatchEvent(new FocusEvent('focus')); }"
    )


def test_the_board_reloads_when_its_window_gets_the_focus_back(page: Page, board: Board) -> None:
    """It reloaded on `r` alone: a task changed on the phone stayed old on the screen."""
    retitle_elsewhere(board, "Seilprüfung dokumentieren", "Seilprüfung am Freitag")
    # Right after a load, coming back loads nothing.
    page.wait_for_timeout(QUIET)

    with answered(page, "GET", "/board"):
        come_back(page)

    expect(card(page, "Seilprüfung am Freitag")).to_be_visible()
    expect(card(page, "Seilprüfung dokumentieren")).to_have_count(0)


def test_coming_back_while_the_server_is_away_keeps_the_cards_and_says_it_once(
    page: Page, board: Board
) -> None:
    """It said the failure again on every return to the window."""
    # The drag library keeps an empty alert of its own on the page.
    failure = page.get_by_role("alert").filter(has_text="server")
    open_cards = cards(page, "No column")
    expect(open_cards).to_have_count(3)
    board.caldav.stop()
    page.wait_for_timeout(QUIET)

    with answered(page, "GET", "/board"):
        come_back(page)

    expect(failure).to_be_visible()
    said = failure.inner_text()
    assert said
    # An error stays on the screen for nine seconds (`say` in Board.svelte).
    expect(failure).to_be_hidden(timeout=12000)
    with answered(page, "GET", "/board"):
        come_back(page)
    # Time for the toast to come, if it did.
    page.wait_for_timeout(500)

    expect(page.get_by_text(said)).to_have_count(0)
    expect(open_cards).to_have_count(3)


def test_coming_back_while_a_title_is_typed_keeps_it_and_loads_nothing(
    page: Page, board: Board
) -> None:
    title = page.get_by_role("textbox", name="Title", exact=True)
    retitle_elsewhere(board, "Seilprüfung dokumentieren", "Seilprüfung am Freitag")
    card(page, "Seilprüfung dokumentieren").get_by_text("Seilprüfung dokumentieren").click()
    page.keyboard.type(" und ablegen")
    page.wait_for_timeout(QUIET)
    loads: list[str] = []
    page.on("request", lambda request: loads.append(request.url))

    come_back(page)
    # Time for a load to be sent, if one were.
    page.wait_for_timeout(500)

    assert loads == []
    expect(title).to_have_value("Seilprüfung dokumentieren und ablegen")
    expect(card(page, "Seilprüfung am Freitag")).to_have_count(0)


def test_a_title_that_lost_a_race_stays_typed_and_is_saved_again_knowingly(
    page: Page, board: Board
) -> None:
    """Another device changed the task; the page's own edit must not overwrite that.

    The typed title stays in its field beside the sentence that the task
    changed elsewhere; Enter then writes it over the new version, and the
    other device's note stays.
    """
    href = board.card("Seilprüfung dokumentieren")["href"]
    changed = (
        board.caldav.request("GET", href)
        .decode()
        .replace(
            "SUMMARY:Seilprüfung dokumentieren",
            "SUMMARY:Seilprüfung am Freitag\r\nDESCRIPTION:Leiter mitbringen",
        )
    )
    # Straight to Radicale, behind the page's back.
    board.caldav.request("PUT", href, changed, **{"Content-Type": "text/calendar"})
    foreign = board.caldav.request("GET", href)
    assert "SUMMARY:Seilprüfung am Freitag" in foreign.decode()
    title = page.get_by_role("textbox", name="Title", exact=True)

    card(page, "Seilprüfung dokumentieren").get_by_text("Seilprüfung dokumentieren").click()
    page.keyboard.type(" und ablegen")
    with answered(page, "PATCH", "/tasks"):
        page.keyboard.press("Enter")

    said = page.get_by_role("alert").filter(has_text="changed elsewhere")
    expect(said).to_be_visible()
    expect(said).to_contain_text("Seilprüfung am Freitag")
    expect(title).to_have_value("Seilprüfung dokumentieren und ablegen")
    expect(title).to_be_focused()
    assert board.caldav.request("GET", href) == foreign

    # Leaving the field saves nothing and closes nothing: only Enter saves.
    writes: list[str] = []
    page.on(
        "request",
        lambda request: writes.append(request.method) if request.method == "PATCH" else None,
    )
    said.click()
    card(page, "Kettensäge zur Wartung").get_by_text("Kettensäge zur Wartung").click()
    expect(title).not_to_be_focused()
    # Time for a write to be sent, if one were.
    page.wait_for_timeout(500)
    assert writes == []
    assert board.caldav.request("GET", href) == foreign
    expect(title).to_have_value("Seilprüfung dokumentieren und ablegen")
    expect(said).to_be_visible()

    title.click()
    with answered(page, "PATCH", "/tasks"):
        page.keyboard.press("Enter")

    task = held(board)["Seilprüfung dokumentieren und ablegen"]
    assert task["DESCRIPTION"] == "Leiter mitbringen"
    assert "Seilprüfung am Freitag" not in held(board)
    expect(said).to_have_count(0)
    expect(card(page, "Seilprüfung dokumentieren und ablegen")).to_be_visible()


def test_changes_in_the_dialog_that_lost_a_race_stay_and_only_they_are_saved(
    page: Page, board: Board
) -> None:
    dialog = page.locator("dialog")
    note = dialog.get_by_role("textbox", name="Note", exact=True)
    card(page, "Kettensäge zur Wartung").get_by_role("button", name="Details", exact=True).click()
    note.fill("Kette schärfen")
    retitle_elsewhere(board, "Kettensäge zur Wartung", "Kettensäge abholen")

    with answered(page, "PATCH", "/tasks"):
        dialog.get_by_role("button", name="Save", exact=True).click()

    said = dialog.get_by_role("alert").filter(has_text="changed elsewhere")
    expect(said).to_be_visible()
    expect(note).to_have_value("Kette schärfen")
    # The title was not typed in: the field shows the new one.
    expect(dialog.get_by_role("textbox", name="Title", exact=True)).to_have_value(
        "Kettensäge abholen"
    )
    assert "DESCRIPTION" not in held(board)["Kettensäge abholen"]

    with answered(page, "PATCH", "/tasks"):
        dialog.get_by_role("button", name="Save", exact=True).click()

    expect(dialog).to_have_count(0)
    assert held(board)["Kettensäge abholen"]["DESCRIPTION"] == "Kette schärfen"


def test_esc_drops_a_title_that_lost_a_race(page: Page, board: Board) -> None:
    title = page.get_by_role("textbox", name="Title", exact=True)
    retitle_elsewhere(board, "Seilprüfung dokumentieren", "Seilprüfung am Freitag")
    card(page, "Seilprüfung dokumentieren").get_by_text("Seilprüfung dokumentieren").click()
    page.keyboard.type(" und ablegen")
    with answered(page, "PATCH", "/tasks"):
        page.keyboard.press("Enter")
    expect(title).to_have_value("Seilprüfung dokumentieren und ablegen")

    page.keyboard.press("Escape")

    expect(title).to_be_hidden()
    expect(page.get_by_role("alert").filter(has_text="changed elsewhere")).to_have_count(0)
    expect(card(page, "Seilprüfung am Freitag")).to_be_visible()
    assert "Seilprüfung am Freitag" in held(board)


def colour_held(board: Board, path: str) -> str:
    """The `calendar-color` the CalDAV server holds for a list, asked directly."""
    asked = (
        '<?xml version="1.0" encoding="utf-8"?><D:propfind xmlns:D="DAV:"'
        ' xmlns:I="http://apple.com/ns/ical/"><D:prop><I:calendar-color/></D:prop></D:propfind>'
    )
    answer = board.caldav.request("PROPFIND", path, asked, Depth="0").decode()
    found = re.search(r"calendar-color[^>]*>([^<]*)<", answer)
    assert found, answer
    return found.group(1)


def test_a_list_s_colour_chosen_in_the_sidebar_is_the_list_s_on_the_server(
    page: Page, board: Board
) -> None:
    assert colour_held(board, testserver.LIST_PATH) == testserver.LIST_COLOUR
    dot = page.get_by_role("button", name="Colour of Tasks", exact=True)
    colours = page.get_by_role("group", name="Colour of Tasks", exact=True)

    dot.click()
    expect(colours.get_by_role("button", name="Blue", exact=True)).to_have_attribute(
        "aria-pressed", "true"
    )
    # Esc closes the colours without choosing one, and the focus is back on the dot.
    page.keyboard.press("Escape")
    expect(colours).to_be_hidden()
    expect(dot).to_be_focused()

    dot.click()
    with answered(page, "PUT", "/lists/color"):
        colours.get_by_role("button", name="Green", exact=True).click()

    assert colour_held(board, testserver.LIST_PATH) == "#2e8540"
    expect(colours).to_be_hidden()
    dot.click()
    expect(colours.get_by_role("button", name="Green", exact=True)).to_have_attribute(
        "aria-pressed", "true"
    )


def test_the_lists_button_stays_under_the_pointer(page: Page) -> None:
    """It moved with the bar when the lists closed: opening them again took a mouse move."""
    button = page.get_by_role("button", name="Lists", exact=True)
    lists = page.get_by_role("complementary", name="Lists")
    expect(lists).to_be_visible()
    before = button.bounding_box()
    spot = centre(button)

    page.mouse.click(*spot)
    expect(lists).to_be_hidden()
    assert button.bounding_box() == before

    # A second click without moving the pointer opens them again.
    page.mouse.click(*spot)
    expect(lists).to_be_visible()
    assert button.bounding_box() == before
