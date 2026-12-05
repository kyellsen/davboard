# Architecture — why davboard is built this way

What the code does is in the code; each module opens with its part. This file
holds the decisions behind it and the measurements they rest on.

## 1. The server is the only store

The board holds no task. Every load reads the list from the server, every
change is one conditional write, and what the page shows afterwards is what
the server answered. The one thing davboard stores is `davboard.json` in the
settings directory: the names of the columns, in order. The browser keeps one
thing of its own, the light or dark pick, where it differs from the system's.

**Why:** the list is also edited on the phone and in Thunderbird. A second
copy would need a sync, and a sync needs conflict rules; a view needs neither.

## 2. One binary, a page on the loopback interface

`crates/davboard` is the whole app: it serves the page embedded from
`web/dist/` on `127.0.0.1` and talks CalDAV on the other side. The browser
never sees the app password and never talks to the CalDAV server.

Every route is guarded (`server.rs`), because a page on any website can send
requests to `127.0.0.1`:

| Guard | Stops |
|---|---|
| `Host` must be `127.0.0.1:<port>` or `localhost:<port>`, on every route | DNS rebinding: a foreign name that resolves to the loopback address |
| `Origin`, where the browser sends one, must be the board's own, on `/api` | a form or a script on another site |
| `x-davboard-token` must carry the token of this start, on `/api` | everything else: the token is random per start and exists only in the served page, which another origin cannot read |

The token header is a custom one, so a cross-origin request needs a preflight
the server never answers. The page gets a `Content-Security-Policy` of
`default-src 'self'`.

## 3. Writes touch only the lines the board owns

A task on the server carries more than the board shows: alarms with Apple's
location data, recurrence rules, attendees, time zones, properties of clients
that do not exist yet. The board owns `SUMMARY`, `DESCRIPTION`, `DUE`,
`STATUS` with `COMPLETED` and `PERCENT-COMPLETE`, `CATEGORIES`,
`X-APPLE-SORT-ORDER`, and the stamps `LAST-MODIFIED` and `DTSTAMP` every
writer owes. `DTSTART` follows `DUE` only where it was its exact copy, which
is how Apple Reminders writes a due date. Every other line goes back byte for
byte, folds included. `SEQUENCE` is left alone: it counts revisions for
scheduling, and a task list has none.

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

## 4. A change that lost a race is refused

The page sends the ETag it saw with every change. The board refuses a change
whose ETag is not the one it last read, and writes with `If-Match`, so the
server refuses one that was overtaken since. Either way the answer is a
conflict; the page reloads and says so. Nothing is merged and nothing is
retried: the user looks at the task as it is now and decides again.

## 5. The stage is in the title or in a tag

The rules are in `stage.rs` and, for the user, in the README. The reasons:

- **A tag is the column** because `CATEGORIES` is the one grouping field every
  CalDAV client stores.
- **The title can name the stage, and wins**, because not every client shows
  or edits tags — and the title is the one field all of them do. A task can be
  moved from any device by retyping its first word.
- **The board follows the title on load**: it makes the tags of an open task
  agree with its title's keyword, so a client that filters by tag sees the
  same stage. These are the only writes a load makes. A completed task is not
  touched.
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
- **A first word in capitals that names no column is kept**, with the keyword
  put in front of it. Replacing it would delete what may be no stage at all
  (`PV Anlage prüfen`), and the prime directive forbids that guess.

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

## 7. The password is never in a file

`.env` holds the server, the user, the list and the settings directory. The
app password lives in Bitwarden and, for the hours a `just login` grants, in
the kernel keyring through `secret-session`; the binary asks it at start
(`config.rs`). `DAVBOARD_PASS` in the environment overrides that for the demo
and the tests, which run against a server without accounts, and the gate
refuses the variable in `.env` (`scripts/project_checks.py`).

## 8. The Python package is the test server

`src/davboard/` starts Radicale in-process on a loopback port over a temporary
directory — for `just demo`, for the Rust integration tests, which run it as a
child (`python -m davboard serve`), and for the end-to-end test of the built
binary. It is a development dependency and no part of the app.

**Why Radicale and not a mock:** conditional writes, ETags and discovery are
what the board depends on, and only a real server answers them the way a
server does.
