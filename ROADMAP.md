# davboard — Roadmap

> **Status:** v0.3.0, unreleased — built, proven against test servers and
> in daily use on one real Nextcloud. Nothing is added until the first
> release: what is left is under "Before the repository is made public".

## Milestones

| Version | Milestone | Status |
| --- | --- | --- |
| **v0.1.0** | **First usable board** — one list, columns from tags and titles, create, edit, complete, delete, drag and keyboard, conditional writes | Done, against the test server |
| **v0.2.0** | **For people and agents** — sign-in through the Nextcloud's own page, the access in the system keyring, every operation as a JSON command, a skill for agents, German and English, the translucent look, a desktop launcher | Done, against the test servers |
| **v0.3.0** | **Everyday use** — every list of the account in a sidebar, each with its own columns; a click types in a card, an open line adds the next one; each column sorts by hand, due date, title or last change, completed tasks below; Nextcloud's blue with more contrast, larger icons; a layout for a phone-sized window | Done, against the test servers |
| **v0.3.0** | **People, appointments, links** — the links of a note as buttons; contacts of the account's address books found, linked to a task and shown with call, mail and map; an appointment made from a card in a calendar of the account, shown and deleted | Done, against the test server |
| **v0.3.0** | **Trust** — a stage rule per list (title, or tags alone); a first word in capitals is a stage only when it names a column; repeating tasks, cancelled tasks and lists the account may only read are shown and not damaged; a refused write and a silent server get a plain sentence; the page's core gestures run in a browser test | Done, against the test servers |
| **first release** | **Published** — the steps under "Before the repository is made public" | Open |

## In use on a real Nextcloud

The tests drive Radicale, and the sign-in a stand-in for the Nextcloud's
login addresses (`crates/davboard/tests/login.rs`). Beside them the
maintainer works on the board every day, on his own Nextcloud and a list of
some hundred tasks (state of 2026-12-06). That is use, not a written test
run, and one server; it answers these:

- **The sign-in:** Login Flow v2 against the real server, the access kept in
  the keyring, the board continuing by itself.
- **Connection:** TLS, and the task lists found from
  `https://<host>/remote.php/dav`.
- **Nextcloud's validation of a write:** sabre/dav accepts what the board
  writes when a task is added, edited, moved and completed.
- **A drag with a real mouse**, and the look on a real screen, a wide board
  included.

Run once from the command line on the same Nextcloud, on 2026-12-06, with a
test card and a test appointment that were deleted again:

- **The address book:** sabre/dav answers the search and the multiget of a
  linked contact, and accepts a task that carries a `CONTACT` line.
- **Appointments:** one is made, found again through the query for events
  that carry `RELATED-TO`, and deleted. Thunderbird keeps that line when it
  moves the event.
- **Lists the account may only read:** the Nextcloud reports
  `current-user-privilege-set`, and the task list Deck publishes for a board
  comes out read-only. A calendar another user shared without write access
  was not among the lists.

## Not verified yet — needs a person and the Nextcloud

Open until someone runs them on a real account:

- **Signing out revokes:** the entry is gone from *Devices & sessions*
  afterwards. The address used (`/ocs/v2.php/core/apppassword`) is from
  Nextcloud's documentation; whether a real server has answered it is not
  recorded.
- **Apple Reminders on the same account:** does it keep `CATEGORIES` when it
  edits a task, and does it honour an `X-APPLE-SORT-ORDER` the board wrote?
  (ARCHITECTURE.md §6.) If it drops tags, the title keyword is the stage that
  survives — which is what rule 1 is for.
- **Thunderbird as a tasks client:** the same two questions.
- **Touch:** a drag with a finger, and the swipe between columns. The phone
  layout was looked at in an emulated 375-pixel window only.
- **The list colours of a Nextcloud.** Read from `calendar-color`; on the
  maintainer's Nextcloud one list of fourteen reports a colour, and whether
  the others have none or the board misses them is not looked into.
- **The keyring on GNOME, macOS and Windows.** Checked on KWallet only
  (ARCHITECTURE.md §7).
- **`CONTACT` through the other clients:** do Nextcloud Tasks, Apple
  Reminders, Thunderbird and Tasks.org keep a `CONTACT` line with its
  `ALTREP` when they edit the task?
