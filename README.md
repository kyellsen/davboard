# davboard

> A local kanban board that is a view and editor on one CalDAV task list

The tasks stay where they are — in a task list on a CalDAV server, the same
one the phone and Thunderbird show. davboard draws that list as columns and
writes every change straight back to the server. It keeps no database of its
own; what it stores is who is signed in, and which tags are columns of which
list, in which order.

![The board on the demo's task list: a sidebar with three lists, one of them read-only, and the columns No column, ANFRAGE, ANGEBOT and TERMIN with their cards — due dates, tags, the linked contact with call, mail and map, and an appointment](docs/images/board.png)

**Author:** Kyell Jensen

## Install

> **Status:** 0.3.0 is the first release. The board is in daily use on one
> Nextcloud; what has not been tried — Apple Reminders on the same list
> among it — is in [ROADMAP.md](ROADMAP.md).

davboard runs on Linux, on x86_64 and aarch64, on every distribution with
glibc 2.31 or newer — Debian 11, Ubuntu 20.04, Linux Mint 20 and what came
after them, Fedora, Arch and CachyOS. It needs a browser and a keyring
service (KWallet, GNOME Keyring or any other Secret Service). The archive
was installed and started on Fedora, Debian 12, Ubuntu 22.04 and 24.04.

From a release, take the archive for your processor, then:

```bash
tar -xzf davboard-<version>-x86_64-unknown-linux-gnu.tar.gz
cd davboard-<version>-x86_64-unknown-linux-gnu
./install.sh
```

That puts the command, an entry in the application menu and the icon under
`~/.local`, for this user; `sudo PREFIX=/usr/local ./install.sh` installs
for everyone, and `./install.sh --uninstall` removes it again. The release
lists the archives' checksums in `SHA256SUMS`. A Homebrew formula is built
with every release and not published ([ROADMAP.md](ROADMAP.md)).

To build it yourself you need Rust, Node and pnpm, and nothing else of this
repository's tooling:

```bash
pnpm --dir web install --frozen-lockfile
pnpm --dir web exec vite build
cargo build --release --locked
```

The result is the one file `target/release/davboard`, with the page inside.
In a checkout set up with `just setup`, `just run` builds it and starts the
board, and `just run cards` runs one command.

## Connect your task list

Start `davboard` — from the application menu, or with the command of the same
name. Your browser opens the board, and on the first start it asks two things:

1. **Where your Nextcloud is.** Type its address and press *Sign in with
   Nextcloud*. A tab opens with the Nextcloud's own sign-in page; sign in
   there as you always do and allow access for "davboard". The board never
   sees your password: the Nextcloud hands it an access of its own, listed
   under *Settings → Security → Devices & sessions* as `davboard (<this
   computer>)`, where you can revoke it at any time.
2. **Which task list to show first.** The sidebar lists them all afterwards,
   one click apart; every list has its own columns.

That is all. The access is kept in the system's keyring (KWallet, GNOME
Keyring, the macOS Keychain, the Windows Credential Manager) — never in a
file — so the next start goes straight to the board. *Sign out* in the
settings menu forgets it on this computer and revokes it on the Nextcloud.
Started while it already runs, davboard opens the running board in the
browser. After an update the board that runs is the old build: the new one
asks it to stop, takes its port and opens itself instead. A board built before
this was added cannot be asked: the start says so, and that board has to be
ended once by hand. A start from the application menu that fails says why in
a desktop notification.

For a CalDAV server that is no Nextcloud, choose *Another CalDAV server* and
enter its address, your user name and an app password you made for davboard.

The board is in English or German, following your browser; the settings menu
(the gear) switches it, and light and dark with it.

## Working on the board

- **Click a task and type** to change its title; `Enter` keeps it, `Esc`
  leaves it as it was. Note, due date, tags, contacts and appointments are
  behind the task's ⋯ (or a click on its date).
- **The line at the bottom of every column stays open:** type a task, press
  `Enter`, type the next one.
- **Each column sorts its own way** — by hand, by due date, alphabetically,
  or last changed first (the ⇅ in its header). Dragging arranges a column
  that is sorted by hand; the choice is kept in this browser.
- **Completed tasks stand below the open ones**, folded into "Completed (n)"
  at the foot of their column. A task cancelled in another app stands with
  them, and reopens the same way.
- **A repeating task carries a ↻ mark** and is completed in your tasks app,
  which moves it to its next date — completed on the board it would end
  altogether, so the board refuses. It is edited and moved like any other
  task, unless single dates of it were changed in another app: then the
  board shows it and changes nothing of it. Deleting it deletes every
  repetition.
