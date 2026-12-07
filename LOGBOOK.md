# LOGBOOK — davboard

What belongs here is decided by one question: does it need a date?
Then it is an incident and belongs here — a rule does not, and belongs in
[`AGENTS.md`](AGENTS.md) with its one-sentence why.

Every entry opens with its date and says what happened, how it was diagnosed,
and the command that proves the finding, so the next reader can check it
instead of believing it.

## 2026-12-05 — Two drag bugs no test could see

**A dragged card snapped back, or vanished.** The effect that rebuilds the
lanes from the server's view read `lanes` itself, through `positions(lanes)`,
so Svelte ran it again on every step of a drag and reset the lanes under the
drag library. Diagnosed in the browser console: `effect_update_depth_exceeded`
and `each_key_duplicate` during a drag. Fixed by building into a local first
(`rebuild`, today in `web/src/lib/Board.svelte`, with the comment that says why).

**A keyboard drag (Space, arrows, Space) moved the card on the page and saved
nothing.** `svelte-dnd-action` ends a keyboard drag with a `consider` event
carrying `DRAG_STOPPED`, not with a `finalize`: it finalizes every step on the
way. The handlers waited for a `finalize` that never comes, and the `dragging`
flag stayed set, so every shortcut was dead afterwards. Proof, in
`web/node_modules/svelte-dnd-action/dist/index.mjs`:

```bash
grep -n "TRIGGERS.DRAG_STOPPED" -B3 -A3 web/node_modules/svelte-dnd-action/dist/index.mjs
```

Both were found by driving the page by hand. `just check` and `just test` were
green throughout: the API beneath the page is tested, the page is not
(ROADMAP.md, "A browser test of the page").

## 2026-12-06 — A card dropped on an empty column stayed where it was

Kyell made a column, dragged two cards onto it, and they were gone from it:
both stood in their old column again, at a new place, with only their order
written. The drag library drops a card on a lane's stack of cards and
nowhere else; let go anywhere beside a stack, the card ends in the last stack
it crossed. Since v0.3.0 an empty lane's stack is 26 pixels high with the add
line below it, so a drop on an empty lane almost always missed. Diagnosed
from the list itself — `davboard cards --all` showed both cards in the old
column with a fresh `modified` — and reproduced in the demo with scripted
mouse events let go over the add line: the placeholder stayed in the origin
lane. Fixed in `web/src/lib/Board.svelte` (`dropOnLane`): a card let go
outside every stack goes to the end of the lane under the pointer. The
trigger it hangs on:

```bash
grep -n "DROPPED_OUTSIDE_OF_ANY" web/node_modules/svelte-dnd-action/dist/index.mjs
```

No test holds this: the page has no browser tier (ROADMAP.md).

## 2026-12-06 — A new column took its tag from cards in other columns

Found by the test audit with a probe, before it happened on the real list:
with the column ANGEBOT and a task `ANGEBOT Müller` tagged `Privat, ANGEBOT`,
creating a column "Privat" rewrote the task's tags to `ANGEBOT`. Rule 1
dropped "every other column's tag" on every load, and "Privat" had just
become one; removing the column again did not bring the tag back. The board
offers the tags in use as new columns, so this was the suggested path.

Rule 1 now replaces column tags only where the tags do not name the title's
stage yet (ARCHITECTURE.md §5). The proof is the test that counts the writes
of a column change:

```bash
cargo test -p davboard --test caldav tag_in_use
```

## 2026-12-06 — A switch of the list waited for the whole overview

Kyell asked whether the board needed a cache: switching lists was slow.
Timed with the command line against his Nextcloud, at home: `davboard lists`
took 2.7 s, `davboard cards` 0.3 s. The list itself was never the wait. The
overview asked every calendar in turn what it can hold — a request per
calendar, about eighteen for fourteen task lists — and every switch ran the
whole overview again to check that the chosen list is one of the account's,
on a connection made for that one call.

Now the listing asks for what a calendar holds in the same request, a switch
asks about the chosen list alone, and one run keeps its connections. `lists`
takes 0.45 s and answers byte for byte what it answered before. No cache was
added (ARCHITECTURE.md §1). The proof counts requests and connections at a
proxy:

```bash
cargo test -p davboard --test caldav -- overview choosing one_run
```

## 2026-12-06 — The menu entry opened nothing while a board was running

Kyell clicked davboard in the application menu twice; each time the app
seemed to open and was gone. An agent's test instance, started hours before
and never stopped, held port 4777. The second start failed on the port and
said so on standard error, which a menu start sends to the journal:

```bash
journalctl --user --since today | grep "cannot listen on 127.0.0.1"
```

A second start now asks the port whether a board answers there, and opens it
in the browser instead of failing; only another program on the port is an
error. The launcher passes the binary's last line on as a notification when
the board cannot start and there is no terminal. The proof runs the binary
twice on one port, with a browser that only writes down what it was asked:

```bash
cargo test -p davboard --test start
```

