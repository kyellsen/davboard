# davboard — Roadmap

> **Status:** v0.1.0 — a first usable board, proven against Radicale, not yet
> run against the Nextcloud.

## Milestones

| Version | Milestone | Status |
| --- | --- | --- |
| **v0.1.0** | **First usable board** — one list, columns from tags and titles, create, edit, complete, delete, drag and keyboard, conditional writes | Done, against the test server |
| **v0.1.x** | **Verified on the real list** — the checks below, each needing the login | Open |

## Not verified yet — needs the Nextcloud login

Everything in v0.1.0 was driven against Radicale. These are open until someone
runs them on the real account:

- **Connection:** TLS, the app password, and `just lists` finding the task
  lists from `https://<host>/remote.php/dav`.
- **Nextcloud's validation of a write:** sabre/dav checks more than Radicale
  does. Edit, move and complete one task each and read it back.
- **Apple Reminders on the same account:** does it keep `CATEGORIES` when it
  edits a task, and does it honour an `X-APPLE-SORT-ORDER` the board wrote?
  (ARCHITECTURE.md §6.) If it drops tags, the title keyword is the stage that
  survives — which is what rule 1 is for.
- **Thunderbird:** the same two questions.
- **A drag with a real mouse.** The board was driven by keyboard and by
  scripted pointer events; no person has dragged a card yet.

## Not in v0.1 — TO-BE, nothing below is built

- **A card linked to a contact** in the CardDAV address book.
- **A calendar event made from a card**, for an appointment.
- **More than one list**, side by side or switchable.
- **Offline use.** The board needs the server for every load and every write.
- **A browser test of the page.** Drag and keyboard are covered by hand only
  (LOGBOOK.md, 2026-12-05); the API beneath them is tested.

Comparing tasks with Lexware quotations and invoices is not on this list: it
belongs in `baumpflege`.

## See also

- **[VISION.md](VISION.md)** — why the project exists
- **[README.md](README.md)** — project overview
