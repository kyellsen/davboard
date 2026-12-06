# AGENTS.md

What applies in this repository. Tools and versions are pinned in the files
that define them — `pyproject.toml`, `.python-version`, `justfile`,
`scripts/check.py` — and are not restated here. Run `just check`, the static
gate, before every commit.

👤 **Human?** Read **[README.md](README.md)** for overview and quick start.

**Commit default:** execute — atomic commits on a branch of your own, in a
worktree of your own (`git worktree add`); the checkout is shared. `main`
moves only by a pull request whose CI is green, fast-forwarded to its head.

## 1. What this project is

A local kanban board that is a view and editor on one CalDAV task list: one
Rust binary that serves a page on `127.0.0.1`, answers the same operations as
JSON commands, and reads and writes the list on the server. Why it is built
this way is in [ARCHITECTURE.md](ARCHITECTURE.md); read it before changing how
a task is written, how a route is guarded or where the password is kept.

## 2. Stack

Three stacks, one gate. Tools and versions are in `Cargo.toml`,
`crates/davboard/Cargo.toml`, `rust-toolchain.toml`, `web/package.json`,
`.node-version` and `pyproject.toml`.

| Part | Where | Is |
|---|---|---|
| The app | `crates/davboard/` | Rust: CalDAV and stage rules (core), sign-in and keyring, the local server and the command line |
| The page | `web/` | Svelte and TypeScript, built into `web/dist/`, embedded in the binary |
| The test server | `src/davboard/` | Python: Radicale for the demo and the tests — no part of the app |

Environment prefix: `DAVBOARD_`, read in `crates/davboard/src/config.rs` and
nowhere else. Nothing in it is needed to use the board.

## 2a. Rules of this repository

- **A write changes only the properties the board owns** (ARCHITECTURE.md §3);
  a new owned property is added to that list, to `task.rs` and to the foreign-
  line test in `crates/davboard/tests/caldav.rs` in one commit.
  **Why:** the list is edited by other clients, and a line the board rewrites
  without being asked is data lost for them — silently.
- **Calendar data is edited as lines, never parsed into a model and written
  back.** No iCalendar crate on the write path.
  **Why:** both that were tried rewrote lines they were not asked to touch
  (ARCHITECTURE.md §3, measured).
- **A task is changed only through `Board::changeable`**, which refuses a
  calendar object of several VTODOs and a list the account may only read; a
  repeating task is never completed (ARCHITECTURE.md §11, §12). **Why:** a
  write path that skips it rewrites one date of a series, or ends the
  series, and no client says so.
- **Every write carries the ETag the page saw.** No write without `If-Match`,
  no retry after a conflict.
  **Why:** a retry is an overwrite of what another device just did.
- **The address book is only read; an appointment is made, read and
  deleted, never changed** (ARCHITECTURE.md §9, §10).
  **Why:** both belong to other clients, and what the board never writes it
  cannot damage.
- **Nothing for one vendor's service or one trade goes in here** — no
  bookkeeping, shop or CRM integration. That is a program of its own on the
  command's JSON.
  **Why:** the board is for anyone with a CalDAV account (VISION.md).
- **Every route stays behind the Host guard, every `/api` route behind Origin
  and token** (`server.rs`); a new route is added inside the guarded router.
  **Why:** any website can send requests to `127.0.0.1`.
- **The app password is in the system keyring and nowhere else**
  (ARCHITECTURE.md §7): never in `account.json`, `.env` or a log, never
  printed by a command, and no file as a fallback where the keyring is
  missing. The gate refuses `DAVBOARD_PASS` in `.env`.
  **Why:** a secret in a file an agent can read is a secret the agent knows.
- **What the page can do, the command line can do**, through the same `Board`
  and `setup` functions; a rule lives in the core, never in `server.rs`,
  `cli.rs` or the page. A new operation gets its command, its line in
  `skills/davboard/SKILL.md` and a case in `tests/system/test_cli.py`.
  **Why:** agents work on the list through the command alone, and a rule in
  one shell is a rule the other breaks.
- **A board started to try something gets a port of its own**
  (`DAVBOARD_PORT`) **and is stopped when the trial is over.** **Why:** a
  start of another build replaces the board that holds the port, so a trial
  build started on the default port ends the user's running board and takes
  its place — the page they work in is gone, and the menu then shows the
  trial.
- **Test and demo data is invented**: names, places and notes made up, phone
  numbers from the range reserved for fiction (030 23125 000–999). Nothing is
  copied or adapted from a real list.
  **Why:** two test strings typed from real notes carried a phone number and
  a street into a commit (LOGBOOK.md, 2026-12-06).
- **A colour, radius, blur, shadow or duration is a token** in
  `web/src/tokens.css`; a text the page shows is a key in
  `web/src/lib/messages.ts`, in both languages.
  **Why:** one place to change the look, and a text outside the file is one
  the other language never gets.
- **A change to the page is driven in a browser before it is called done**:
  `just demo`, then mouse and keyboard — the gestures of
  `tests/system/test_page.py` excepted, which `just test-system` drives.
  **Why:** nothing else on the page has a test (LOGBOOK.md, 2026-12-05).
- **A change a user of the board or the command notices gets its line in
  `CHANGELOG.md`**, under the version in `crates/davboard/Cargo.toml`, in the
  same commit.
  **Why:** the commit log says what each commit did; someone asking what
  changed between two versions has only that file.

