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
  import {
    ApiError,
    api,
    setup,
    type Card,
    type Changes,
    type NewCard,
    type State,
    type View,
  } from './api';
  import CardDialog from './CardDialog.svelte';
  import CardView from './CardView.svelte';
  import { explain, language, t } from './i18n.svelte';
  import { isColumnName } from './lang';
  import { buildLanes, positions, type Item, type Lane } from './lanes';
  import Logo from './Logo.svelte';
  import type { Messages } from './messages';
  import * as snapshot from './snapshot';
  import { applyTheme, toggleTheme } from './theme';

  type Props = {
    session: State;
    /** Open the list picker. */
    onswitch: () => void;
    /** The session changed here: signed out. `said` is shown on the next view. */
    onsession: (next: State, said?: string) => void;
    /** The server says nobody is signed in any more: ask it where things stand. */
    onlost: () => void;
  };
  let { session, onswitch, onsession, onlost }: Props = $props();

  // Space lifts and drops a card or a column; Enter stays free to open a card.
  setKeyboardDragTrigger('space');

  const FLIP = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 170;

  let view = $state.raw<View | null>(null);
  /** False while the page shows the last picture and the list is still being fetched. */
  let synced = $state(false);
  let lanes = $state.raw<Lane[]>([]);
  let filter = $state('');
  let showDone = $state(false);
  /** Writes on their way to the server. */
  let pending = $state(0);
  let toast = $state<{ text: string; kind: 'info' | 'error' } | null>(null);
  let editing = $state<{ card: Card | null; column: string | null } | null>(null);
  let help = $state(false);
  let menu = $state(false);
  let theme = $state(applyTheme());
  let renaming = $state<string | null>(null);
  let newColumn = $state('');
  /** The lane and card the keyboard acts on. */
  let cursor = $state<{ lane: number; href: string | null }>({ lane: 0, href: null });

  let filterInput: HTMLInputElement;
  let columnInput = $state<HTMLInputElement>();
  let dragging = false;
  /** The server's view changed while a card was held; the lanes are rebuilt on the drop. */
  let stale = false;
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  /** Where each card stood when the lanes were last built from the server's view. */
  let baseline = new Map<string, string>();
  /** One write after the other: the second waits for the first one's answer. */
  let queue: Promise<unknown> = Promise.resolve();

  const identity = () => ({ server: session.server, user: session.user, list: session.list });
  const listName = $derived(
    session.list_name || decodeURIComponent(session.list.replace(/\/$/, '').split('/').pop() ?? ''),
  );
  const knownTags = $derived([...new Set(view?.cards.flatMap((c) => c.tags) ?? [])].sort());
  const hidden = $derived(
    view ? view.cards.length - lanes.reduce((n, l) => n + l.cards.length, 0) : 0,
  );

  /** Builds the lanes from the server's view; a drag in the page is overwritten. */
  function rebuild() {
    if (!view) return;
    if (dragging) {
      stale = true; // not under a card in the hand
      return;
    }
    stale = false;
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
    if ((!free && !force) || editing || help || menu || dragging || renaming !== null) return;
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
    toastTimer = setTimeout(() => (toast = null), kind === 'error' ? 9000 : 3200);
  }

  /** Takes the server's answer as the board and keeps a picture of it for the next start. */
  function show(answer: View) {
    view = answer;
    synced = true;
    snapshot.save(identity(), answer);
  }

  /**
   * Runs one API call after those already on their way; the board it answers
   * with replaces the page's. What the page showed in the meantime — a card
   * already in its new place — is taken back when the server refuses.
   */
  function run(call: () => Promise<View>): Promise<boolean> {
    pending += 1;
    const done = queue.then(async () => {
      try {
        show(await call());
        return true;
      } catch (error) {
        const kind = error instanceof ApiError ? error.kind : 'server';
        if (kind === 'setup' || kind === 'keyring') {
          onlost();
          return false;
        }
        say(explain(error), 'error');
        if (kind === 'conflict') {
          try {
            show(await api.load());
          } catch {
            rebuild();
          }
        } else {
          rebuild();
        }
        return false;
      } finally {
        pending -= 1;
      }
    });
    queue = done;
    return done;
  }

  const reload = () => run(api.load);

  onMount(() => {
    // The last picture at once, the list behind it.
    view = snapshot.load(identity());
    void reload();
  });

  // ── Cards ──────────────────────────────────────────────────────────────

  const cardAt = (href: string | null) => view?.cards.find((c) => c.href === href) ?? null;
  const current = () => cardAt(cursor.href);

  function setLaneCards(index: number, cards: Item[]) {
    lanes = lanes.map((lane, i) => (i === index ? { ...lane, cards } : lane));
  }

  /** Writes where the card `href` now stands in the lanes, unless it did not move. */
  function commitMove(href: string) {
    const index = lanes.findIndex((l) => l.cards.some((c) => c.href === href));
    const lane = lanes[index];
    if (!lane || !cardAt(href)) return rebuild();
    cursor = { lane: index, href };
    if (positions(lanes).get(href) === baseline.get(href)) {
      if (stale) rebuild();
      return;
    }
    const next = lane.cards[lane.cards.findIndex((c) => c.href === href) + 1];
    // The card is looked up when its turn comes: a write before it in the
    // queue may have given it a new version.
    void run(() => {
      const card = cardAt(href);
      if (!card) throw new ApiError('conflict', 'the card is gone');
      return api.move(card, lane.column, next?.href ?? null);
    });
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
      say(t(done ? 'completed' : 'reopened', { title: card.title }));
    }
  }

  async function remove(card: Card) {
    if (!confirm(t('confirmDelete', { title: card.title }))) return;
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
    else if (stale) rebuild();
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

  /** Says why `name` cannot be a column, in the page's language, before the server would. */
  function columnOk(name: string): boolean {
    if (isColumnName(name)) return true;
    say(t('columnRule', { name }), 'error');
    return false;
  }

  async function addColumn(name: string) {
    name = name.trim();
    if (!name || !view || !columnOk(name)) return;
    if (await run(() => api.setColumns([...view!.columns, name]))) {
      newColumn = '';
      cursor = { lane: lanes.length - 1, href: lanes.at(-1)?.cards[0]?.href ?? null };
    }
  }

  async function removeColumn(name: string) {
    if (!view || !confirm(t('confirmRemoveColumn', { name }))) return;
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
    if (to && to !== from && columnOk(to)) await run(() => api.renameColumn(from, to));
  }

  // ── Menu ───────────────────────────────────────────────────────────────

  function closeMenu() {
    if (!menu) return;
    menu = false;
    void tick().then(() => focusCursor(true));
  }

  /** Runs a menu entry and closes the menu. */
  function pick(action: () => void) {
    closeMenu();
    action();
  }

  async function signOut() {
    if (!confirm(t('confirmSignOut'))) return;
    try {
      const next = await setup.signOut();
      snapshot.clear();
      onsession(next, next.left_behind ? t('revokeFailed', { detail: next.left_behind }) : '');
    } catch (error) {
      say(explain(error), 'error');
    }
  }

  const reloadSaying = () => void reload().then((ok) => ok && say(t('reloaded')));
  const newCard = () => (editing = { card: null, column: lanes[cursor.lane]?.column ?? null });

  // ── Keyboard ───────────────────────────────────────────────────────────

  function keydown(event: KeyboardEvent) {
    if (menu) {
      if (event.key === 'Escape') closeMenu();
      return;
    }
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
    // Until the list has answered, the picture can be looked at, not changed.
    const looking = !synced;
    if (direction && event.altKey) {
      if (direction[0] !== 0 && !looking) shiftColumn(direction[0]);
    } else if (direction) {
      if (!event.shiftKey) go(...direction);
      else if (!looking) nudge(...direction);
    } else if (event.altKey) {
      return;
    } else if (key === 'r') {
      reloadSaying();
    } else if (key === 't') {
      theme = toggleTheme();
    } else if (key === '?') {
      help = true;
    } else if (key === '/' || key === 'f') {
      filterInput.focus();
      filterInput.select();
    } else if (key === 'd') {
      showDone = !showDone;
    } else if (looking) {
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
    } else if (key === 'F2' && column !== null) {
      renaming = column;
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

  /** A click anywhere but in the menu closes it. */
  function clickAway(event: MouseEvent) {
    if (menu && !(event.target as HTMLElement).closest('.menu-anchor')) closeMenu();
  }

  /** The keys, and the text that says what they do. */
  const shortcuts: [keyof Messages | string, keyof Messages][] = [
    ['keysMove', 'kMove'],
    ['keysNudge', 'kNudge'],
    ['keysLift', 'kLift'],
    ['Alt + ← →', 'kColumn'],
    ['n', 'kNew'],
    ['keysEdit', 'kEdit'],
    ['c', 'kComplete'],
    ['keysDelete', 'kDelete'],
    ['keysFilter', 'kFilter'],
    ['d', 'kDone'],
    ['r', 'kReload'],
    ['t', 'kTheme'],
    ['Shift + n', 'kNewColumn'],
    ['F2', 'kRename'],
    ['?', 'kHelp'],
  ];
  const keys = (name: string) => (name.startsWith('keys') ? t(name as keyof Messages) : name);
</script>

<svelte:window onkeydowncapture={keydown} onclick={clickAway} />

{#snippet laneView(lane: Lane, index: number)}
  <header class="lane-head">
    {#if renaming !== null && renaming === lane.column}
      <input
        class="rename"
        value={lane.column}
        use:takeFocus
        aria-label={t('columnName')}
        onblur={() => (renaming = null)}
        onkeydown={(e) => {
          if (e.key === 'Enter') void rename(lane.column!, e.currentTarget.value);
        }}
      />
    {:else}
      <h2 ondblclick={() => (renaming = lane.column)}>{lane.column ?? t('noColumn')}</h2>
      <span class="count">{lane.cards.length}</span>
      <span class="actions">
        <button
          title={t('newCardKey')}
          aria-label={t('newCard')}
          onclick={() => (editing = { card: null, column: lane.column })}
        >
          +
        </button>
        {#if lane.column !== null}
          <button
            title={t('renameKey')}
            aria-label={t('rename')}
            onclick={() => (renaming = lane.column)}
          >
            ✎
          </button>
          <button
            title={t('removeColumn')}
            aria-label={t('removeColumn')}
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
    aria-label={lane.column ?? t('noColumn')}
    use:dndzone={{
      items: lane.cards,
      type: 'card',
      flipDurationMs: FLIP,
      zoneTabIndex: -1,
      dragDisabled: !synced,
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

<header class="bar glass">
  <h1 class="brand"><Logo /> davboard</h1>
  {#if session.fixed}
    <span class="list">{listName}</span>
  {:else}
    <button class="list" onclick={onswitch} title={t('changeList')}>{listName}</button>
  {/if}
  {#if view !== null && !synced}<span class="sync">{t('syncing')}</span>{/if}
  <span class="grow"></span>
  <input
    bind:this={filterInput}
    bind:value={filter}
    class="filter"
    type="search"
    placeholder={t('filterKey')}
    aria-label={t('filter')}
  />
  <button
    class="primary round"
    onclick={newCard}
    title={t('newCardKey')}
    aria-label={t('newCard')}
    disabled={!synced}
  >
    +
  </button>
  <div class="menu-anchor">
    <button
      class="quiet round"
      onclick={() => (menu = !menu)}
      title={t('menu')}
      aria-label={t('menu')}
      aria-haspopup="menu"
      aria-expanded={menu}
    >
      ⋯
    </button>
    {#if menu}
      <div class="menu glass" role="menu">
        <button
          role="menuitemcheckbox"
          aria-checked={showDone}
          onclick={() => pick(() => (showDone = !showDone))}
        >
          <span>{showDone ? '✓ ' : ''}{t('showCompleted')}</span><kbd>d</kbd>
        </button>
        <button role="menuitem" onclick={() => pick(reloadSaying)}>
          <span>{t('reload')}</span><kbd>r</kbd>
        </button>
        <button role="menuitem" onclick={() => pick(() => (theme = toggleTheme()))}>
          <span>{t(theme === 'dark' ? 'light' : 'dark')}</span><kbd>t</kbd>
        </button>
        <button role="menuitem" onclick={() => pick(language.toggle)}>
          <span>{t('language')}</span>
        </button>
        <button role="menuitem" onclick={() => pick(() => (help = true))}>
          <span>{t('shortcuts')}</span><kbd>?</kbd>
        </button>
        {#if !session.fixed}
          <hr />
          <div class="who">
            {session.user} · {session.server.replace(/^https?:\/\/([^/]+).*$/, '$1')}
          </div>
          <button role="menuitem" onclick={() => pick(onswitch)}>
            <span>{t('changeList')}</span>
          </button>
          <button role="menuitem" class="danger" onclick={() => pick(() => void signOut())}>
            <span>{t('signOut')}</span>
          </button>
        {/if}
      </div>
    {/if}
  </div>
</header>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<main class="board" class:syncing={!synced} aria-busy={pending > 0} onfocusin={focusin}>
  {#if view === null}
    <p class="empty">{pending > 0 ? t('loadingList') : t('loadFailed')}</p>
  {:else}
    {#if lanes[0]}
      <section class="lane catch-all glass" class:current={cursor.lane === 0}>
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
        dragDisabled: !synced,
        dropTargetStyle: {},
      }}
      onconsider={columnsConsider}
      onfinalize={columnsFinalize}
    >
      {#each lanes.slice(1) as lane, i (lane.id)}
        <section
          class="lane glass"
          class:current={cursor.lane === i + 1}
          animate:flip={{ duration: FLIP }}
        >
          {@render laneView(lane, i + 1)}
        </section>
      {/each}
    </div>
    <section class="lane add glass">
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void addColumn(newColumn);
        }}
      >
        <input
          bind:this={columnInput}
          bind:value={newColumn}
          placeholder={t('newColumnKey')}
          aria-label={t('newColumn')}
        />
      </form>
      {#if view.suggestions.length}
        <p class="hint">{t('suggestions')}</p>
        <div class="suggestions">
          {#each view.suggestions as tag (tag)}
            <button onclick={() => addColumn(tag)} title={t('makeColumn', { tag })}>{tag}</button>
          {/each}
        </div>
      {:else if view.columns.length === 0}
        <p class="hint">{t('columnHint')}</p>
      {/if}
    </section>
  {/if}
</main>

<div aria-live="polite">
  {#if toast}
    <div class="toast glass {toast.kind}" role={toast.kind === 'error' ? 'alert' : 'status'}>
      {toast.text}
    </div>
  {:else if hidden > 0}
    <div class="toast glass quiet">
      {t(filter ? 'hiddenFilter' : 'hiddenDone', { n: hidden })}
    </div>
  {/if}
</div>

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
    <div class="help" role="dialog" aria-label={t('shortcuts')}>
      <h2>{t('keyboard')}</h2>
      <dl>
        {#each shortcuts as [name, what] (name)}
          <dt>{keys(name)}</dt>
          <dd>{t(what)}</dd>
        {/each}
      </dl>
    </div>
  </div>
{/if}
