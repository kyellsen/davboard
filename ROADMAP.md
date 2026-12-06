# davboard — Roadmap

> **Status:** v0.3.0 — the lists in a sidebar, typing in the card, the open
> add line, sorting and the phone layout are built and proven against test
> servers; the checks against the real Nextcloud below have not been worked
> through.

## Milestones

| Version | Milestone | Status |
| --- | --- | --- |
| **v0.1.0** | **First usable board** — one list, columns from tags and titles, create, edit, complete, delete, drag and keyboard, conditional writes | Done, against the test server |
| **v0.2.0** | **For people and agents** — sign-in through the Nextcloud's own page, the access in the system keyring, every operation as a JSON command, a skill for agents, German and English, the translucent look, a desktop launcher | Done, against the test servers |
| **v0.3.0** | **Everyday use** — every list of the account in a sidebar, each with its own columns; a click types in a card, an open line adds the next one; each column sorts by hand, due date, title or last change, completed tasks below; Nextcloud's blue with more contrast, larger icons; a layout for a phone-sized window | Done, against the test servers |
| **v0.3.0** | **People, appointments, links** — the links of a note as buttons; contacts of the account's address books found, linked to a task and shown with call, mail and map; an appointment made from a card in a calendar of the account, shown and deleted | Done, against the test server |
| **v0.3.x** | **Verified on the real list** — the checks below, each needing a person at the Nextcloud | Open |

## Not verified yet — needs a person and the Nextcloud

Everything was driven against Radicale, and the sign-in against a stand-in
for the Nextcloud's login addresses (`crates/davboard/tests/login.rs`). Open
until someone runs them on the real account:

- **The sign-in itself:** Login Flow v2 against the real server — the tab
  opens, the access appears under *Devices & sessions* as
  `davboard (<host>)`, the board continues by itself.
- **Signing out revokes:** the entry is gone from *Devices & sessions*
  afterwards. The address used (`/ocs/v2.php/core/apppassword`) is from
  Nextcloud's documentation; no real server has answered it yet.
- **Connection:** TLS, and the task lists found from
  `https://<host>/remote.php/dav`.
- **Nextcloud's validation of a write:** sabre/dav checks more than Radicale
  does. Edit, move and complete one task each and read it back.
- **Apple Reminders on the same account:** does it keep `CATEGORIES` when it
  edits a task, and does it honour an `X-APPLE-SORT-ORDER` the board wrote?
  (ARCHITECTURE.md §6.) If it drops tags, the title keyword is the stage that
  survives — which is what rule 1 is for.
- **Thunderbird:** the same two questions.
- **A drag with a real mouse**, and the look on a real screen. The board was
  driven by keyboard and by scripted pointer events. That includes the feel
  of a wide board: how fast it scrolls under a card held near an edge, and
  the wheel of a real mouse or a trackpad.
- **Touch:** a drag with a finger, and the swipe between columns. The phone
  layout was looked at in an emulated 375-pixel window only.
- **The list colours of a Nextcloud.** Read from `calendar-color`; seen on
  Radicale only.
- **The keyring on GNOME, macOS and Windows.** Checked on KWallet only
  (ARCHITECTURE.md §7).
- **The address book of a Nextcloud:** sabre/dav's answer to the search —
  `text-match`, the limit, and only the properties asked for — and to the
  multiget of linked contacts. Seen on Radicale only (ARCHITECTURE.md §9).
- **`CONTACT` through the other clients:** do Nextcloud Tasks, Apple
  Reminders, Thunderbird and Tasks.org keep a `CONTACT` line with its
  `ALTREP` when they edit the task?
- **Appointments on a Nextcloud:** the query for events that carry
  `RELATED-TO`, and whether Nextcloud Calendar and the phones keep that line
  when the event is moved there (ARCHITECTURE.md §10). If one drops it, the
  board no longer shows that appointment; the event itself is unharmed.
- **Where a click on `tel:`, `mid:` and `geo:` goes.** That is the
  desktop's registration, not the board's; seen on KDE with Thunderbird and
  KDE Connect only.

## Not built — TO-BE, nothing below exists

- **An MCP server** beside the command line, for agents that cannot run a
  shell. A third shell over the same core (ARCHITECTURE.md §2).
- **An app window** instead of a browser tab, and **installable packages**:
  Flatpak, macOS, Windows. Today the app is built from its checkout, and
  nothing here puts the command on the PATH or an entry in the application
  menu: both are a launcher the user makes, pointing at `scripts/launch.sh`.
- **The server's detail texts in German.** The page's own texts are in both
  languages; the reason a rule refused something comes from the binary in
  English, inside a translated sentence. Translating it needs message codes
  between binary and page.
- **Moving or renaming an appointment on the board.** Today it is made and
  deleted there and changed in the calendar (ARCHITECTURE.md §10).
- **From a mail to a task.** Today the bridge is a `mid:` link pasted into
  the note. Making a task out of a mail is the mail program's side: an
  add-on there that calls `davboard add`.
- **The board on the phone.** The page fits a phone and can be added to its
  home screen, but davboard serves it on `127.0.0.1` of the computer it runs
  on. Reaching it from a phone needs the binary on a machine that is always
  on, a listening address beyond the loopback one behind the same guards
  (ARCHITECTURE.md §2), and a place for the app password where no desktop
  keyring exists (§7) — a decision, not a detail.
- **More than one list side by side**, and dragging a card onto another list
  in the sidebar. Today the sidebar switches between lists.
- **Open-task counts beside the lists** in the sidebar. They would cost one
  request per list on every load.
- **Subtasks, priority, a start date.** CalDAV has them (`RELATED-TO`,
  `PRIORITY`, `DTSTART`); the board shows none.
- **Offline use.** The board needs the server for every write.
- **A browser test of the page.** Drag, keyboard and the sign-in views are
  covered by hand only (LOGBOOK.md, 2026-12-05); the API beneath them is
  tested.

Comparing tasks with quotations and invoices is not on this list: it belongs
to the bookkeeping's own tooling (VISION.md, "What it will not become").

## See also

- **[VISION.md](VISION.md)** — why the project exists
- **[README.md](README.md)** — project overview