## 2026-12-06 — Completing a repeating task ended it, and an edit could hit one changed date

Found by reading `ical.rs` before the first release, not on the real list:
the editor worked on the first VTODO of a calendar object, and
`RECURRENCE-ID` appeared nowhere in the code. A repeating task whose single
dates were changed is several VTODOs in one object, so the card showed the
title of whichever stood first, and an edit rewrote that one date. And
completing any task with an `RRULE` wrote `STATUS:COMPLETED` on the series,
which ends it for clients that complete one date by moving the task on.

Both were reproduced against Radicale before anything was changed: an object
with the changed date in front showed as "Hecke schneiden (verschoben)"
instead of its series, and a weekly task answered `completed: true` with the
status stored on the server. The board now reads the series, refuses to
complete a repeating task, and writes nothing to one with changed dates
(ARCHITECTURE.md §11). The proof:

```bash
cargo test -p davboard --test caldav repeating
cargo test -p davboard --lib several_vtodos
```

## 2026-12-06 — A list shared for reading did not load, and a silent server held the board

Found by the test audit before the first release, not on the real list, and
reproduced against the code before anything was changed:

- A board on a collection Radicale lets the account read and not write,
  holding one task whose tags trail its title: `load` failed with `writing
  the task: http request returned 403 Forbidden`. Bringing tags in line on
  load swallowed a conflict and nothing else, so one refused write made the
  whole list unreadable. A change there failed with the same sentence, under
  "the server did not play along".
- A stand-in that accepts the connection and never answers: `Dav::list` was
  still waiting when the test gave up after three seconds. No CalDAV request
  had a timeout; only the sign-in did.

The board now asks what the account may do on a list and writes nothing
where it may only read (ARCHITECTURE.md §12), a refused mirroring write
leaves the load standing and is said once (§5), a 403 is said as one, and
every request gives up after twenty seconds (§1). The proof:

```bash
cargo test -p davboard --test caldav only_read
cargo test -p davboard --test caldav mirroring_write
cargo test -p davboard --test caldav forbids
cargo test -p davboard --test caldav never_answers
```

## 2026-12-06 — Any word in capitals was taken for a stage and written into the tags

Found twice: by the test audit, and on Kyell's real list, where a test card
titled `ZZ davboard …` came back tagged `ZZ`. Under the `title` rule every
first word of two or more capital letters was a stage keyword. A load wrote
it into the tags, took every other column's tag out, and the card stood in
"No column" even where a tag named a column: `PV Anlage planen` tagged
`ANGEBOT` lost `ANGEBOT` and got `PV`. That is a write nobody asked for, on
every list of the account that is opened, and an abbreviation is the common
case, not the rare one.

A first word in capitals is now a keyword only when it names one of the
list's columns (ARCHITECTURE.md §5). Otherwise the tags decide and nothing
is written; the word is offered as a column, computed when the view is
read, so a stage typed on the phone still becomes a column without a write.
Tags the old rule wrote stay. The proof:

```bash
cargo test -p davboard --lib capitals
cargo test -p davboard --test caldav stage_rules
```

## 2026-12-06 — A card new in a column could not be dragged at the first attempt

Found while the browser tests were written, not on the real list: a card
just created on the add line, one another device made and `r` showed, and
every card the cleared filter brought back had no `role="listitem"`, no tab
stop and no listener a drag starts on; the first mouse drag did nothing.
`svelte-dnd-action` wires the children of its zone when its options change,
and Svelte 5 runs an action's update in a render effect that comes before
the `{#each}` inside the zone has inserted the new element. A new column
was the same, and so was a switch of the list: the cards of "No column"
had no tab stop, so the keyboard could not focus them. Reproduced with a
scripted Chromium against the demo's data, each case before and after.

The zone now hands every change of its options to the library a second
time once the DOM has caught up (`zone` in `web/src/lib/Board.svelte`).
The proof:

```bash
just test-system tests/system/test_page.py
```

## 2026-12-06 — Two test strings were typed from real notes

Before the first publication, every commit GitHub had or was about to get
was compared with the maintainer's real list: each word of six letters or
more and the last six digits of each number in the titles and notes of its
cards, searched in every blob of every commit. Two hits were real, both in
the commit that added contacts and links: a phone number in `vcard.rs` and
`links.test.ts`, and a street with its house number in `links.test.ts`. The
commit had not reached `main` on GitHub. It was rewritten with a number from
the range reserved for fiction and an invented street, and the branches on
top of it replayed; the surnames of older demo tasks are common ones and
stand in no real card's job.

What is left: the pull request the first version was pushed in (#2) still
names it, so GitHub serves that commit by its hash. The public repository
was therefore made new from `main` on 2026-12-07, without the old pull
requests, after the same comparison ran once more over everything `main`
reaches and found column names and common words only. The tests hold
fiction numbers now:

```bash
git grep -n "030 23125" main -- crates/davboard/src/vcard.rs web/src/lib/links.test.ts
```
