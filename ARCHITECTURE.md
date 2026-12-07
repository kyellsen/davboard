# Architecture — why davboard is built this way

What the code does is in the code; each module opens with its part. This file
holds the decisions behind it and the measurements they rest on.

## 1. The server is the only store

The board holds no task. Every load reads the list from the server, every
change is one conditional write, and what the page shows afterwards is what
the server answered. What davboard stores is who is signed in
(`account.json`, §7) and `davboard.json`: the names of the columns of each
task list, in order, and the calendar its appointments are made in (§10),
under the list's path. A file from before lists had
columns of their own names them at the top; the first list that reads it
takes them, and the file is rewritten (`Settings::adopt`).

**Why:** the list is also edited on the phone and in Thunderbird. A second
copy would need a sync, and a sync needs conflict rules; a view needs neither.

**The page keeps a picture of the last load** in the browser's storage
(`web/src/lib/snapshot.ts`), one per list of the account, and shows it while
the list is fetched, so a start on a slow connection — or a switch to another
list — is not a blank page. It is a picture, not a copy to work on: the page
takes no input until the server has answered, nothing is ever written from
it, and all of them are thrown away on sign-out. It holds task titles in the
browser profile, as the browser's own history does; no credential is near it.

**What makes the board fast is fewer requests, not a second copy.** The
overview of the lists is one listing per calendar home, however many
calendars it holds (`FindCalendars` in `dav.rs`); a switch of the list asks
the server about that one list (`Dav::task_list`); and every CalDAV client of
a run is built on the same connections (`Session::http`). **Why:** a cache of
tasks beyond the page's picture would be the second copy this section rules
out, and the wait it was meant to hide was requests nobody needed
(LOGBOOK.md, 2026-12-06).

**A request waits twenty seconds for its answer, and is not sent again**
(`net::TIMEOUT`, `Dav::in_time`): every CalDAV and CardDAV request, like the
sign-in's own. Running out is a server that cannot be reached, with the
sentence that it did not answer in time. **Why:** a server that takes the
connection and then says nothing — a proxy with a dead upstream, a laptop
that woke on another network — used to hold the page and the command for as
long as it liked. No retry: a write that got no answer may have been stored
all the same, so what comes next is a reload, and that is the user's.

**A change shows before the server has answered** (`run` in
`web/src/lib/Board.svelte`): the page lays what is on its way over the
server's last answer — the new card, the new title, the card in its new
place — and drops it when the answer arrives or the server refuses. Every
answer is the whole board, so nothing the page laid over it can outlive a
write.

**How the board is looked at stays in the browser** (`web/src/lib/prefs.ts`,
`theme.ts`, `i18n.svelte.ts`): how each column is sorted, whether the sidebar
is open, light or dark, the language. **Why:** none of it is the list's
state — the phone sorts as it likes — and a sort written to the server would
be a second manual order to keep in step with §6. Sorting is therefore the
page's (`lanes.ts`); the core's one promise about order is that completed
tasks come after open ones.

## 2. A core, and thin shells around it

`crates/davboard` is one binary in three layers:

| Layer | Modules | Knows |
|---|---|---|
| Core | `ical`, `task`, `order`, `stage`, `vcard`, `event`, `dav`, `board`, `settings` | CalDAV, CardDAV and the rules — nothing about a browser, a terminal or a keyring |
| Session | `account`, `secrets`, `login`, `session`, `setup` | who is signed in, where the password is, how to sign in and out |
| Shells | `server` (the page on `127.0.0.1`), `cli` (JSON on the command line) | how one kind of caller asks |

Both shells call the same `Board` and the same `setup` functions, so a rule
holds for the page, for a script and for an agent alike, and a third shell —
an app window, an MCP server (ROADMAP.md) — is a new file in the last row.
The page (`web/`) is embedded from `web/dist/`; its look is in one file of
design tokens (`web/src/tokens.css`), its texts in one file per concern
(`web/src/lib/messages.ts`), so a new look or a new language touches neither
the board's logic nor the server.

