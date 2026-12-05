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
