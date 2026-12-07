# Changelog

What changed for someone who uses the board or the command, version by
version. The version is the one in `crates/davboard/Cargo.toml`. 0.3.0 is
the first version that was released; 0.1.0 and 0.2.0 were never tagged, and
their dates are the days the version number was set. What is open is in
[ROADMAP.md](ROADMAP.md).

## 0.3.1 — 2026-12-07

### Changed

- A start from the application menu that fails says why in a desktop
  notification — an older board that cannot be asked to stop holds the
  port, another program holds it, or the start cannot read its settings.
  It used to show nothing at all. A start from a terminal says it there
  only, and `davboard cards` and the other commands never notify.

### Removed

- `scripts/launch.sh`. An installed davboard comes from the release
  archive, whose menu entry starts the binary itself; a checkout runs the
  board with `just run`.

## 0.3.0 — 2026-12-07

### Added

- Every task list of the account in a sidebar, each with its own columns.
- A click on a card types in its title; the line at the foot of a column
  stays open for the next task.
- Each column sorts by hand, by due date, by title or by last change;
  completed tasks stand below the open ones, folded.
- A layout for a phone-sized window.
- A board wider than the window moves by wheel, by grabbing its ground, by
  arrows at the edges, and under a card held near an edge.
- A release archive per processor, x86_64 and aarch64, for every Linux with
  glibc 2.31 or newer: the binary, an installer that adds the command and
  the menu entry, and the licence texts of everything inside.
- A stage rule per list, `title` or `tags`, beside the columns on the page
  and as `davboard stage-rule`. `title` is the default and works as before;
  under `tags` a task's column is read from its tags alone, a drag changes
  only the tags, and no title is ever rewritten. Switching rewrites no task.
- A list the account may only read carries a lock in the sidebar. Its cards
  are shown, one line says that the account may only read it, and nothing
  that would change a task is on offer; `davboard lists` says
  `"read_only": true`, and a change is refused before the server is asked
  (exit 7, `read_only`).
- The board reloads by itself when its window gets the focus back or its
  tab is shown again — not while a card is dragged, a title or an add line
  is typed in, a dialog or menu is open or a change is on its way, and not
  within three seconds of the last load. It says nothing unless the load
  fails. Nothing reloads a board that is just looked at.
- Reload is a button in the header, beside the filter; it left the menu.
  `r` still does it.
- A list's colour is chosen on the board: the list's dot in the sidebar
  opens ten colours, and `davboard lists color <name> '#rrggbb'` sets any.
  It is written to the list's `calendar-color` on the server; a list the
  account may only read offers none and is refused (exit 7, `read_only`).

### Changed

- Switching the list asks the server once, and the overview of the lists
  three times.
- The button that shows and hides the lists keeps its place at the top
  left: the bar runs across the window above the lists, so two clicks
  without moving the mouse close and open them again.
- The header's menu is the settings menu: a gear, named "Settings", holding
  completed cards, theme, language, the keys and the account.
- A first word in capitals is offered as a column from three letters on:
  `PV` or `OK` in front of a title is no longer suggested. Tags in use are
  offered whatever their length, and a column of two letters can still be
  made by typing it.
- The project is under the MIT licence.
- A start that finds a board of another build on its port — the one that
  ran before an update — asks it to stop and takes its place, instead of
  opening the old one. A board of the same build is opened as before. A
  board built before this was added cannot be asked: the start fails with
  the line that it has to be ended once by hand, and opens nothing.

### Fixed

- A reload on coming back to the window that fails keeps the cards and
  says why once, as `r` does; while the server stays away, coming back
  again says nothing more. It used to say it on every return.
- What was typed survives a change made elsewhere in the meantime: the
  title stays in its field and the card's dialog stays open, beside the
  sentence that the task changed and what it holds now. Enter or Save then
  writes it over the new version, only the fields that were changed; Esc
  drops it, and a click elsewhere does neither. It used to be gone with the
  reload.
- A repeating task is no longer ended by completing it on the board:
  completing one is refused, with the sentence that the tasks app does it
  and moves the task to its next date. The card carries a mark, `cards`
  says `"repeats": true`, and deleting warns that every repetition goes.
