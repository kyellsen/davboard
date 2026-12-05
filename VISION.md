# davboard — Vision

**A local kanban board that is a view and editor on one CalDAV task list**

## Why

The tree-care business's open work — enquiries, quotations, appointments —
lives as tasks in the Nextcloud, because that is what the phone shows on site.
A flat task list does not show where each job stands. A board does, but every
board that brings its own database becomes a second place to keep up to date.

davboard is the board without the second place: it shows the list that
already exists, and every move on it is a change to that list.

## The prime directive

**The task list belongs to its tasks' other clients too.** davboard never
damages what it did not make: it changes only the properties it owns, refuses
a write that would overwrite someone else's, and can be removed at any time
without anything being lost — the columns are ordinary tags, the stages
ordinary words in titles.

Every design decision is subordinate to this.

## What it will not become

- **No store of its own.** No cache, no offline copy, no history.
- **No project management.** No assignees, estimates, swimlanes or reports.
- **No bookkeeping.** What compares tasks with invoices or quotations belongs
  in `baumpflege`.

## See also

- **[README.md](README.md)** — what it does and how to start it
- **[ARCHITECTURE.md](ARCHITECTURE.md)** — why it is built this way
- **[ROADMAP.md](ROADMAP.md)** — what comes next
