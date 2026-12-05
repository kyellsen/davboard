# davboard

> A local kanban board that is a view and editor on one CalDAV task list

The tasks stay where they are — in a task list on a CalDAV server, the same
one the phone and Thunderbird show. davboard draws that list as columns and
writes every change straight back to the server. It keeps no copy and no
database; the only thing it stores is which tags are columns, and in which
order.

**Author:** Kyell Jensen

## Try it

```bash
just setup    # venv, web dependencies, the frontend, git hooks
just demo     # the board on a throwaway CalDAV server with sample tasks
```

`just demo` needs no account and no login: it starts a CalDAV server on a
loopback port, fills it with a tree-care business's week, and opens the board
on it. Nothing it shows is kept.

## Point it at your task list

Once per account:

1. **Make an app password** in the Nextcloud (Settings → Security → Devices &
   sessions), named `davboard`, and save it in Bitwarden as an entry of its
   own: **Nextcloud app password – davboard**. Its note says where it is
   revoked — that same Nextcloud page.
2. **Copy `.env.example` to `.env`** and fill in `DAVBOARD_URL`
   (`https://<host>/remote.php/dav`) and `DAVBOARD_USER`. `.env` never holds
   the password; the gate refuses one there.
3. **`just login`** asks for the app password at the terminal and keeps it in
   RAM for twelve hours (`just login 168` for a week, `just logout` to forget
   it now). Nothing is written to disk.
4. **`just lists`** prints the account's task lists. Put the path of the one
   the board is to show into `.env` as `DAVBOARD_LIST`.
5. **Set `DAVBOARD_SETTINGS_DIR`** in `.env` to a folder under `~/data/`, so
   both laptops share the columns. The board writes one file there,
   `davboard.json`.

From then on `just run` starts the board and opens it in the browser; after a
reboot or once the login has run out, `just login` comes first. The command
`davboard` does the same from any directory once `linux_aurora_dx` has put it
on the PATH.

The board talks to the server only when it loads and when you change
something. Press `r` to see what another device changed. If a task changed
elsewhere since the board loaded it, your change is refused, the board reloads
and says so — nothing is overwritten.

## How a task finds its column

A column is a tag, and always one word of letters — ANGEBOT, Termin. Create
columns in the board — the tags already in use are offered — and rename,
reorder or remove them there.

- A title that **starts with a word in capitals** names its stage itself:
  `ANGEBOT Müller Weide` stands in the column ANGEBOT, and the board adds the
  tag to match. This is the way to move a task from the phone: retype the
  first word.
- Otherwise the task's **tag** decides.
- Otherwise it stands in **No column**.

**Dragging a card into a column** puts the column's word in front of its
title and sets the tag: `Müller Weide` dragged into ANGEBOT becomes
`ANGEBOT Müller Weide`, and dragged on into TERMIN, `TERMIN Müller Weide`. A
card created in a column gets the word the same way. **Dragged into No
column**, the card loses word and tag. Moving a card up or down within its
column changes nothing but its place.

Any first word of two or more capital letters counts — `PV Anlage prüfen`
reads as stage `PV`. With no column of that name the card stands in
**No column** and gets the tag `PV`. Dragged into ANGEBOT it becomes
`ANGEBOT PV Anlage prüfen`: a word in capitals that names no column is never
taken away.

## Keyboard

| Key | Does |
|---|---|
| `←` `→` `↑` `↓` or `h` `j` `k` `l` | move between cards and columns |
| `Shift` + arrows | move the card up, down, or into the next column |
| `Space`, `↑` `↓`, `Space` | lift the card, move it within its column, drop it (`Esc` cancels) |
| `Alt` + `←` `→` | move the column |
| `n` | new card in this column |
| `Enter` or `e` | edit the card (`Ctrl`+`Enter` saves) |
| `c` | complete or reopen the card |
| `Delete` | delete the card, on the server |
| `/` or `f` | filter (`Esc` clears) |
| `d` | show or hide completed cards |
| `r` | reload from the server |
| `t` | light or dark; without a pick the board follows the system |
| `Shift` + `n` | new column |
| `F2` | rename the column |
| `?` | this list, in the board |

## Structure

- `crates/davboard/` — the app: CalDAV, the stage rules, the local web server
- `web/` — the board's page, built into the binary
- `src/davboard/` — the throwaway CalDAV server behind `just demo` and the tests
- `tests/` — the Python tiers; the Rust tests are beside their code
- `local.just` — the app's recipes
- [ARCHITECTURE.md](ARCHITECTURE.md) — why it is built this way
- [ROADMAP.md](ROADMAP.md) — what is not built, and what is not yet verified

## Quality checks

```bash
just fix      # format and autofix lint issues
just check    # the static gate: Python, Rust, web
just test     # unit + integration, Radicale included
just ci       # the gate and every tier, the end-to-end run included
```