## 2b. Deviations from the template

- **Tests that start Radicale are `integration`, not `system`.** The tier's
  rule is "never the network", and `docs/development/testing.md` §2 sends a
  test that needs a running service to `system`. Here the server is a child of
  the test itself: Radicale from the locked venv, on a loopback port, over a
  temporary directory.
  **Why:** the rule exists so `just test` cannot fail for a reason the commit
  did not cause, and nothing outside the checkout is involved. The round-trip
  guarantee, the stage rules and the ETag conflict are what this repository is
  for; they belong in the run before every push. **Ends when** a test needs
  anything the checkout does not bring — that one is `system`.
- **`src/davboard/` is test tooling, not the app.** The template's "main
  Python package" and its polars and `config.py` conventions have nothing to
  apply to here; the Python rules that remain are ruff's and ty's.
- **German in two places, each saying why in the file:** the titles in
  `src/davboard/samples.py` are the business's own stage words, and the German
  half of `web/src/lib/messages.ts` is the board's second language — it is
  made for people who are no developers and speaks the browser's.

## 3. Verbs

The same in every repository built from this template; `just --list` has more.

| Verb | Does |
|---|---|
| `just setup` | build the venv, wire the git hooks |
| `just check` | the static gate, stacks at once; a stage whose inputs are unchanged since it passed is skipped (`--full` runs all) |
| `just fix` | format and apply the safe lint fixes |
| `just test` | unit + integration (`test-unit`, `test-int`, `test-system` one tier each); `just test <path>...` only the Python tests under the paths |
| `just test-keyring` | the keyring for real, in one made for the run (`keyring-sandbox`, or a gnome-keyring on a private bus); the integration tier runs it, and the test refuses the session's own keyring |
| `just ci` | `check`, then every test tier — a manual CI run; a push runs `ci-push`, the tiers `[tool.tiers]` names |
| `just update-template` | the next template release, base layer and overlays |

The template owns `justfile`, `scripts/*.py` and `scripts/git-hooks/`, and an
update overwrites them: this project's own recipes go into `local.just` — its
own steps inside a verb into the hooks there (`setup-local`, `fix-local`,
`test-<tier>-local`, `nuke-local`, named in `justfile`) —, its own gate stages
into `scripts/project_checks.py`, its CI runner setup into `scripts/ci-setup.sh`.

`just update-template` runs on the maintainer's machine only: the template is
a private repository at the path `.copier-answers.yml` records. A contributor
changes the project's own places above and leaves the template's files alone.
**Why:** an edit to a template-owned file is gone with the next update.

## 4. Conventions

- **English** for code, comments, docs, configs and commit messages, and Google
  style for docstrings. Another language only where this file names it, each
  place with a comment saying why.
- **Commits** follow Conventional Commits as `@commitlint/config-conventional`
  checks them; the `commit-msg` hook enforces it.
- **Tests:** every test carries exactly one tier marker and lives in the
  matching directory under `tests/` — `unit` (no network, local I/O under 1 MB,
  under a second), `integration` (real files or checked-in data, never the
  network), `system` (the full pipeline, end to end).
- **Configuration** is read and validated at the entry point — `config.py`,
  `cli.py`, `__main__.py` — and passed down as arguments; ruff refuses
  `os.environ` anywhere else (TID251).

## 5. Project structure

| Path | Purpose |
|---|---|
| `crates/davboard/src/` | The app; each module opens with what it is for |
| `crates/davboard/tests/` | Rust integration tests: against Radicale (`support/`), through a proxy that counts writes, against a stand-in for the Nextcloud login, the built binary with a canary password, and (by hand) the real keyring |
| `web/src/` | The page: `App.svelte` (which view), `tokens.css`, and under `lib/` the views (`Board`, `Sidebar`, `Setup`), the texts, the icons and pure helpers with their vitest tests |
| `skills/davboard/` | The agent skill: when to use the command, and how |
| `packaging/` | What an installed davboard consists of beside the binary: menu entry, icon, the archive's `install.sh`, the Homebrew formula's template |
| `scripts/dist.sh`, `scripts/publish.sh` | The release archive of one target (`just dist`), and the GitHub release of a tag (`docs/development/release.md`) |
| `scripts/launch.sh` | Runs the app from the checkout, rebuilding when it moved on |
| `src/davboard/` | The throwaway CalDAV server and the demo's sample tasks |
| `tests/` | Python tiers: samples (unit), the test server (integration), the built binary end to end — its routes, its command line, and the everyday gestures on its page in a headless Chromium (system) |
| `local.just` | The app's recipes: `run`, `build`, `demo`, `web`, `dist` |
| `scripts/` | Template-owned, except the three above, `project_checks.py` and `ci-setup.sh` |
| `LOGBOOK.md` | Dated incidents — what went wrong, how it was diagnosed |
| `.env` | Optional: port and directories (gitignored, never a password) |

**App constraint:** the app writes no data of its own into this repository —
no `_workspace/`, no data directory. `account.json` and `davboard.json` go to
the user's configuration directory.

## See Also

- **[README.md](README.md)** — project overview, quick start
- **[ARCHITECTURE.md](ARCHITECTURE.md)** — why it is built this way
- **[docs/STRUCTURE.md](docs/STRUCTURE.md)** — where documentation belongs