**The command line is the complete interface on its own.** Every card and
column operation the page offers is a command that talks CalDAV directly,
with the access from the keyring: no board has to run, and no browser or
mail client is involved. It answers in JSON, fails with a code per kind of
failure, never prompts, and has no command that prints the password.
**Why:** an agent must be able to work on the list from a shell, and a
credential an agent can read is one it knows.

The browser never sees the app password and never talks to the CalDAV
server. Every route of the local server is guarded (`server.rs`), because a
page on any website can send requests to `127.0.0.1`:

| Guard | Stops |
|---|---|
| `Host` must be `127.0.0.1:<port>` or `localhost:<port>`, on every route | DNS rebinding: a foreign name that resolves to the loopback address |
| `Origin`, where the browser sends one, must be the board's own, on `/api` | a form or a script on another site |
| `x-davboard-token` must carry the token of this start, on `/api` | everything else: the token is random per start and exists only in the served page, which another origin cannot read |

The token header is a custom one, so a cross-origin request needs a preflight
the server never answers. The page gets a `Content-Security-Policy` of
`default-src 'self'`.

**A start replaces a board of another build** (`main.rs`, `port_taken`). The
page carries, beside the token, the build of the binary that serves it: the
length and modification time of its file, read once at its start — no hash,
no version number. A start that finds its port taken reads the page. A board
of the same build is opened in the browser, and the start is done. A board of
another build is asked to stop with `POST /api/quit`, a route behind the same
guards as every other; it answers, finishes what is under way and frees the
port, and the new start serves on it. Which of the two is newer is not asked:
the one being started wins. A build that cannot be read is empty, and an
empty build on either side is treated as the same. A page with no build
element is a board from before the route existed: the start fails with one
line that says to end it by hand — on a desktop notification as well, when
the start has no terminal to say it in (`tell_the_desktop`).
**Why:** after an update the board that runs is the old build, and a start
that only opened it kept the user on it until they found the process.
A program on this machine that can read the page can stop the board — it
could already do everything else with the token; a website still cannot.

## 3. Writes touch only the lines the board owns

A task on the server carries more than the board shows: alarms with Apple's
location data, recurrence rules, attendees, time zones, properties of clients
that do not exist yet. The board owns `SUMMARY`, `DESCRIPTION`, `DUE`,
`STATUS` with `COMPLETED` and `PERCENT-COMPLETE`, `CATEGORIES`, `CONTACT`
(§9), `X-APPLE-SORT-ORDER`, and the stamps `LAST-MODIFIED` and `DTSTAMP` every
writer owes. `DTSTART` follows `DUE` only where it was its exact copy, which
is how Apple Reminders writes a due date. Every other line goes back byte for
byte, folds included. `SEQUENCE` is left alone: it counts revisions for
scheduling, and a task list has none.

**A text line the board rewrites keeps its parameters** (decided
2026-12-06, `set_text` in `task.rs`). Where `SUMMARY`, `DESCRIPTION` or
`CATEGORIES` gets a new value, `LANGUAGE` and every parameter the board does
not know — an `X-` one or any other — stay as written; `ALTREP` goes, because
it points at another form of the old value (RFC 5545, 3.2.1) and would
contradict the new one. A line set to the value it has stays as received,
`ALTREP` included. **Why:** checked before the change, every rewrite dropped
the parameters, and a line set to its own value was rewritten without them —
a write for nothing that cost another client its `LANGUAGE`.

**`DUE` is written as the board writes it** (decided 2026-12-06): a date, or
a UTC date-time, whatever the line said before. A due time in a `TZID` comes
back in UTC, and the `VTIMEZONE` it named stays in the object, unused.
**Why:** both are valid iCalendar and every client reads a UTC instant; an
unused `VTIMEZONE` harms nothing, and keeping the zone would put its rules on
the write path.

**Measured, 2026-12-05:** both iCalendar crates that were tried rebuild the
object on output and change lines nobody asked them to touch. On a task as
Apple Reminders writes it (`crates/davboard/tests/data/apple_reminder.ics`):

