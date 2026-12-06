# Documentation Structure

> **Status:** Normative (Mandatory) · **Scope:** All Contributors & AI Agents

One owner per topic, links instead of copies: `README.md` is for humans,
**[AGENTS.md](../AGENTS.md)** for agents, `LOGBOOK.md` for dated incidents, and
`docs/` for everything a reader looks up.

This file says only where documentation goes **in this repository**.

## 0. Root documents

| File | Purpose |
|---|---|
| `ARCHITECTURE.md` | Why the app is built this way: the decisions and the measurements behind them. What the code does stays in each module's opening comment |
| `VISION.md`, `ROADMAP.md` | Why the project exists; what is not built and not yet verified |
| `CHANGELOG.md` | What changed for a user of the board or the command, version by version. What is open stays in `ROADMAP.md` |
| `SECURITY.md` | What counts as a vulnerability and where to report one. The promises themselves stay in `ARCHITECTURE.md` §2 and §7 |
| `LICENSE` | The licence text; `deny.toml` names the licences a dependency of the binary may carry |
| `docs/images/board.png` | The README's picture: the board of `just demo` in a 1600×900 window, English, light. Taken again when the board looks different |

## 1. Developer guidelines (`docs/development/`)

| File | Purpose |
|---|---|
| `commit.md` | Project-specific commit scopes, if any. The commit standard itself is in `AGENTS.md`, "Conventions" |
| `release.md` | How a version becomes a release: what to change, the tag, what the workflow publishes. What the archive is made of stays in `scripts/dist.sh` |

Development docs describe *process* — how to commit, how to test, how to
release. They never paraphrase source code, and never duplicate what
`pyproject.toml` or the `justfile` already states.

## 2. Overlay documentation (`docs/<overlay>/`)

If an overlay template is applied (expert report, thesis), it owns exactly one
directory under `docs/` — for example `docs/gutachten/` or `docs/thesis/` —
holding its binding domain rules and its own `AGENTS.md`.

Those files are **maintained upstream** in the overlay repository and pulled in
via `copier update`; edit them there, not here. Nothing outside that directory
duplicates their content.

The nested `AGENTS.md` may only narrow the root `AGENTS.md`; the root file
lists it, and it opens with its scope.

## 3. Scripts (`scripts/`)

Lifecycle and build scripts called from `justfile` recipes. Each script carries a
docstring saying what it does and which `just` command calls it.

## 4. Agent tooling

| Path | Purpose |
|---|---|
| `AGENTS.md` | Entry point for every agent — what applies in this repository; the gate's "Agent Files" stage keeps it readable whole |
| `.agent/workflows/*.md` | Workflow definitions for autonomous agents |
| `skills/davboard/SKILL.md` | The skill an agent loads to use the `davboard` command; `plugin.json` at the root names it for harnesses that link the repository. It owns the command's usage for agents — the README links to it |

## 5. Generated and scrap material

Temporary notes, drafts and one-off audits go to `.tmp/` —
both gitignored. They never enter the repository.

## 6. What the gate proves

`just check` runs a "Docs Integrity" stage that fails on structural drift: a
relative link in `docs/` or a root document that does not resolve, and, once
`docs/adr/` exists, an ADR (`adr-<slug>.md`) without a `**Status:**` line in the
quoted header block under its title, one that `docs/index.md` does not list, an
`**Amends:**` edge its target does not answer, or code under `src/` that cites a
superseded ADR. Whether a document still says what the code does stays a
reader's job.