- **Appointments through the other clients:** do Nextcloud Calendar and the
  phones keep `RELATED-TO` when the event is moved there (ARCHITECTURE.md
  §10)? If one drops it, the board no longer shows that appointment; the
  event itself is unharmed.
- **Where a click on `tel:`, `mid:` and `geo:` goes.** That is the
  desktop's registration, not the board's; seen on KDE with Thunderbird and
  KDE Connect only.
- **Another distribution.** The release archive was built, installed and
  started on Fedora only. That its binary asks for nothing newer than glibc
  2.31 is checked at build time (`scripts/dist.sh`); a start on Debian,
  Ubuntu, Mint or Arch is not.
- **The Flatpak on a desktop.** The release binary reaches the keyring from
  inside the runtime's sandbox with the manifest's permissions; the bundle
  itself has not been built or started anywhere, and whether the browser
  opens from inside it is unknown.

## Before the repository is made public

In this order; nothing else is built before it.

1. **Apple Reminders on the maintainer's list** — the two questions above.
   The title rule exists for a client that shows no tags, so this is the
   one check of another client the first release waits for.
2. **Two weeks of daily use** of this version without a task damaged or an
   input lost.
3. **A fresh repository.** The pull request #2 of the private repository
   still names a commit with two strings typed from real notes (LOGBOOK.md,
   2026-12-06). The public repository is made new from `main`, without the
   old pull requests.
4. **The first release**, from a tag (`docs/development/release.md`): the
   archive with its installer is the one way to install. The maintainer
   installs from it too, instead of running from the checkout.

## Not built

What limits the board today. Setting a list's colour comes after the first
release; each of the others waits for someone who needs it.

- **More ways to install.** A Flatpak manifest and a Homebrew formula are
  built with every release and published nowhere: there is no tap, Flathub
  wants a build from source, and the Flatpak has not been started on a
  desktop. macOS and Windows have no build.
- **Changing or completing a repeating task on the board.** A repeating
  task is shown and marked; completing it is refused, and one whose single
  dates were changed is not changed at all (ARCHITECTURE.md §11).
- **Moving or renaming an appointment on the board.** It is made and
  deleted there and changed in the calendar (ARCHITECTURE.md §10).
- **Keeping what was typed when a change lost a race.** The page says that
  the task changed elsewhere and loads it again; the typed text is gone.
- **The board on the phone.** The page fits a phone, but davboard serves it
  on `127.0.0.1` of the computer it runs on. Beyond that it needs a machine
  that is always on, a listening address behind the same guards
  (ARCHITECTURE.md §2) and a place for the app password without a desktop
  keyring (§7) — a decision, not a detail.
- **Setting a list's colour from the board.** It would write the list's
  `calendar-color` on the server, where every client sees it — the next
  thing after the first release.
- **Watching the server while the board is open.** The board reloads when
  its window gets the focus back. CalDAV offers no subscription, and
  polling is left out on purpose: a board that rebuilds itself under the
  pointer is a new class of fault.
- **Subtasks, priority, a start date.** CalDAV has them (`RELATED-TO`,
  `PRIORITY`, `DTSTART`); the board shows none.
- **More than one list side by side**, a card dragged onto another list,
  and open-task counts in the sidebar.
- **The binary's detail texts in German.** The page's own texts are in both
  languages; the reason a rule refused something is English inside a
  translated sentence.
- **Offline use, and a store of its own.** Not planned at all (VISION.md).
- **Browser tests of the rest of the page.** The everyday gestures are
  driven in a headless Chromium (`tests/system/test_page.py`): dragging,
  typing, adding, completing, a change made elsewhere, the button that
  opens the sidebar, and the reload when the window gets the focus back. Touch, the phone layout, the sign-in views, editing the
  columns, the card's dialog, choosing a list in the sidebar, sorting and
  the filter are covered by hand only; the API beneath them is
  tested.

An MCP server, an app window and a way from a mail to a task were on this
list and are off it: the command with its skill serves agents, a browser tab
is a window, and a task out of a mail is the mail program's side.

Comparing tasks with quotations and invoices is not on this list: it belongs
to the bookkeeping's own tooling (VISION.md, "What it will not become").

## See also

- **[VISION.md](VISION.md)** — why the project exists
- **[README.md](README.md)** — project overview