| Crate | What a parse-and-write changed |
|---|---|
| `calcard` | the order of `RRULE` parts and of parameters; it escaped the comma inside the `geo:` URI of `X-APPLE-STRUCTURED-LOCATION` |
| `icalendar` | it added a `UID` and a `DTSTAMP` to nested components and dropped the quotes of parameter values |

So `ical.rs` does not model iCalendar. It keeps the item as its content lines,
raw and still folded, and replaces, inserts or removes only the lines of the
property it is told to set; a property set to the value it already has keeps
its line as received. The proof is two tests: `ical.rs` round-trips the Apple
item byte for byte, and `tests/caldav.rs` drives every kind of write through a
real server and compares every foreign line before and after.

`libdav` does the transport — discovery, listing, `If-Match` and
`If-None-Match` — and hands the calendar data through as text.

**A list's colour is the one line of a list the board writes** (decided
2026-12-06, `board::set_colour`): Apple's `calendar-color`, as `#rrggbb`, in
one `PROPPATCH` of that property alone, and only when the user picks a
colour — on the page from the ten of `tokens.css`, on the command line
any. The board keeps nothing about it; the colour is read back through the
overview of the lists, which the page and the command load anyway. A list
the overview marks as only to be read is refused before any request (§12).
**Why:** the colour is the list's, and every client that shows list colours
reads it there; a colour kept in `davboard.json` would be a second one the
phone never sees.

## 4. A change that lost a race is refused

The page sends the ETag it saw with every change. The board refuses a change
whose ETag is not the one it last read, and writes with `If-Match`, so the
server refuses one that was overtaken since. Either way the answer is a
conflict; the page reloads and says so. Nothing is merged and nothing is
retried: the user looks at the task as it is now and decides again.

**What was typed stays where it was typed** (decided 2026-12-06, `keep` in
`run`, `Board.svelte`). A title stays in its open field, beside the sentence
that the task changed elsewhere and what it reads now; the card's dialog
stays open with the changes laid over the new version and the new values of
those fields named. Enter or Save writes against the new ETag, and only what
still differs from the new version — a field the other device changed and
the user did not stays the other device's. Esc drops it. Nothing else
saves it: leaving the kept title field, which saves a title typed without a
conflict, leaves it open with its text, and until Enter or Esc a click on a
card or a key of the board does nothing. Where something
else has been opened meanwhile, or the task is gone, the page says it in a
toast as before. **Why:** a lost race used to cost the text, and typing it
again was the user's only way back; a save that is a second, deliberate
step keeps "nothing is merged" true.

## 5. The stage is in the title or in a tag

The rules are in `stage.rs` and, for the user, in the README. The reasons:

- **A tag is the column** because `CATEGORIES` is the one grouping field every
  CalDAV client stores.
- **The title can name the stage, and wins**, because not every client shows
  or edits tags — and the title is the one field all of them do. A task can be
  moved from any device by retyping its first word.
- **The board follows the title on load** (under the `title` rule): where the
  tags of an open task do not name its title's keyword yet, it puts that tag
  in and takes every other column's tag out, so a client that filters by tag
  sees the task move. These are the only writes a load makes. A completed
  task is not touched, and neither is a cancelled one (`STATUS:CANCELLED`):
  both are closed, stand with the completed cards, and reopen alike.
- **A command that only reads writes nothing** (decided 2026-12-06):
  `cards`, `columns`, `stage-rule` and `calendars` without a change read the
  list with `Board::read`, which leaves the tags as the server holds them.
  The page's load follows the titles, and so does every other command
  (`Command::only_reads` names each one). The view is the same either way:
  under the `title` rule the keyword places the card, whatever its tags say.
  **Why:** every board command used to load, so an agent that only asked
  what is on the board wrote to the list.