- A repeating task whose single dates were changed in another app shows its
  series — it used to show whichever date stood first, and an edit rewrote
  that date. The board now changes nothing of such a task; `edit`, `move`
  and `complete` are refused (exit 7, `changed_dates`).
- Loading a list the account may only read no longer tries to bring tags in
  line with titles there — it used to fail the whole load with the server's
  403.
- A change the server answers with 403 says "The server did not allow the
  change." (`denied`) instead of an unexplained server error.
- A server that takes the connection and never answers no longer holds the
  board or a command for ever: after twenty seconds the request ends with
  the sentence that the server did not answer in time.
- A list still loads when the server refuses a write that brings a task's
  tags in line with its title: the task is shown as it stands, and one
  sentence says how many were left and why. One such refusal used to make
  the whole list unreadable.
- A card dropped anywhere on a lane lands in that lane; on an empty column it
  used to fall back into its old one.
- Making a column out of a tag in use no longer takes that tag from cards in
  other columns: a column's tag leaves a task only when the task changes its
  stage.
- A card no longer repeats its column's keyword in front of the title.
- A lane scrolls as one, so shown completed cards no longer squeeze the open
  ones.
- A menu is solid; the cards behind it no longer show through.
- A first word in capitals is a stage only when it names a column.
  `PV Anlage planen` or `DHL Paket abholen` used to get `PV` or `DHL` written
  into its tags on every load, lose every other column's tag and stand in
  "No column"; now the tags decide and nothing is written. Such a word is
  still offered as a new column. Tags written before stay.
- A task cancelled in another app (`STATUS:CANCELLED`) stands with the
  completed ones instead of among the open cards, a load no longer brings
  its tags in line with its title, and reopening it works as for a
  completed one. `cards` says `"completed": true, "cancelled": true`.
- An appointment is offered only the calendars the account may write: a
  Nextcloud's generated "Contact birthdays" no longer stands in
  `davboard calendars` or the page's choice. A calendar chosen earlier that
  has become read-only refuses the appointment before anything is written
  (`read_only`).
- A server that refuses an entry because the calendar does not take that
  kind of entry says "The server did not allow the change." (`denied`); it
  used to say that the task had changed elsewhere.
- A card that newly appears in a column — just added, made on another
  device and shown after `r`, or back after the filter is cleared — drags
  at the first attempt, and so does a new column. After a switch of the
  list, the keyboard reaches the cards in "No column" at once.
- A title, note or tag line the board rewrites keeps its `LANGUAGE` and
  other parameters another app gave it; only an `ALTREP` of the old text
  goes. A title or note set to what it already says is no longer written
  at all.
- A command that only reads — `cards`, `columns`, `stage-rule` and
  `calendars` without a change, `lists`, `contacts`, `status` — writes
  nothing. Under the `title` rule `cards` used to bring tags in line with
  titles on the server; it answers with the same columns as before. The
  page's load still does that, and so do the commands that change something.

## 0.2.0 — 2026-12-05

### Added

- Signing in on the board: a Nextcloud signs the user in on its own page and
  hands the board an app password of its own; any other CalDAV server takes
  address, user name and app password.
- The access is kept in the system keyring and nowhere else; signing out
  revokes it on the Nextcloud.
- Every operation of the page as a command that answers in JSON, with an exit
  code per kind of failure, and a skill that tells an AI agent how to use it.
- German and English, light and dark.
- `scripts/launch.sh`, which builds the release binary when the checkout
  moved on, and an application icon.

### Changed

- A drag into a column writes the column's keyword in front of the title and
  sets its tag.
- **Breaking:** `DAVBOARD_URL`, `DAVBOARD_USER` and `DAVBOARD_LIST` in `.env`
  no longer configure the board, and the recipes `login`, `logout` and `lists`
  are gone. Sign in on the board; `davboard lists` and `davboard use` choose
  the list.

## 0.1.0 — 2026-12-05

### Added

- A kanban board on one CalDAV task list: columns from tags and from the first
  word of a title, creating, editing, completing and deleting tasks, drag and
  keyboard, and writes the server refuses when the task changed elsewhere.
