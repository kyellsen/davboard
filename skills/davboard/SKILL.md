---
name: davboard
description: >-
  Read and change the kanban board on Kyell's CalDAV task list through the
  `davboard` command: list the cards of a column, add a task, move it to
  another column, edit title, note, due date and tags, complete, reopen or
  delete it, and change the columns. Use when Kyell asks what is on the
  board or in a column, where a job stands, wants a task, an enquiry, a
  quotation or an appointment added, moved, finished or changed, or asks
  about the task list in the Nextcloud. Trigger on: davboard, board, Board,
  kanban, Kanban, task list, Aufgabenliste, Aufgabe, Aufgaben, To-do, Todo,
  Karte, Spalte, Spalten, ANFRAGE, ANGEBOT, TERMIN, RECHNUNG, Anfrage
  anlegen, Angebot offen, in welche Spalte, verschieben, erledigt, erledigen,
  abhaken, fällig, was steht an, was ist offen, Nextcloud Tasks, Nextcloud
  Aufgaben, CalDAV, VTODO.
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
| `list` | signed in, no list chosen | `davboard lists`, ask Kyell which one, `davboard use <name>` |
| `login` | nobody is signed in | ask Kyell to start `davboard` and sign in there — the sign-in opens his browser, an agent cannot do it |
| `keyring` | the keyring does not answer | say so and stop: it needs Kyell's unlocked desktop session; over ssh there is none |

## Read

```bash
davboard cards                    # every open card, with its column
davboard cards --column ANGEBOT   # one column (the name's case does not matter)
davboard cards --no-column        # what stands in no column
davboard cards --all              # completed cards too
davboard columns                  # the columns in order, and tags that could become one
```

A card: `uid` (its id for every other command), `title`, `note`, `due`
(`YYYY-MM-DD` or `YYYY-MM-DDTHH:MM:SSZ`, or null), `completed`, `tags`,
`column` (null: no column), `keyword`, `modified` (the last change, UTC),
`etag`. Cards come in the list's manual order, completed ones after the open
ones.

`davboard lists` shows the account's task lists (`href`, `name`, `color`,
`chosen`). Every list has its own columns; `davboard use <name>` switches
which one the commands work on — and the board, at its next start. Do not
switch it without being asked: it is Kyell's board too.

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
```

Each answers with the card, or the columns, as it is afterwards. Take the
`uid` from `davboard cards`; never guess one.

Pass `--if-etag <etag>` to `edit`, `move`, `complete`, `reopen` or `delete`
when the change rests on what you read a while ago: it is refused (exit 5)
if the card changed since. Read again and decide again; nothing is merged.

## Delete — ask first

```bash
davboard delete <uid>
```

This deletes the task on the server, for every device, and there is no
trash. **Always ask Kyell before deleting**, naming the card's title. To get
a finished job off the board, `complete` it instead — that is what he
usually means.

Removing or renaming a column changes every card in it; say what will
happen and ask before that too.

## How a card finds its column

A column is a tag, and always one word of letters (ANGEBOT, Termin).

1. A title that **starts with a word in capitals** names its stage itself:
   `ANGEBOT Müller Weide` stands in ANGEBOT.
2. Otherwise the card's **tag** decides.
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

## When it fails

| Exit | `error` | Do |
|---|---|---|
| 1 | `server` | the server or the network; the message says which. Try once more, then report |
| 2 | — | a usage error; `davboard <command> --help` |
| 3 | `setup` | nobody signed in or no list: see "Before the first command" |
| 4 | `keyring` | the keyring is unreachable: report, do not work around it |
| 5 | `conflict` | changed elsewhere: read again |
| 6 | `not_found` | no such card or column; the message lists the columns |
| 7 | `invalid` | a rule refused it (a column of two words, an empty title); the message says which |

Never look for the password, in the keyring or anywhere else, and never
call the CalDAV server yourself: every write must go through the command,
which changes only the properties the board owns and refuses to overwrite a
change made on another device.
