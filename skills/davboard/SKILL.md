---
name: davboard
description: >-
  Read and change the kanban board on the user's CalDAV task list through the
  `davboard` command: list the cards of a column, add a task, move it to
  another column, edit title, note, due date and tags, complete, reopen or
  delete it, and change the columns. Use when the user asks what is on the
  board or in a column, where a job stands, wants a task, an enquiry, a
  quotation or an appointment added, moved, finished or changed, or asks
  about the task list in the Nextcloud. Trigger on: davboard, board, Board,
  kanban, Kanban, task list, Aufgabenliste, Aufgabe, Aufgaben, To-do, Todo,
  Karte, Spalte, Spalten, ANFRAGE, ANGEBOT, TERMIN, RECHNUNG, Anfrage
  anlegen, Angebot offen, in welche Spalte, verschieben, erledigt, erledigen,
  abhaken, fällig, was steht an, was ist offen, Nextcloud Tasks, Nextcloud
  Aufgaben, CalDAV, VTODO. Also links a card to a contact of the address
  book and makes an appointment for it in the calendar: Kontakt verknüpfen,
  Kunde zur Karte, Termin anlegen, Termin eintragen, terminieren.
---

# The board on the task list

`davboard` is a kanban board that is only a view and an editor: the tasks
stay in one task list on the CalDAV server, the one the phone shows too.
The same command that opens the board in the browser works on the list from
the shell, and that is the way in for an agent.

**The command is the whole interface.** It talks CalDAV itself. It needs no
browser, no running board and no mail client — do not go to Thunderbird, its
MCP server or the Nextcloud's web pages for this list.

Every command prints JSON on standard output. A failure prints
`{"error": <kind>, "message": <what to do>}` on standard error and exits
with a code per kind. The command never asks a question and never shows the
password: the access is in the system keyring, and stays there.

## Before the first command

```bash
davboard status
```

`stage` says where things stand:

| `stage` | Means | Do |
|---|---|---|
| `board` | signed in, a list is chosen | go on |
| `list` | signed in, no list chosen | `davboard lists`, ask the user which one, `davboard use <name>` |
| `login` | nobody is signed in | ask the user to start `davboard` and sign in there — the sign-in opens their browser, an agent cannot do it |
| `keyring` | the keyring does not answer | say so and stop: it needs the user's unlocked desktop session; over ssh there is none |

## Read

```bash
davboard cards                    # every open card, with its column
davboard cards --column ANGEBOT   # one column (the name's case does not matter)
davboard cards --no-column        # what stands in no column
davboard cards --all              # completed cards too
davboard columns                  # the columns in order, and tags or first words in capitals (three letters or more) that could become one
davboard stage-rule               # where this list reads a card's column from: title or tags
```

These, `lists`, `calendars`, `contacts` and `status` only read: they write
nothing to the server. Ask as often as you need.

A card: `uid` (its id for every other command), `title`, `note`, `due`
(`YYYY-MM-DD` or `YYYY-MM-DDTHH:MM:SSZ`, or null), `completed` (true for
a closed task: completed, or cancelled in another app), `cancelled` (true
where it was cancelled; `reopen` opens it like a completed one), `repeats`
(true for a repeating task, see "Repeating tasks"), `tags`,
`contacts` (`name`, `href`), `column` (null: no column), `keyword` (the
column's name in capitals that the title starts with, which the board shows
the title without; null where the first word names no column, and always
null under the `tags` rule),
`modified` (the last change, UTC), `etag`. Cards come in the list's manual
order, completed ones after the open ones.

Beside `cards`, the answer carries `people` — the linked contacts as the
address book has them now: `name`, `org`, `phones`, `emails`, `addresses`,
`urls` —, `events` — the appointments by the card's `uid`, the earliest
first —, `calendar`, `stage_rule` and `problems`: sentences about what could
not be read beside the tasks, or about tasks whose tags the server did not
let the board bring in line with their titles. Report a problem; the cards
are complete all the same.

`davboard lists` shows the account's task lists (`href`, `name`, `color`,
`chosen`, `read_only`). Every list has its own columns; `davboard use <name>`
switches which one the commands work on — and the board, at its next start.
Do not switch it without being asked: it is the user's board too.

`davboard lists color <name> '#rrggbb'` gives a list its colour on the
server, where every client that shows list colours reads it, and answers
with the list as it is afterwards; no list needs to be chosen for it. Only
when the user asks for it; a list with `"read_only": true` is refused
(exit 7, `read_only`).

A list with `"read_only": true` is shared with the account for reading:
`cards` works, and every command that changes a task is refused (exit 7,
`read_only`) before the server is asked. Say that the account may only read
the list; whoever shares it can change that, and `davboard lists` reads the
rights anew.

## Change

```bash
davboard add "Müller Weide" --column ANFRAGE --due 2027-02-03 --note "Ruft zurück" --tag Privat
davboard move <uid> --column ANGEBOT            # to the end of that column
davboard move <uid> --column ANGEBOT --before <other uid>
davboard move <uid> --no-column
davboard edit <uid> --title "…" --note "…" --due 2027-02-10 --add-tag Eilt --remove-tag Privat
davboard edit <uid> --due ""                    # no due date; --note "" removes the note
davboard complete <uid>
davboard reopen <uid>
davboard columns add RECHNUNG
davboard columns rename ANGEBOT OFFERTE
davboard columns set ANFRAGE ANGEBOT TERMIN     # all columns, in this order
davboard columns remove RECHNUNG                # its cards keep tag and title
davboard stage-rule set tags                    # or title; ask first, see below
```

