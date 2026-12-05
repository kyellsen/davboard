<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { flip } from 'svelte/animate';
  import {
    dndzone,
    setKeyboardDragTrigger,
    SHADOW_ITEM_MARKER_PROPERTY_NAME,
    SOURCES,
    TRIGGERS,
    type DndEvent,
  } from 'svelte-dnd-action';
  import { ApiError, api, type Card, type Changes, type NewCard, type View } from './lib/api';
  import CardDialog from './lib/CardDialog.svelte';
  import CardView from './lib/CardView.svelte';
  import { buildLanes, positions, type Item, type Lane } from './lib/lanes';
  import { applyTheme, toggleTheme } from './lib/theme';

  // Space lifts and drops a card or a column; Enter stays free to open a card.
  setKeyboardDragTrigger('space');

  const FLIP = 150;

  let view = $state.raw<View | null>(null);
  let lanes = $state.raw<Lane[]>([]);
  let filter = $state('');
  let showDone = $state(false);
  let busy = $state(false);
  let toast = $state<{ text: string; kind: 'info' | 'error' } | null>(null);
  let editing = $state<{ card: Card | null; column: string | null } | null>(null);
  let help = $state(false);
  let theme = $state(applyTheme());
  let renaming = $state<string | null>(null);
  let newColumn = $state('');
  /** The lane and card the keyboard acts on. */
  let cursor = $state<{ lane: number; href: string | null }>({ lane: 0, href: null });

  let filterInput: HTMLInputElement;
  let columnInput = $state<HTMLInputElement>();
  let dragging = false;
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  /** Where each card stood when the lanes were last built from the server's view. */
  let baseline = new Map<string, string>();

  const knownTags = $derived([...new Set(view?.cards.flatMap((c) => c.tags) ?? [])].sort());
  const hidden = $derived(
    view ? view.cards.length - lanes.reduce((n, l) => n + l.cards.length, 0) : 0,
  );

  /** Builds the lanes from the server's view; a drag in the page is overwritten. */
  function rebuild() {
    if (!view) return;
    // Built in a local first: reading `lanes` here would make the effect below
    // run again on every step of a drag and undo it.
    const built = buildLanes(view, filter, showDone);
    lanes = built;
    baseline = positions(built);
  }

  $effect(rebuild);

  // Keep the cursor on something that is on the board, and the focus on the cursor.
  $effect(() => {
    const lane = lanes[Math.min(cursor.lane, lanes.length - 1)];
    if (!lane) return;
    const on = lanes.findIndex((l) => l.cards.some((c) => c.href === cursor.href));
    if (on >= 0) {
      if (on !== cursor.lane) cursor = { lane: on, href: cursor.href };
    } else {
      // The card left the board (deleted, completed, filtered): the lane's first one.
      const href = lane.cards[0]?.href ?? null;
      const index = lanes.indexOf(lane);
      if (href !== cursor.href || index !== cursor.lane) cursor = { lane: index, href };
    }
    void tick().then(() => focusCursor());
  });

  /** Puts the focus on the cursor's card or lane; `force` takes it from a button too. */
  function focusCursor(force = false) {
    const active = document.activeElement;
    const free = !active || active === document.body || active.closest('.board') !== null;
    if ((!free && !force) || editing || help || dragging || renaming !== null) return;
    if (!force && active?.closest('.lane-head button, input')) return;
    const target =
      cursor.href !== null
        ? document.querySelector<HTMLElement>(`[data-href="${CSS.escape(cursor.href)}"]`)
        : document.querySelector<HTMLElement>(`[data-lane="${cursor.lane}"]`);
    if (target && target !== active) target.focus();
  }

  function say(text: string, kind: 'info' | 'error' = 'info') {
    toast = { text, kind };
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = null), kind === 'error' ? 8000 : 3500);
  }

  /** Runs one API call; the board it answers with replaces the page's. */
  async function run(call: () => Promise<View>): Promise<boolean> {
    busy = true;
    try {
      view = await call();
      return true;
    } catch (error) {
      const known = error instanceof ApiError ? error : new ApiError('server', String(error));
      if (known.kind === 'conflict') {
        say('This changed elsewhere in the meantime — the board was reloaded.', 'error');
        try {
          view = await api.load();
        } catch {
          rebuild();
        }
      } else {
        say(known.message, 'error');
        rebuild();
      }
      return false;
    } finally {
      busy = false;
    }
  }

  const reload = () => run(api.load);

  onMount(() => void reload());

  // ── Cards ──────────────────────────────────────────────────────────────

  const cardAt = (href: string | null) => view?.cards.find((c) => c.href === href) ?? null;
  const current = () => cardAt(cursor.href);

  function setLaneCards(index: number, cards: Item[]) {
    lanes = lanes.map((lane, i) => (i === index ? { ...lane, cards } : lane));
  }

  /** Writes where the card `href` now stands in the lanes, unless it did not move. */
  function commitMove(href: string) {
    const index = lanes.findIndex((l) => l.cards.some((c) => c.href === href));
    const card = cardAt(href);
    const lane = lanes[index];
    if (!lane || !card) return rebuild();
    cursor = { lane: index, href };
    if (positions(lanes).get(href) === baseline.get(href)) return;
    const next = lane.cards[lane.cards.findIndex((c) => c.href === href) + 1];
    void run(() => api.move(card, lane.column, next?.href ?? null));
  }

  /**
   * The library ends a keyboard drag with a `consider` event, not a `finalize`:
   * it finalizes every step on the way and blurs the item at the end.
   */
  function keyboardDrop(info: DndEvent['info']): boolean {
    if (info.source !== SOURCES.KEYBOARD || info.trigger !== TRIGGERS.DRAG_STOPPED) return false;
    dragging = false;
    void tick().then(() => focusCursor(true));
    return true;
  }

  function cardsConsider(index: number, event: CustomEvent<DndEvent<Item>>) {
    const { info, items } = event.detail;
    if (info.trigger === TRIGGERS.DRAG_STARTED) dragging = true;
    setLaneCards(index, items);
    if (keyboardDrop(info)) commitMove(info.id);
  }

  function cardsFinalize(index: number, event: CustomEvent<DndEvent<Item>>) {
    const { trigger, source, id } = event.detail.info;
    setLaneCards(index, event.detail.items);
    if (source === SOURCES.KEYBOARD || trigger === TRIGGERS.DROPPED_INTO_ANOTHER) return;
    dragging = false;
    commitMove(id);
  }

  /** Moves the cursor's card one place up or down, or into the next lane. */
  function nudge(dx: number, dy: number) {
    const card = current();
    const from = lanes[cursor.lane];
    if (!card || !from) return;
    const row = from.cards.findIndex((c) => c.href === card.href);
    const item = from.cards[row];
    if (!item) return;
    if (dy !== 0) {
      const to = row + dy;
      if (to < 0 || to >= from.cards.length) return;
      const cards = from.cards.filter((c) => c.href !== card.href);
      cards.splice(to, 0, item);
      setLaneCards(cursor.lane, cards);
    } else {
      const target = cursor.lane + dx;
      const lane = lanes[target];
      if (!lane) return;
      const cards = [...lane.cards];
      cards.splice(Math.min(row, cards.length), 0, item);
      lanes = lanes.map((l, i) =>
        i === cursor.lane
          ? { ...l, cards: l.cards.filter((c) => c.href !== card.href) }
          : i === target
            ? { ...l, cards }
            : l,
      );
    }
    commitMove(card.href);
  }

  /** Moves the cursor to the next card or lane. */
  function go(dx: number, dy: number) {
    const lane = lanes[cursor.lane];
    if (!lane) return;
    const row = Math.max(
      0,
      lane.cards.findIndex((c) => c.href === cursor.href),
    );
    if (dy !== 0) {
      const next = lane.cards[row + dy];
      if (next) cursor = { lane: cursor.lane, href: next.href };
      return;
    }
    const target = cursor.lane + dx;
    const other = lanes[target];
    if (!other) return;
    const card = other.cards[Math.min(row, other.cards.length - 1)];
    cursor = { lane: target, href: card?.href ?? null };
  }

  async function toggle(card: Card) {
    const done = !card.completed;
    if (await run(() => api.edit(card, { completed: done }))) {
      say(done ? `Completed: ${card.title}` : `Reopened: ${card.title}`);
    }
  }

  async function remove(card: Card) {
    if (!confirm(`Delete “${card.title}”? It is deleted on the server, for every device.`)) return;
    editing = null;
    await run(() => api.remove(card));
  }

  async function create(card: NewCard) {
    editing = null;
    const before = new Set(view?.cards.map((c) => c.href));
    if (await run(() => api.create(card))) {
      const made = view?.cards.find((c) => !before.has(c.href));
      if (made) cursor = { lane: cursor.lane, href: made.href };
    }
  }

  async function edit(card: Card, changes: Changes) {
    editing = null;
    await run(() => api.edit(card, changes));
  }

  // ── Columns ────────────────────────────────────────────────────────────

  function columnsConsider(event: CustomEvent<DndEvent<Lane>>) {
    const { info, items } = event.detail;
    if (info.trigger === TRIGGERS.DRAG_STARTED) dragging = true;
    lanes = [lanes[0]!, ...items];
    if (keyboardDrop(info)) saveColumnOrder();
  }

  function columnsFinalize(event: CustomEvent<DndEvent<Lane>>) {
    lanes = [lanes[0]!, ...event.detail.items];
    if (event.detail.info.source === SOURCES.KEYBOARD) return;
    dragging = false;
    saveColumnOrder();
  }

  function saveColumnOrder() {
    const columns = lanes.slice(1).map((l) => l.column!);
    if (columns.join('\n') !== view?.columns.join('\n')) void run(() => api.setColumns(columns));
  }

  function shiftColumn(by: number) {
    const from = cursor.lane;
    const to = from + by;
    if (from < 1 || to < 1 || to >= lanes.length) return;
    const moved = [...lanes];
    [moved[from], moved[to]] = [moved[to]!, moved[from]!];
    lanes = moved;
    cursor = { lane: to, href: cursor.href };
    saveColumnOrder();
  }

  async function addColumn(name: string) {
    name = name.trim();
    if (!name || !view) return;
    if (await run(() => api.setColumns([...view!.columns, name]))) {
      newColumn = '';
      cursor = { lane: lanes.length - 1, href: lanes.at(-1)?.cards[0]?.href ?? null };
    }
  }

  async function removeColumn(name: string) {
    const message = `Remove the column “${name}”? Its cards keep the tag and move to “No column”, unless their title names the stage.`;
    if (!view || !confirm(message)) return;
    await run(() => api.setColumns(view!.columns.filter((c) => c !== name)));
  }

  /** Svelte's `autofocus` only takes the focus from the body; a card holds it here. */
  function takeFocus(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  async function rename(from: string, to: string) {
    renaming = null;
    to = to.trim();
    if (to && to !== from) await run(() => api.renameColumn(from, to));
  }

  // ── Keyboard ───────────────────────────────────────────────────────────

  function keydown(event: KeyboardEvent) {
    if (editing || help) {
      if (help && event.key === 'Escape') help = false;
      return;
    }
    const target = event.target as HTMLElement;
    if (target.closest('input, textarea, select')) {
      if (event.key === 'Escape' && target === filterInput) {
        filter = '';
        filterInput.blur();
        void tick().then(() => focusCursor(true));
      } else if (event.key === 'Escape' || (event.key === 'Enter' && target === filterInput)) {
        target.blur();
        void tick().then(() => focusCursor(true));
      }
      return;
    }
    if (dragging || event.ctrlKey || event.metaKey || target.closest('button:not(.check)')) return;
    const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
    const arrows: Record<string, [number, number]> = {
      ArrowLeft: [-1, 0],
      ArrowRight: [1, 0],
      ArrowUp: [0, -1],
      ArrowDown: [0, 1],
      h: [-1, 0],
      l: [1, 0],
      k: [0, -1],
      j: [0, 1],
    };
    const card = current();
    const column = lanes[cursor.lane]?.column ?? null;
    const direction = arrows[key];
    if (direction && event.altKey) {
      if (direction[0] !== 0) shiftColumn(direction[0]);
    } else if (direction) {
      (event.shiftKey ? nudge : go)(...direction);
    } else if (event.altKey) {
      return;
    } else if (key === 'n' && event.shiftKey) {
      columnInput?.focus();
    } else if (key === 'n') {
      editing = { card: null, column };
    } else if ((key === 'e' || key === 'Enter') && card) {
      editing = { card, column: card.column };
    } else if ((key === 'c' || key === 'x') && card) {
      void toggle(card);
    } else if ((key === 'Delete' || key === 'Backspace') && card) {
      void remove(card);
    } else if (key === '/' || key === 'f') {
      filterInput.focus();
      filterInput.select();
    } else if (key === 'r') {
      void reload().then((ok) => ok && say('Reloaded.'));
    } else if (key === 'd') {
      showDone = !showDone;
    } else if (key === 't') {
      theme = toggleTheme();
    } else if (key === 'F2' && column !== null) {
      renaming = column;
    } else if (key === '?') {
      help = true;
    } else {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
  }

  /** A click or a Tab onto a card or a lane takes the cursor there. */
  function focusin(event: FocusEvent) {
    const target = event.target as HTMLElement;
    const lane = target.closest<HTMLElement>('[data-lane]');
    if (!lane || dragging) return;
    const href = target.closest<HTMLElement>('[data-href]')?.dataset.href ?? null;
    const index = Number(lane.dataset.lane);
    if (href === null && target !== lane) return;
    if (cursor.lane !== index || cursor.href !== href) cursor = { lane: index, href };
  }

  const shortcuts: [string, string][] = [
    ['← → ↑ ↓  or  h j k l', 'Move between cards and columns'],
    ['Shift + arrows', 'Move the card: up, down, or into the next column'],
    ['Space, then ↑ ↓, Space', 'Lift the card, move it within its column, drop it (Esc cancels)'],
    ['Alt + ← →', 'Move the column'],
    ['n', 'New card in this column'],
    ['Enter  or  e', 'Edit the card'],
    ['c', 'Complete or reopen the card'],
    ['Delete', 'Delete the card'],
    ['/  or  f', 'Filter (Esc clears)'],
    ['d', 'Show or hide completed cards'],
    ['r', 'Reload from the server'],
    ['t', 'Light or dark'],
    ['Shift + n', 'New column'],
    ['F2', 'Rename the column'],
    ['?', 'This list'],
  ];
</script>

<svelte:window onkeydowncapture={keydown} />

{#snippet laneView(lane: Lane, index: number)}
  <header class="lane-head">
    {#if renaming !== null && renaming === lane.column}
      <input
        class="rename"
        value={lane.column}
        use:takeFocus
        aria-label="Column name"
        onblur={() => (renaming = null)}
        onkeydown={(e) => {
          if (e.key === 'Enter') void rename(lane.column!, e.currentTarget.value);
        }}
      />
    {:else}
      <h2 ondblclick={() => (renaming = lane.column)}>{lane.column ?? 'No column'}</h2>
      <span class="count">{lane.cards.length}</span>
      <span class="actions">
        <button
          title="New card (n)"
          aria-label="New card"
          onclick={() => (editing = { card: null, column: lane.column })}
        >
          +
        </button>
        {#if lane.column !== null}
          <button
            title="Rename (F2)"
            aria-label="Rename column"
            onclick={() => (renaming = lane.column)}
          >
            ✎
          </button>
          <button
            title="Remove column"
            aria-label="Remove column"
            onclick={() => removeColumn(lane.column!)}
          >
            ×
          </button>
        {/if}
      </span>
    {/if}
  </header>
  <div
    class="cards"
    data-lane={index}
    aria-label={lane.column ?? 'No column'}
    use:dndzone={{
      items: lane.cards,
      type: 'card',
      flipDurationMs: FLIP,
      zoneTabIndex: -1,
      dropTargetStyle: {},
      dropTargetClasses: ['drop-target'],
    }}
    onconsider={(e) => cardsConsider(index, e)}
    onfinalize={(e) => cardsFinalize(index, e)}
  >
    {#each lane.cards as card (card.id)}
      <article
        class="card"
        class:current={cursor.href === card.href}
        class:shadow={card[SHADOW_ITEM_MARKER_PROPERTY_NAME as keyof Item]}
        data-href={card.href}
        animate:flip={{ duration: FLIP }}
        ondblclick={() => (editing = { card: cardAt(card.href), column: card.column })}
      >
        <CardView {card} ontoggle={() => toggle(card)} />
      </article>
    {/each}
  </div>
{/snippet}

<header class="bar">
  <h1>davboard</h1>
  <span class="list" title="The task list this board shows">{view?.list ?? ''}</span>
  <span class="grow"></span>
  <input
    bind:this={filterInput}
    bind:value={filter}
    class="filter"
    type="search"
    placeholder="Filter  ( / )"
    aria-label="Filter cards"
  />
  <label class="switch" title="Show completed cards (d)">
    <input type="checkbox" bind:checked={showDone} /> Completed
  </label>
  <button onclick={reload} title="Reload from the server (r)" disabled={busy}>Reload</button>
  <button
    onclick={() => (theme = toggleTheme())}
    title={theme === 'dark' ? 'Switch to light (t)' : 'Switch to dark (t)'}
    aria-label={theme === 'dark' ? 'Switch to light' : 'Switch to dark'}
  >
    {theme === 'dark' ? '☀' : '☾'}
  </button>
  <button
    onclick={() => (help = true)}
    title="Keyboard shortcuts (?)"
    aria-label="Keyboard shortcuts"
  >
    ?
  </button>
</header>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<main class="board" class:busy onfocusin={focusin}>
  {#if view === null}
    <p class="empty">{busy ? 'Loading the task list…' : 'The task list could not be loaded.'}</p>
  {:else}
    {#if lanes[0]}
      <section class="lane catch-all" class:current={cursor.lane === 0}>
        {@render laneView(lanes[0], 0)}
      </section>
    {/if}
    <div
      class="columns"
      use:dndzone={{
        items: lanes.slice(1),
        type: 'column',
        flipDurationMs: FLIP,
        zoneTabIndex: -1,
        zoneItemTabIndex: -1,
        dropTargetStyle: {},
      }}
      onconsider={columnsConsider}
      onfinalize={columnsFinalize}
    >
      {#each lanes.slice(1) as lane, i (lane.id)}
        <section
          class="lane"
          class:current={cursor.lane === i + 1}
          animate:flip={{ duration: FLIP }}
        >
          {@render laneView(lane, i + 1)}
        </section>
      {/each}
    </div>
    <section class="lane add">
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void addColumn(newColumn);
        }}
      >
        <input
          bind:this={columnInput}
          bind:value={newColumn}
          placeholder="New column  ( Shift+N )"
          aria-label="New column"
        />
      </form>
      {#if view.suggestions.length}
        <p class="hint">Tags in this list that are no column yet:</p>
        <div class="suggestions">
          {#each view.suggestions as tag (tag)}
            <button onclick={() => addColumn(tag)} title="Make “{tag}” a column">{tag}</button>
          {/each}
        </div>
      {:else if view.columns.length === 0}
        <p class="hint">A column is a tag. Name one, and every task with that tag stands in it.</p>
      {/if}
    </section>
  {/if}
</main>

<footer class="status" aria-live="polite">
  {#if toast}
    <span class="toast {toast.kind}">{toast.text}</span>
  {:else if hidden > 0}
    <span class="muted">
      {hidden} card{hidden === 1 ? '' : 's'} hidden{filter ? ' by the filter' : ' (completed)'}
    </span>
  {/if}
</footer>

{#if editing}
  <CardDialog
    card={editing.card}
    column={editing.column}
    {knownTags}
    oncreate={create}
    onedit={edit}
    ondelete={remove}
    onclose={() => {
      editing = null;
      void tick().then(() => focusCursor(true));
    }}
  />
{/if}

{#if help}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="overlay" onclick={() => (help = false)}>
    <div class="help" role="dialog" aria-label="Keyboard shortcuts">
      <h2>Keyboard</h2>
      <dl>
        {#each shortcuts as [keys, what] (keys)}
          <dt>{keys}</dt>
          <dd>{what}</dd>
        {/each}
      </dl>
    </div>
  </div>
{/if}