- **A load never fails because one of these writes did** (decided
  2026-12-06). A task that changed elsewhere in the meantime is left for
  the next load, silently. A write the server refuses — 403 where the
  account may not write and the server reported no privileges (§12), 507
  where the space is used up — leaves the task shown as the server holds
  it, and the view's `problems` say once per load how many tasks could not
  be brought in line and why. A server that cannot be reached, or that
  refuses the sign-in, still fails the load: then the list itself cannot be
  read. **Why:** mirroring is a courtesy to other clients, and the list was
  read before it starts; one refused courtesy used to make the whole list
  unreadable.
- **A column's tag leaves a task only when the task changes its stage**
  (decided 2026-12-06): by a drag, or by a retyped first word, which a load
  sees as a keyword the tags do not name yet. Tags that name the title's
  stage already are left as they are. So creating or renaming a column takes
  no tag from any task, and a column change reads the list again first, so
  that every task has met the first rule under the columns as they were. The
  price is a task with two column tags — the title says which one it stands
  in, and a client that filters by tag lists it under both, as it did before
  the second tag was a column.
  **Why:** the board used to drop every other column's tag on every load,
  so a column named like a tag in use took that tag from each open task
  whose title named another stage (LOGBOOK.md, 2026-12-06).
- **A drag writes the stage into the title** (decided 2026-12-05): the card
  leaves with the column's keyword in front and the column's tag, and a drag
  into "No column" takes both away. So a card the board moved shows its stage
  on every client, whether that client shows tags or not, and nothing bounces
  back: what a move writes is what the three rules read. Only a move between
  columns does this, and creating a card in a column; a new place within the
  column, and a load, never edit a title.
- **A column is one word of letters**, so that its name in capitals is a
  keyword the first rule reads back. A tag of two words can be a label, not a
  column.
- **A first word in capitals is a keyword only when it names a column**
  (decided 2026-12-06). `PV Anlage planen`, `DHL Paket abholen`, `TÜV Auto`
  stand where their tags put them, and a load writes nothing for the word.
  Such a word is offered as a column (`View::suggestions`, computed when the
  view is read) from three letters on, since one of two is an abbreviation
  more often than a stage; once the column exists the next load mirrors it
  like any keyword, so a stage typed on the phone still becomes a column without
  the board writing first. Tags the earlier rule wrote stay: they may be the
  user's by now. **Why:** every first word of two capitals used to be a
  stage. It was written into the tags on load, took every other column's tag
  with it, and put the card in "No column" — a write nobody asked for, on
  every list of the account that was opened (LOGBOOK.md, 2026-12-06).
- **A first word in capitals that names no column is kept** by a drag, with
  the keyword put in front of it. Replacing it would delete what may be no
  stage at all (`PV Anlage prüfen`), and the prime directive forbids that
  guess.
- **A list can read its stages from the tags alone** (decided 2026-12-06):
  a setting per list, the stage rule, `title` or `tags`, kept beside its
  columns in `davboard.json`. Everything above is `title`, and stays the
  default, because it is what lets the board rest on plain CalDAV where a
  client shows no tags. Under `tags` a title is never read for a stage and
  never written: of the columns a task is tagged with, the first in column
  order decides (column order, because some clients reorder `CATEGORIES`);
  a drag and a card created in a column write only the tags; a load writes
  nothing. The price is stated where the switch is: the column then shows
  only in clients that show tags.
  **Why:** a drag that rewrites a title is a change to a field the user
  typed, and some users do not want that for any benefit; a setting per
  list lets one list follow the phone and another keep its titles.
  Switching rewrites no task in either direction — a keyword left in a
  title is a word like any other under `tags`, and back under `title` the
  next load mirrors keywords into tags as it always does. Columns stay one
  word of letters under both rules, so a switch back never meets a column
  the first rule cannot read.

## 6. Manual order is `X-APPLE-SORT-ORDER`

Found, 2026-12-05:

