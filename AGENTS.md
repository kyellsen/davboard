# AGENTS.md

What applies in this repository. Tools and versions are pinned in the files
that define them — `pyproject.toml`, `.python-version`, `justfile`,
`scripts/check.py` — and are not restated here. Run `just check`, the static
gate, before every commit.

👤 **Human?** Read **[README.md](README.md)** for overview and quick start.

**Commit default:** propose — draft the message, the maintainer commits. Change
this line to `execute` once atomic commits should be carried out without review.

## 1. What this project is

A local kanban board that is a view and editor on one CalDAV task list: one
Rust binary that serves a page on `127.0.0.1` and reads and writes the list on
the server. Why it is built this way is in
[ARCHITECTURE.md](ARCHITECTURE.md); read it before changing how a task is
written or how a route is guarded.

## 2. Stack

Three stacks, one gate. Tools and versions are in `Cargo.toml`,
`crates/davboard/Cargo.toml`, `rust-toolchain.toml`, `web/package.json`,
`.node-version` and `pyproject.toml`.

| Part | Where | Is |
|---|---|---|
| The app | `crates/davboard/` | Rust: CalDAV, stage rules, the local server |
| The page | `web/` | Svelte and TypeScript, built into `web/dist/`, embedded in the binary |
| The test server | `src/davboard/` | Python: Radicale for the demo and the tests — no part of the app |

Environment prefix: `DAVBOARD_`. The binary reads it in
`crates/davboard/src/config.rs` and nowhere else.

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
- **Every write carries the ETag the page saw.** No write without `If-Match`,
  no retry after a conflict.
  **Why:** a retry is an overwrite of what another device just did.
- **Every route stays behind the Host guard, every `/api` route behind Origin
  and token** (`server.rs`); a new route is added inside the guarded router.
  **Why:** any website can send requests to `127.0.0.1`.
- **The app password is never in a file.** `.env` holds server, user, list and
  paths; the password comes from `just login` (`secret-session`). The gate
  refuses `DAVBOARD_PASS` in `.env`.
  **Why:** a secret in a file an agent can read is a secret the agent knows.
- **A change to the page is driven in a browser before it is called done**:
  `just demo`, then mouse and keyboard.
  **Why:** no test covers the page, and both drag bugs so far passed a green
  gate (LOGBOOK.md, 2026-12-05).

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
- **The titles in `src/davboard/samples.py` are German.** They are the
  business's own stage words; the file says so.

## 3. Verbs

The same in every repository built from this template; `just --list` has more.

| Verb | Does |
|---|---|
| `just setup` | build the venv, wire the git hooks |
| `just check` | the static gate, stacks at once; a stage whose inputs are unchanged since it passed is skipped (`--full` runs all) |
| `just fix` | format and apply the safe lint fixes |
| `just test` | unit + integration (`test-unit`, `test-int`, `test-system` one tier each); `just test <path>...` only the Python tests under the paths |
| `just ci` | `check`, then every test tier — a manual CI run; a push runs `ci-push`, the tiers `[tool.tiers]` names |
| `just update-template` | the next template release, base layer and overlays |

The template owns `justfile`, `scripts/*.py` and `scripts/git-hooks/`, and an
update overwrites them: this project's own recipes go into `local.just` — its
own steps inside a verb into the hooks there (`setup-local`, `fix-local`,
`test-<tier>-local`, `nuke-local`, named in `justfile`) —, its own gate stages
into `scripts/project_checks.py`, its CI runner setup into `scripts/ci-setup.sh`.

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
| `crates/davboard/tests/` | Rust integration tests against Radicale, and the Apple sample item |
| `web/src/` | The page: `App.svelte`, components and pure helpers with their vitest tests under `lib/` |
| `src/davboard/` | The throwaway CalDAV server and the demo's sample tasks |
| `tests/` | Python tiers: samples (unit), the test server (integration), the built binary end to end (system) |
| `local.just` | The app's recipes: `login`, `run`, `lists`, `demo`, `web` |
| `scripts/` | Template-owned, except `project_checks.py` and `ci-setup.sh` |
| `LOGBOOK.md` | Dated incidents — what went wrong, how it was diagnosed |
| `.env` | Server, user, list, settings directory (gitignored, never the password) |

**App constraint:** the app writes no data of its own into this repository —
no `_workspace/`, no data directory. Its one file, `davboard.json`, goes to
the settings directory `.env` names.

## See Also

- **[README.md](README.md)** — project overview, quick start
- **[ARCHITECTURE.md](ARCHITECTURE.md)** — why it is built this way
- **[docs/STRUCTURE.md](docs/STRUCTURE.md)** — where documentation belongs
