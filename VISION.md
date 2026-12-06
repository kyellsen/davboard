# davboard — Vision

**A local kanban board that is a view and editor on one CalDAV task list**

## Why

The tree-care business's open work — enquiries, quotations, appointments —
lives as tasks in the Nextcloud, because that is what the phone shows on site.
A flat task list does not show where each job stands. A board does, but every
board that brings its own database becomes a second place to keep up to date.

davboard is the board without the second place: it shows the list that
already exists, and every move on it is a change to that list.

## Who it is for

People who keep their work in a task list and are no developers: the board
starts from the application menu, signs in on the server's own page, and
says in plain words what went wrong and what to do. And agents: everything
the board can do is a command that answers in JSON.

## The prime directive

**The task list belongs to its tasks' other clients too.** davboard never
damages what it did not make: it changes only the properties it owns, refuses
a write that would overwrite someone else's, and can be removed at any time
without anything being lost — the columns are ordinary tags, the stages
ordinary words in titles.

It holds for what stands beside the list as well. The address book is only
read. An appointment the board made is the calendar's from then on: the
board shows it and can delete it, and never changes it.

Every design decision is subordinate to this.

## What it will not become

- **No store of its own.** No offline copy to work on, no history. The
  page keeps a picture of its last load to start fast, and takes no input
  until the server has answered (ARCHITECTURE.md §1).
- **No project management.** No assignees, estimates, swimlanes or reports.
- **No mail client, no address book, no calendar.** The board links to a
  mail, a contact and an appointment and hands the click to the programs
  that are made for them.
- **Nothing for one vendor's service or one trade.** What the board works
  on is what every CalDAV and CardDAV account has. An integration with a
  bookkeeping, a shop or a CRM is a program of its own, built on the
  command's JSON.
- **No bookkeeping.** What compares tasks with invoices or quotations belongs
  to the bookkeeping's own tooling.

## See also

- **[README.md](README.md)** — what it does and how to start it
- **[ARCHITECTURE.md](ARCHITECTURE.md)** — why it is built this way
- **[ROADMAP.md](ROADMAP.md)** — what comes next