- **Nextcloud Tasks** reads and writes `x-apple-sort-order`; without one it
  sorts by the seconds from 2001-01-01 to `CREATED`
  ([`src/models/task.js`](https://github.com/nextcloud/tasks/blob/master/src/models/task.js)).
- **Tasks.org** documents the same property for its manual sort, as compatible
  with Apple Reminders and Nextcloud Tasks
  ([manual sort mode](https://tasks.org/docs/manual_sort_mode.html)).
- **Apple** documents nothing. The property is seen in what Reminders exports;
  whether Reminders on a CalDAV account honours a value another client wrote
  is not verified (ROADMAP.md).

The board writes the midpoint between the neighbours, ±1024 at an end, and
renumbers the column only when no integer is left between two cards
(`order.rs`). A new card in an empty column gets Nextcloud's default, so it
sorts the same there.

## 7. The password is in the system keyring, and nowhere else

davboard is a device app, like a mail client: it holds an access of its own
on the machine it runs on.

- **Signing in to a Nextcloud is its Login Flow v2** (`login.rs`): the board
  asks the server for a login page, the user signs in there in the browser —
  second factor included — and the server hands the board an app password
  made for it, named after the device. The user's password never passes
  through davboard, and the app password can be revoked in the Nextcloud's
  security settings without touching any other device. The login page and
  the poll address must be on the server that was asked; anything else is
  refused.
- **Any other CalDAV server** takes address, user name and an app password,
  typed once into the board's form or piped into `davboard login`. Plain
  `http` is refused except for this machine. This form is the one place a
  password crosses the page.
- **The app password goes into the operating system's keyring** — the Secret
  Service on Linux, the Keychain on macOS, the Credential Manager on Windows
  (`secrets.rs`, the `keyring` crate) — under the service `davboard`.
  `account.json` in the configuration directory holds server, user and the
  chosen list, never the password.
- **Without a keyring the password lasts for the run.** The page says so; it
  is never written to a file as a fallback. On the command line, where a run
  is one command, a sign-in without a keyring is refused, and a command that
  cannot reach the keyring says exactly that and exits with its own code
  (4) instead of asking.
- **Signing out revokes.** For a Nextcloud account the board deletes its app
  password on the server, then forgets account and password here; if the
  server cannot be reached it says what is left behind and where to remove
  it.

**Why not a file, and why not a store in RAM:** a secret in a file is in
every backup and readable by every agent on the machine; and a store that
forgets the password after some hours asks for it again at a terminal, which
is right for a credential that can order or delete things across a business
and wrong for a board a non-developer opens from the application menu.

**Checked by the integration tier:** a throwaway entry is stored, read back
by a second instance and deleted, in a keyring made for the run — a fresh
KWallet under `keyring-sandbox` on the maintainer's machines, a gnome-keyring
on a private bus on the CI runner (`tests/keyring.rs`, `just test-keyring`).
The test refuses the session's own keyring; against that one, a KWallet, the
same was done once by hand on 2026-12-05. With the session bus pointed
nowhere the same code reports the keyring as unreachable instead of failing
later, which that file checks on every run too. A test gives the binary an app password
as a canary and looks for it in every file it wrote, its output, every
answer and error and its arguments (`tests/login.rs`).

`DAVBOARD_URL`, `_USER`, `_PASS` and `_LIST` in the environment give an
account whole and bypass both file and keyring: that is the demo and the
tests, which run against a server without accounts. The running board can
switch such an account to another of its lists, for that run only; the
command line, where a run is one command, refuses to. The gate refuses
`DAVBOARD_PASS` in `.env` (`scripts/project_checks.py`).

## 8. The Python package is the test server

`src/davboard/` starts Radicale in-process on a loopback port over a temporary
directory — for `just demo`, for the Rust integration tests, which run it as a
child (`python -m davboard serve`), and for the end-to-end test of the built
binary. It is a development dependency and no part of the app.

**Why Radicale and not a mock:** conditional writes, ETags and discovery are
what the board depends on, and only a real server answers them the way a
server does.

## 9. A contact is read from the address book and named on the task

A task says whom it is about with the property iCalendar has for that:

```
CONTACT;ALTREP="https://cloud.example.org/remote.php/dav/addressbooks/users/kim/contacts/1.vcf":Kim Petersen
```

`CONTACT` holds a name; `ALTREP` points at "an alternate representation",
and a vCard is the standard's own example of one (RFC 5545 §3.8.4.2). The
board owns the property (§3): linking and unlinking rewrite these lines and
no other.

- **The name travels with the link.** A card says whom it is for even where
  the address is on another server, the contact was deleted, or the address
  book cannot be read. Number, mail and postal address are never copied onto
  the task: they are read from the vCard on every load, so they are the ones
  the phone has now.
- **Why not `ATTENDEE`:** it makes the task a scheduling object, and a server
  may send the person an invitation. **Why not an `X-` property:** no other
  client would ever show it. **Why not a line on the vCard:** that would be a
  write to the address book.
- **The address book is read, never written.** `vcard.rs` is a reader of the
  few properties a card shows and has no writer; `dav.rs` has no request that
  changes an address book. **Why:** the prime directive, one step further —
  a board that only reads cannot damage a contact.
- **The search runs on the server** (`Dav::search_contacts`): an
  `addressbook-query` whose text has to be contained in `FN`, `ORG`,
  `EMAIL`, `TEL` or `NICKNAME`, limited to twenty, asking for the properties
  the board shows and no photograph. The contacts the list's tasks link to
  are fetched on a load with one `addressbook-multiget` per address book,
  and only where a task links one. **Why:** an address book can hold
  thousands of cards, and downloading it to search it would be the copy §1
  rules out. Which address books there are is asked once per board.
- **What cannot be read beside the tasks never fails the board.** The view
  carries a sentence instead (`View::problems`), and the cards show the
  names their links carry.

## 10. An appointment is an event that names its task

An appointment made from a card is a `VEVENT` in a calendar of the account,
picked per task list and kept in `davboard.json`. The link is one line of
the event, `RELATED-TO:<the task's UID>`; the task is not written at all.

- **Why the event points at the task, and not the task at the event:** a
  task list read by another client looks exactly as it did, the board owns
  no further property of a task, and an appointment deleted on the phone
  leaves nothing behind that points nowhere.
- **The board makes, shows and deletes an appointment — and never changes
  one** (`event.rs`). Once stored it is the calendar's: the phone moves it,
  another client gives it an alarm or invites someone, and the board reads
  what it says now. So there is no owned-property list for events and no
  line-preserving edit to prove. A delete carries the ETag the page saw
  (§4).
- **Only a calendar the account may write is offered** (decided
  2026-12-06): `Board::calendars` leaves out what the listing reports as
  read-only — on a Nextcloud the generated "Contact birthdays" — by the same
  rule and in the same request as for task lists (§12). Choosing such a
  calendar is refused, and so is an appointment in one chosen before:
  `Board::schedule` asks the chosen calendar first, in one `PROPFIND`, and
  answers `BoardError::ReadOnly` before anything is written. **Why:** the
  server refuses the write anyway, but the user would learn what the
  calendar is from a failure instead of from the choice; one request per
  appointment made is the price of hearing it for a calendar whose rights
  changed since it was chosen.
- **Reading is one query per load:** a `calendar-query` for the events of
  that calendar that carry a `RELATED-TO` at all (`Dav::linked_events`),
  not the calendar. Without a chosen calendar there is no request.
- **A time is written as a UTC instant, a day as `VALUE=DATE`**, like a due
  date (`task.rs`); an event another client moved into a time zone is read
  through the system's time-zone database. Without an end an appointment
  lasts an hour, or the one day.
- **Why not the task's own `DTSTART` and `DUE`:** a due date is a deadline,
  an appointment a slot in the day, and a job has both. And the calendars
  of the phones show events, not tasks.

Not verified on a Nextcloud: ROADMAP.md.

## 11. A repeating task is shown, never ended and never rewritten

A task repeats when its VTODO carries an `RRULE` or an `RDATE`. Where single
dates of it were changed, the calendar object holds several VTODOs: the
series, and one per changed date with a `RECURRENCE-ID`.

- **What is shown is the series**: the VTODO without a `RECURRENCE-ID`, or
  the first where every one carries one (`Item::component`). One calendar
  object is one card, marked as repeating (`repeats`).
  **Why:** the editor used to take the first VTODO it found, which in such an
  object can be a changed date — the card showed one date's title, and an
  edit rewrote that date instead of the task (LOGBOOK.md, 2026-12-06).
- **Completing a repeating task is refused** (`BoardError::Repeating`), with
  the sentence that the tasks app does it. **Why:** Tasks.org and Apple
  Reminders complete one date by moving the series to its next one; what the
  board can write is `STATUS:COMPLETED` on the series, which ends it for
  them. Moving it on would need the next date, and computing that from an
  `RRULE` is the work of a recurrence library the write path does not have
  (§3). Reopening has no rule: it only takes back what another client wrote.
- **A repeating task with changed single dates is not written at all**
  (`BoardError::ChangedDates`, `Board::changeable`): no edit, no move, no
  completion, no mirroring on load, no new number when its column is
  renumbered, no new tag when its column is renamed. **Why:** the board
  edits one VTODO, and which lines of the series a changed date repeats and
  which it overrides is the other client's model. A title rewritten on the
  series alone leaves the changed dates with the old one. Refusing costs a
  sentence; guessing costs someone's data.
- **Deleting stays possible** and deletes the calendar object, every date
  with it; the page says so before it asks.
- **One VTODO with an `RRULE` is edited and moved like any other**: those
  writes touch the owned lines of the one VTODO, and the rule is a foreign
  line that goes back byte for byte (§3).

## 12. A list the account may only read is shown, and no write is tried

A task list can be shared with an account for reading only. The server says
what the account may do in `DAV:current-user-privilege-set` (RFC 3744, 5.4).

- **The privileges are asked in the requests that are made anyway**: the
  overview of the lists (`FindCalendars`) and the one `PROPFIND` that
  chooses a list (`Dav::task_list`) each ask for one property more.
  **Why:** a start waits for the overview, and it is three requests however
  many calendars there are (§1); a request per list would undo that.
- **Read-only means: privileges are reported, and neither `write` nor
  `write-content` nor `all` is among them** (`read_only` in `dav.rs`). No
  set, or an empty one, leaves the list writable. **Why:** a server need not
  report privileges, and an empty element is how one answers for a property
  it does not have. A writable list taken for read-only would lock its owner
  out with nothing to click; the other mistake costs one refused write, said
  as what it is (below).
- **The answer is kept with the account** (`Account::read_only`): written
  when the list is chosen, and again by every overview that finds it changed
  (`setup::lists`). **Why:** a command starts fresh and makes no overview,
  so it needs the answer on disk; the page asks for the overview at every
  start, so a right that changed on the server is known after the next start
  of the page or the next `davboard lists`. An account from the environment
  has nothing on disk: its page learns from the overview, and a command with
  it hears of the list from the server's refusal.
- **On such a list the board writes no task** (`BoardError::ReadOnly`, from
  `Board::writable`, before any request): none is created, edited, moved,
  completed or deleted, no column is renamed — a rename rewrites tasks —
  and a load mirrors nothing (§5). Columns, their order and the stage rule
  stay the user's to change: they are in the board's own settings file. An
  appointment is made in a calendar, not on the list (§10).
  **Why refuse where the server would anyway:** a load would send one doomed
  write per task whose tags trail its title, on every load, and the user
  would learn what the list is from a failure instead of from the page.
- **A write the server answers with 403 is said as that** on any list:
  `DavError::Refused` keeps the status of a refused write apart from a
  server that cannot be reached, and 403 becomes `BoardError::Denied`, "The
  server did not allow the change." **Why:** it used to arrive as `writing
  the task: http request returned 403 Forbidden` under "the server did not
  play along", which reads like an outage — and it is what is left where a
  server reports no privileges.

Measured against Radicale 3 with rights from a file (`testserver.py`): a
collection the account may only read reports `read` and `read-free-busy`,
one it may write adds `write`, `write-content` and `all`. Not verified on a
Nextcloud share or a Deck board (ROADMAP.md).