- **The sidebar** (the button left of the list's name) shows every task
  list of the account, in the colours the Nextcloud gives them. A click on
  a list's dot offers ten colours; the one picked is the list's on the
  server, where other clients that show list colours read it.
- **A list shared with you for reading only carries a lock** in the sidebar.
  The board shows its cards and says in one line that the account may only
  read it; adding, typing, dragging, completing and deleting are off there,
  and loading it changes nothing on the server.
- **More columns than the window is wide:** the mouse wheel moves the board
  sideways wherever nothing under it scrolls up and down, the empty ground
  of the board can be grabbed and pulled, an arrow at either edge steps one
  column on, and a card held near an edge scrolls the board under it.
- **On a phone-sized window** the columns are swiped one at a time and the
  sidebar slides over the board. The page can be added to a home screen —
  but it is served by davboard on this computer and reaches no further
  (ROADMAP.md).

The board talks to the server when it loads, when you come back to it and
when you change something. It opens at once on the picture of your last
visit and fetches the current list behind it; what you change shows at once
and is taken back if the server refuses. When its window or tab gets the
focus again, the board loads what another device changed — unless you are
in the middle of something: dragging, typing, a dialog or a menu open. `r`
or the ↻ beside the filter loads it at any time. If a task
changed elsewhere since the board loaded it, your change is refused, the
board reloads and says so — nothing is overwritten. What you typed stays in
its field or dialog; save again to write it over the new version, or press
Esc to drop it.

## People, appointments and links

A task is usually about someone, happens at some time and points somewhere.
The board shows all three from what the account already holds — the address
book and the calendar beside the task list — and adds no place of its own.

- **A link in a note is one click.** A web address, a mail address,
  `tel:+49…`, `geo:54.3,10.1` and `mid:<Message-ID>` in a task's note show as
  small buttons on the card and in its details: the page opens beside the
  board, the rest goes to whatever the system uses for it — the mail program,
  the phone, the map. `mid:` opens one mail in a mail program that knows the
  scheme, such as Thunderbird: paste it into the note of the task the mail
  started. The note itself stays plain text; nothing is written.
- **A task names its contacts.** In the details, *Find in the address book*
  searches the account's address books (CardDAV) by name, organisation, mail
  address or number. A linked contact shows on the card with one click each
  to call, write and find the way; the details list every number and
  address. The board reads the address book and never changes it. The link
  is one standard line on the task (`CONTACT`), so it travels with the task
  and is gone with it.
- **A task gets an appointment.** In the details, *New appointment* takes a
  day, optionally from when until when, and a place — the first contact's
  address is filled in. It is made in a calendar of the account that it may
  write, chosen once per task list, as an ordinary event that names its
  task; the card shows
  the next one. The board can delete it again. Moving it is done in the
  calendar, on any device, and the board shows where it stands now.

Contacts and appointments need nothing set up: the address books and
calendars are found on the server the task list is on. A server without
either leaves the board as it is.

## From the shell, and for agents

The same command works on the list without the board, and answers in JSON:

```bash
davboard cards --column ANGEBOT
davboard add "Müller Weide" --column ANFRAGE --due 2027-02-03
davboard move <uid> --column TERMIN
davboard complete <uid>
davboard contacts thomsen
davboard edit <uid> --add-contact <the contact's href>
davboard schedule <uid> --start 2027-02-03T08:00:00Z --location "Hofweg 2"
```

`davboard --help` lists every command: `status`, `lists`, `use`, `cards`,
`columns`, `add`, `edit`, `move`, `complete`, `reopen`, `delete`, `contacts`,
`calendars`, `schedule`, `unschedule`, `login`, `logout`. Each talks CalDAV itself, with the access from the keyring — no
running board, no browser and no mail client is needed, and the password is
never printed. A failure is JSON on standard error with an exit code per kind
(`davboard --help`, at the end). For AI agents the repository ships a skill,
[skills/davboard/SKILL.md](skills/davboard/SKILL.md).

## Try it without an account

```bash
just setup    # venv, web dependencies, the frontend, git hooks
just demo     # the board on a throwaway CalDAV server with sample tasks
```

`just demo` needs no sign-in: it starts a CalDAV server on a loopback port,
fills it with a tree-care business's week — tasks, an address book, a
calendar and a list the account may only read, all invented — and opens the
board on it.
Nothing it shows is kept.

## How a task finds its column

A column is a tag, and always one word of letters — ANGEBOT, Termin. Create
columns in the board — the tags already in use are offered — and rename,
reorder or remove them there.

Each list reads a task's column one of two ways, chosen beside its columns
(or with `davboard stage-rule`): **in the title**, the default, or **tags
only**. Switching rewrites no task.

### In the title (the default)

Works in every app, also on a phone that shows no tags — a title is the one
field every client shows and edits. The price: a drag rewrites the first
word.

- A title that **starts with a column's name in capitals** names its stage
  itself: `ANGEBOT Müller Weide` stands in the column ANGEBOT, and the board
  adds the tag to match. This is the way to move a task from the phone:
  retype the first word.
- Otherwise the task's **tag** decides.
- Otherwise it stands in **No column**.

**Dragging a card into a column** puts the column's word in front of its
title and sets the tag: `Müller Weide` dragged into ANGEBOT becomes
`ANGEBOT Müller Weide`, and dragged on into TERMIN, `TERMIN Müller Weide`. A
card created in a column gets the word the same way. **Dragged into No
column**, the card loses word and tag. Moving a card up or down within its
column changes nothing but its place. On the board the word is not repeated
on the card, since the column head or a tag already shows it; typing in the
card shows the whole title.

**A column's tag is taken from a task only when the task changes column** —
by a drag, or by a retyped first word. Making a column out of a tag that is
in use changes no task: a card whose title names another column stays there
and keeps the tag as a label.

A first word in capitals that names no column is just a word: `PV Anlage
prüfen` stands where its tags put it, and the board writes nothing for
`PV`. From three letters on (`TÜV`, not `PV`) such a word is offered as a
new column; once a column of that name exists, the card stands in it.
Dragged into ANGEBOT it becomes `ANGEBOT PV Anlage prüfen`: a word in
capitals that names no column is never taken away.

### Tags only

Titles stay untouched. The price: the column shows only in apps that show
tags.

- The task's **tags** decide: of the columns it is tagged with, the first
  in the board's order.
- Otherwise it stands in **No column**.

A drag changes only the tags, a card created in a column gets the tag and
no word, and loading writes nothing. A title is never read for a column:
`ANGEBOT Müller Weide` is simply a title here and shows whole on the card.
Columns stay one word of letters, so a list can be switched back.

## Keyboard

| Key | Does |
|---|---|
| `←` `→` `↑` `↓` or `h` `j` `k` `l` | move between cards and columns |
| `Home`, `End` | to the first or the last column |
| `Shift` + arrows | move the card up, down, or into the next column |
| `Space`, `↑` `↓`, `Space` | lift the card, move it within its column, drop it (`Esc` cancels) |
| `Alt` + `←` `→` | move the column |
| `n` | new card in this column: type, `Enter`, type the next |
| `Enter` | type in the card's title (`Esc` leaves it as it was) |
| `e` | note, due date, tags, contacts and appointments of the card (`Ctrl`+`Enter` saves) |
| `c` | complete or reopen the card |
| `Delete` | delete the card, on the server |
| `/` or `f` | filter (`Esc` clears) |
| `s` | sort this column another way |
| `d` | show or hide completed cards |
| `b` | show or hide the lists |
| `r` | reload from the server |
| `t` | light or dark; without a pick the board follows the system |
| `Shift` + `n` | new column |
| `F2` | rename the column |
| `?` | this list, in the board |

The settings menu (the gear) holds the rest: completed cards, light and
dark, language, the keys, and signing out.

## Structure

- `crates/davboard/` — the app: CalDAV and the stage rules (the core), the
  local web server and the command line around it
- `web/` — the board's page, built into the binary
- `skills/davboard/` — the skill that tells an AI agent how to use the command
- `packaging/` — what an installed davboard consists of beside the binary:
  the menu entry, the icon, the installer of the release archive and the
  Homebrew formula
- `scripts/dist.sh`, `scripts/publish.sh` — build the release archives and
  publish them ([docs/development/release.md](docs/development/release.md))
- `src/davboard/` — the throwaway CalDAV server behind `just demo` and the tests
- `tests/` — the Python tiers; the Rust tests are beside their code
- `local.just` — the app's recipes
- [ARCHITECTURE.md](ARCHITECTURE.md) — why it is built this way
- [ROADMAP.md](ROADMAP.md) — what is not built, and what is not yet verified
- [CHANGELOG.md](CHANGELOG.md) — what changed, version by version
- [SECURITY.md](SECURITY.md) — what counts as a vulnerability, and where to
  report one

## Quality checks

```bash
just fix      # format and autofix lint issues
just check    # the static gate: Python, Rust, web
just test     # unit + integration, Radicale included
just ci       # the gate and every tier, the end-to-end run included
```

## Licence

[MIT](LICENSE). davboard is an independent project, not affiliated with or
endorsed by Nextcloud GmbH; "Nextcloud" is their trademark.