Each answers with the card, or the columns, as it is afterwards. Take the
`uid` from `davboard cards`; never guess one.

Pass `--if-etag <etag>` to `edit`, `move`, `complete`, `reopen` or `delete`
when the change rests on what you read a while ago: it is refused (exit 5)
if the card changed since. Read again and decide again; nothing is merged.

## Repeating tasks

A card with `"repeats": true` is a repeating task; title, due date and tags
are those of the series.

- `complete` is refused (exit 7, `repeating`): completed here the whole
  series would end. Tell the user to complete it in their tasks app, which
  moves it to its next date. Do not work around it by other means.
- Where single dates of it were changed in another app, `edit`, `move` and
  `complete` are all refused (exit 7, `changed_dates`): the board changes
  nothing of such a task. Say so; it is changed in the tasks app.
- `delete` deletes every repetition. Say that when you ask.

## Contacts and appointments

```bash
davboard contacts thomsen                         # search the address books: name, organisation, mail, number
davboard edit <uid> --add-contact <href>         # link the card to that contact
davboard edit <uid> --remove-contact <href or name>
davboard calendars                               # the calendars an appointment can be made in
davboard calendars use Termine                   # this list's appointments go here; `calendars clear` chooses none
davboard schedule <uid> --start 2027-02-03T08:00:00Z --end 2027-02-03T10:30:00Z --location "Hofweg 2, Lindenau"
davboard schedule <uid> --start 2027-02-03       # a whole day; --end is its last day
davboard unschedule <event uid>                  # ask first
```

Take a contact's `href` from `davboard contacts`; never build one. A search
of several hits is a question to the user, not a guess. The address book is
only read: no command changes a contact, and none is to be changed for the
board's sake by other means.

An appointment is an event in the user's calendar. Times are UTC (`…Z`):
convert from the user's local time before you pass them, and say the local
time when you report. Without `--end` it lasts an hour, or the one day. If
no calendar is chosen (`calendar` is null, exit 7), show `davboard
calendars` and ask which one — it is chosen once per list. Only calendars
the account may write are shown; one chosen earlier that has become
read-only refuses an appointment (exit 7, `read_only`): ask for another.
The board never changes an appointment; to move one, `unschedule` it and
`schedule` it anew, or leave that to the calendar. **`unschedule` deletes
the event for every device: ask the user first**, naming its title and
start.

A note may hold links the board turns into buttons: a web address, a mail
address, `tel:…`, `geo:…`, and `mid:<Message-ID>` for one mail. Put the link
of the mail a task came from into its note that way.

## Delete — ask first

```bash
davboard delete <uid>
```

This deletes the task on the server, for every device, and there is no
trash. **Always ask the user before deleting**, naming the card's title. To get
a finished job off the board, `complete` it instead — that is what is
usually meant.

Removing or renaming a column changes every card in it; say what will
happen and ask before that too.

## How a card finds its column

A column is a tag, and always one word of letters (ANGEBOT, Termin). Each
list has a **stage rule**, `title` (the default) or `tags`; `stage_rule` in
the answer of `cards`, `columns` and `stage-rule` says which.

Under `title`:

1. A title that **starts with a column's name in capitals** names its stage
   itself: `ANGEBOT Müller Weide` stands in ANGEBOT.
2. Otherwise the card's **tag** decides — also behind a first word in
   capitals that names no column (`PV Anlage planen`): that is just a word.
3. Otherwise it stands in **no column**.

A move writes the stage into the card: `move --column ANGEBOT` puts
`ANGEBOT` in front of the title (replacing another column's word) and sets
the tag; `move --no-column` takes both away. So do not put the keyword into
a title yourself when adding — `add "Müller Weide" --column ANGEBOT` makes
`ANGEBOT Müller Weide`. A first word in capitals that names no column
(`PV Anlage prüfen`) is kept as it is.

Adding a column changes no card. A card can carry the tag of a second
column as a label; its title says which column it stands in, and the second
tag goes when the card is moved.

Under `tags`, the column is read from the tags alone — of the columns a card
is tagged with, the first in column order — and a title is never read for a
column and never rewritten: `ANGEBOT Müller Weide` is just a title there.
`add --column` and `move` set the tag and leave the title as given.

`davboard stage-rule set title|tags` switches a list and rewrites no card.
It is the user's choice about their titles: change it only when asked.

## When it fails

| Exit | `error` | Do |
|---|---|---|
| 1 | `server` | the server or the network; the message says which. Try once more, then report |
| 1 | `denied` | the server did not allow the change (403): the account may not write there. Report it; do not retry |
| 2 | — | a usage error; `davboard <command> --help` |
| 3 | `setup` | nobody signed in or no list: see "Before the first command" |
| 4 | `keyring` | the keyring is unreachable: report, do not work around it |
| 5 | `conflict` | changed elsewhere: read again |
| 6 | `not_found` | no such card or column; the message lists the columns |
| 7 | `invalid` | a rule refused it (a column of two words, an empty title); the message says which |
| 7 | `repeating`, `changed_dates` | a repeating task: see "Repeating tasks". Report the message; do not retry |
| 7 | `read_only` | the account may only read this list, or the chosen calendar: see "Read" and "Contacts and appointments". Report the message; do not retry |

Never look for the password, in the keyring or anywhere else, and never
call the CalDAV server yourself: every write must go through the command,
which changes only the properties the board owns and refuses to overwrite a
change made on another device.
