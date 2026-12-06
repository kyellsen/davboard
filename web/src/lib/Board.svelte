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
    type DndZoneAttributes,
    type Item as DndItem,
    type Options as DndOptions,
  } from 'svelte-dnd-action';
  import type { ActionReturn } from 'svelte/action';
  import {
    ApiError,
    api,
    setup,
    type Appointment,
    type Card,
    type Changes,
    type NewAppointment,
    type StageRule,
    type State,
    type TaskList,
    type View,
  } from './api';
  import CardDialog from './CardDialog.svelte';
  import CardView from './CardView.svelte';
  import { explain, language, t } from './i18n.svelte';
  import Icon, { type IconName } from './Icon.svelte';
  import Logo from './Logo.svelte';
  import { isColumnName } from './lang';
  import {
    buildLanes,
    laneOf,
    positions,
    sortOf,
    SORTS,
    type Item,
    type Lane,
    type Sort,
    type Sorts,
  } from './lanes';
  import type { Messages } from './messages';
  import { edgeStep, wheelPan } from './pan';
  import * as prefs from './prefs';
  import Sidebar from './Sidebar.svelte';
  import * as snapshot from './snapshot';
  import { label as eventLabel } from './events';
  import { applyTheme, toggleTheme } from './theme';

  type Props = {
    session: State;
    /** The session changed here: another list, or signed out. `said` is shown on the next view. */
    onsession: (next: State, said?: string) => void;
    /** The server says nobody is signed in any more: ask it where things stand. */
    onlost: () => void;
  };
  let { session, onsession, onlost }: Props = $props();

  // Space lifts and drops a card or a column; Enter stays free to type in a card.
  setKeyboardDragTrigger('space');

  const FLIP = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 170;
  /** Wide enough for the sidebar to stand beside the board instead of over it. */
  const wide = matchMedia('(min-width: 760px)');
  /** A card that is on its way to the server and has no address there yet. */
  const GHOST = 'ghost:';

  let view = $state.raw<View | null>(null);
  /** False while the page shows the last picture and the list is still being fetched. */
  let synced = $state(false);
  let lanes = $state.raw<Lane[]>([]);
  let filter = $state('');
  /** Whether the completed cards are shown, and the lanes that say the opposite. */
  let showDone = $state(false);
  let flipped = $state.raw<string[]>([]);
  /** How each lane of this list is sorted, where not by hand. */
  let sorts = $state.raw<Sorts>({});
  /** Writes on their way to the server. */
  let pending = $state(0);
  let toast = $state<{ text: string; kind: 'info' | 'error' } | null>(null);
  /** The card whose details are open in the dialog. */
  let details = $state.raw<Card | null>(null);
  /** The card whose title is being typed in place. */
  let typing = $state<string | null>(null);
  /**
   * What was typed and lost a race (ARCHITECTURE.md §4): the title in the
   * field that stays open, the changes in the dialog that stays open. Gone
   * with the next save, or with Esc.
   */
  let keptTitle = $state<string | null>(null);
  let keptChanges = $state.raw<{ href: string; changes: Changes } | null>(null);
  let help = $state(false);
  let menu = $state(false);
  /** The lane whose sort menu is open. */
  let sortMenu = $state<string | null>(null);
  let theme = $state(applyTheme());
  let renaming = $state<string | null>(null);
  let newColumn = $state('');
  /** The account's task lists, for the sidebar. */
  let lists = $state.raw<TaskList[] | null>(null);
  let sidebar = $state(wide.matches && prefs.sidebarOpen(true));
  /** A narrow window has no room for the hint that names a key. */
  let roomy = $state(wide.matches);
  /** The list that is being switched to, until the server has agreed. */
  let heading = $state<string | null>(null);
  /** The lane and card the keyboard acts on. */
  let cursor = $state<{ lane: number; href: string | null }>({ lane: 0, href: null });

  /** The scroller the lanes stand in, and whether more of them lie to either side. */
  let boardEl = $state<HTMLElement>();
  let more = $state({ left: false, right: false });
  /** Where the pointer is, for scrolling under a held card. */
  let pointerX = 0;
  let edgeScrolling = false;

  let filterInput: HTMLInputElement;
  let columnInput = $state<HTMLInputElement>();
  let dragging = false;
  /** Where the pointer last let go, to tell which lane a card was dropped on. */
  let released = { x: 0, y: 0 };
  /** The server's view changed while a card was held; the lanes are rebuilt on the drop. */
  let stale = false;
  /** A pointer is pressed on the page: nothing moves under it until it lets go. */
  let held = false;
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  /** Where each card stood when the lanes were last built from the server's view. */
  let baseline = new Map<string, string>();
  /** One write after the other: the second waits for the first one's answer. */
  let queue: Promise<unknown> = Promise.resolve();
  /** What the server last answered, and what the page shows on top of it until the next answer. */
  let confirmed: View | null = null;
  let patches: ((view: View) => View)[] = [];
  let ghosts = 0;

  const same = (a: string, b: string) => a.replace(/\/+$/, '') === b.replace(/\/+$/, '');
  const account = () => ({ server: session.server, user: session.user });
  const shownList = $derived(heading ?? session.list);
  const currentList = $derived(lists?.find((l) => same(l.href, shownList)));
  /**
   * The account may only read this list: its cards are shown, and nothing
   * that would write a task is on offer. The overview of the lists knows it
   * first and for certain; until it has answered, the board's own word counts.
   */
  const readOnly = $derived(currentList?.read_only ?? view?.read_only ?? false);
  /** The cards can be looked at, not changed: the list has not answered yet, or may only be read. */
  const frozen = $derived(!synced || readOnly);
  const listName = $derived(
    currentList?.name ||
      (heading === null && session.list_name) ||
      decodeURIComponent(shownList.replace(/\/$/, '').split('/').pop() ?? ''),
  );
  const who = $derived(
    session.fixed
      ? ''
      : `${session.user} · ${session.server.replace(/^https?:\/\/([^/]+).*$/, '$1')}`,
  );
  const knownTags = $derived([...new Set(view?.cards.flatMap((c) => c.tags) ?? [])].sort());
  const hidden = $derived(
    view ? view.cards.length - lanes.reduce((n, l) => n + l.cards.length + l.done.length, 0) : 0,
  );

  const doneShown = (lane: Lane) => showDone !== flipped.includes(lane.id);
  /** The cards of a lane the keyboard can stand on, top to bottom. */
  const rows = (lane: Lane) => (doneShown(lane) ? [...lane.cards, ...lane.done] : lane.cards);
  const isGhost = (href: string) => href.startsWith(GHOST);

  /** Builds the lanes from the board as shown; a drag in the page is overwritten. */
  function rebuild() {
    if (!view) return;
    // Built in a local first: reading `lanes` here would make the effect below
    // run again on every step of a drag and undo it. Built before the guard,
    // so that the effect keeps following the filter, the sorts and the
    // language while it waits.
    const built = buildLanes(view, filter, sorts, language.current);
    if (dragging || held) {
      stale = true; // not under a card in the hand, nor under a pressed pointer
      return;
    }
    stale = false;
    lanes = built;
    baseline = positions(built);
  }

  $effect(rebuild);

  // Keep the cursor on something that is on the board, and the focus on the cursor.
  $effect(() => {
    const lane = lanes[Math.min(cursor.lane, lanes.length - 1)];
    if (!lane) return;
    const on = lanes.findIndex((l) => rows(l).some((c) => c.href === cursor.href));
    if (on >= 0) {
      if (on !== cursor.lane) cursor = { lane: on, href: cursor.href };
    } else {
      // The card left the board (deleted, completed, filtered): the lane's first one.
      const href = rows(lane)[0]?.href ?? null;
      const index = lanes.indexOf(lane);
      if (href !== cursor.href || index !== cursor.lane) cursor = { lane: index, href };
    }
    void tick().then(() => focusCursor());
  });

  /** Puts the focus on the cursor's card or lane; `force` takes it from a button too. */
  function focusCursor(force = false) {
    const active = document.activeElement;
    const free = !active || active === document.body || active.closest('.board') !== null;
    const busy = details || help || menu || dragging || renaming !== null || typing !== null;
    if ((!free && !force) || busy || sortMenu !== null) return;
    if (!force && active?.closest('.lane-head button, input, textarea')) return;
    const target =
      cursor.href !== null
        ? document.querySelector<HTMLElement>(`[data-href="${CSS.escape(cursor.href)}"]`)
        : document.querySelector<HTMLElement>(`.cards[data-lane="${cursor.lane}"]`);
    if (target && target !== active) target.focus();
  }

  const refocus = () => void tick().then(() => focusCursor(true));

  function say(text: string, kind: 'info' | 'error' = 'info') {
    toast = { text, kind };
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = null), kind === 'error' ? 9000 : 3200);
  }

  /** Shows the server's last answer with the changes still on their way laid over it. */
  function paint() {
    if (confirmed) view = patches.reduce((shown, patch) => patch(shown), confirmed);
  }

  /** Takes the server's answer as the board and keeps a picture of it for the next start. */
  function show(answer: View) {
    confirmed = answer;
    synced = true;
    snapshot.save(account(), answer);
    paint();
    // What could not be read beside the tasks is said once, not with every answer.
    const unread = answer.problems.join(' ');
    if (unread && unread !== lastUnread) say(unread, 'error');
    lastUnread = unread;
  }

  /**
   * Runs one API call after those already on their way; the board it answers
   * with replaces the page's. `patch` is what the page shows in the meantime —
   * the card already retitled, completed, in its new place — and it is taken
   * back when the server refuses. `keep` runs after a conflict, on the board
   * as it is now, and puts back what was typed; where it can, the page says
   * so there instead of in a toast. `quiet`: a failure already said since the
   * last answer is not said again.
   */
  let lastUnread = '';
  /** What the last failure said, until the server answers again. */
  let lastFailure = '';

  function run(
    call: () => Promise<View>,
    patch?: (view: View) => View,
    { keep, quiet = false }: { keep?: () => boolean; quiet?: boolean } = {},
  ): Promise<boolean> {
    pending += 1;
    if (patch) {
      patches.push(patch);
      paint();
    }
    const settle = () => {
      if (patch) patches = patches.filter((p) => p !== patch);
    };
    const done = queue.then(async () => {
      try {
        const answer = await call();
        settle();
        lastFailure = '';
        show(answer);
        return true;
      } catch (error) {
        settle();
        const kind = error instanceof ApiError ? error.kind : 'server';
        if (kind === 'setup' || kind === 'keyring') {
          onlost();
          return false;
        }
        if (kind === 'conflict') {
          try {
            show(await api.load());
          } catch {
            paint();
          }
          rebuild();
          if (!keep?.()) say(explain(error), 'error');
        } else {
          const text = explain(error);
          if (!quiet || text !== lastFailure) say(text, 'error');
          lastFailure = text;
          paint();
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

  /** When the board last asked the server for the list. */
  let loadedAt = 0;

  /** Loads the list; `quiet` does not say a failure that was said already. */
  const reload = (quiet = false) => {
    loadedAt = Date.now();
    return run(api.load, undefined, { quiet });
  };

  async function fetchLists() {
    try {
      lists = (await setup.lists()).lists;
    } catch {
      // The sidebar then shows the current list alone; the board says what is wrong.
    }
  }

  /** The last picture of `list` at once, and its sorts; the list itself comes behind it. */
  function open(list: string) {
    confirmed = null;
    patches = [];
    synced = false;
    view = snapshot.load(account(), list);
    sorts = prefs.loadSorts(list);
    flipped = [];
    filter = '';
    typing = null;
    keptTitle = null;
    keptChanges = null;
    cursor = { lane: 0, href: null };
  }

  onMount(() => {
    open(session.list);
    void reload();
    void fetchLists();
    const follow = () => {
      roomy = wide.matches;
      if (!wide.matches) sidebar = false;
    };
    wide.addEventListener('change', follow);
    return () => wide.removeEventListener('change', follow);
  });

  /** Shows another of the account's lists: its last picture now, the list behind it. */
  async function switchList(list: TaskList) {
    if (!wide.matches) sidebar = false;
    if (same(list.href, session.list)) return;
    // What is on its way belongs to the list that is shown.
    await queue;
    open(list.href);
    heading = list.href;
    try {
      onsession(await setup.choose(list.href));
    } catch (error) {
      say(explain(error), 'error');
      open(session.list);
    }
    heading = null;
    await reload();
    refocus();
  }

  /** Gives a list a colour on the server; the colour shown is the one the server answers with. */
  async function colourList(list: TaskList, color: string) {
    try {
      lists = (await setup.colour(list.href, color)).lists;
    } catch (error) {
      say(explain(error), 'error');
    }
  }

  function toggleSidebar() {
    sidebar = !sidebar;
    if (wide.matches) prefs.keepSidebar(sidebar);
  }

  // ── Cards ──────────────────────────────────────────────────────────────

  const cardAt = (href: string | null) => view?.cards.find((c) => c.href === href) ?? null;
  const current = () => cardAt(cursor.href);

  /**
   * The card as the server last answered it. A write looks it up when its
   * turn comes: one before it in the queue may have given it a new version.
   */
  function latest(href: string): Card {
    const card = confirmed?.cards.find((c) => c.href === href);
    if (!card) throw new ApiError('conflict', 'the card is gone');
    return card;
  }

  /** `view` with the card `href` changed by `change`. */
  const withCard = (href: string, change: (card: Card) => Card) => (shown: View) => ({
    ...shown,
    cards: shown.cards.map((c) => (c.href === href ? change(c) : c)),
  });
  const lastPlace = (shown: View) => shown.cards.reduce((n, c) => Math.max(n, c.sort), 0) + 1;

  function setLaneCards(index: number, cards: Item[]) {
    lanes = lanes.map((lane, i) => (i === index ? { ...lane, cards } : lane));
  }

  /** Writes where the card `href` now stands in the lanes, unless it did not move. */
  function commitMove(href: string) {
    const index = lanes.findIndex((l) => l.cards.some((c) => c.href === href));
    const lane = lanes[index];
    if (!lane || !cardAt(href) || isGhost(href)) return rebuild();
    cursor = { lane: index, href };
    const was = baseline.get(href);
    if (positions(lanes).get(href) === was) {
      if (stale) rebuild();
      return;
    }
    const sort = sortOf(sorts, lane.id);
    if (sort !== 'manual' && laneOf(was) === lane.id) {
      // A sorted lane has no place to drag a card to.
      rebuild();
      say(t('sortedHint', { sort: t(SORT_TEXT[sort]) }));
      return;
    }
    const below = lane.cards.slice(lane.cards.findIndex((c) => c.href === href) + 1);
    const next = sort === 'manual' ? (below.find((c) => !isGhost(c.href))?.href ?? null) : null;
    const column = lane.column;
    void run(
      () => api.move(latest(href), column, next),
      (shown) => {
        const after = shown.cards.find((c) => c.href === next);
        const place = after ? after.sort - 0.5 : lastPlace(shown);
        return withCard(href, (c) => ({ ...c, column, sort: place }))(shown);
      },
    );
  }

  /**
   * `dndzone`, with every change of its options handed on a second time once
   * the DOM has caught up. The library wires the elements it finds in the
   * zone when its options change — role, tab stop, the listener a drag
   * starts on — and Svelte runs that before the `{#each}` inside has
   * inserted a card that is new in it: one just added, one another device
   * made, one the cleared filter brings back. That card was not draggable
   * until the next change of the lane.
   */
  function zone<T extends DndItem>(
    node: HTMLElement,
    options: DndOptions<T>,
  ): ActionReturn<DndOptions<T>, DndZoneAttributes<T>> {
    const inner = dndzone(node, options);
    let latest = options;
    return {
      update(next) {
        latest = next;
        inner.update?.(next);
        void tick().then(() => {
          if (latest === next) inner.update?.(next);
        });
      },
      destroy: () => inner.destroy?.(),
    };
  }

  /**
   * The library ends a keyboard drag with a `consider` event, not a `finalize`:
   * it finalizes every step on the way and blurs the item at the end.
   */
  function keyboardDrop(info: DndEvent['info']): boolean {
    if (info.source !== SOURCES.KEYBOARD || info.trigger !== TRIGGERS.DRAG_STOPPED) return false;
    dragging = false;
    refocus();
    return true;
  }

  function cardsConsider(index: number, event: CustomEvent<DndEvent<Item>>) {
    const { info, items } = event.detail;
    if (info.trigger === TRIGGERS.DRAG_STARTED) lifted(info);
    setLaneCards(index, items);
    if (keyboardDrop(info)) commitMove(info.id);
  }

  function cardsFinalize(index: number, event: CustomEvent<DndEvent<Item>>) {
    const { trigger, source, id } = event.detail.info;
    setLaneCards(index, event.detail.items);
    if (source === SOURCES.KEYBOARD || trigger === TRIGGERS.DROPPED_INTO_ANOTHER) return;
    dragging = false;
    if (trigger === TRIGGERS.DROPPED_OUTSIDE_OF_ANY) dropOnLane(index, id);
    commitMove(id);
  }

  // ── A board wider than the window ──────────────────────────────────────

  /** A card or a column is in the hand: the board scrolls when it nears an edge. */
  function lifted(info: DndEvent['info']) {
    dragging = true;
    if (info.source !== SOURCES.POINTER || edgeScrolling) return;
    edgeScrolling = true;
    const step = () => {
      if (!dragging || !boardEl) return void (edgeScrolling = false);
      const { left, right } = boardEl.getBoundingClientRect();
      boardEl.scrollLeft += edgeStep(pointerX, left, right);
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }

  function track(event: MouseEvent | TouchEvent) {
    const point = 'touches' in event ? event.touches[0] : event;
    if (point) pointerX = point.clientX;
  }

  /** Whether lanes lie beyond the window's left or right edge. */
  function measure() {
    if (!boardEl) return;
    const { scrollLeft, clientWidth, scrollWidth } = boardEl;
    const left = scrollLeft > 4;
    const right = scrollLeft + clientWidth < scrollWidth - 4;
    if (left !== more.left || right !== more.right) more = { left, right };
  }

  $effect(() => {
    void lanes;
    void sidebar;
    void tick().then(measure);
  });

  /** One lane further to the left or right. */
  function step(direction: number) {
    if (!boardEl) return;
    const lane = boardEl.querySelector<HTMLElement>('.lane');
    const gap = parseFloat(getComputedStyle(boardEl).columnGap) || 0;
    boardEl.scrollBy({
      left: direction * ((lane?.offsetWidth ?? 300) + gap),
      behavior: FLIP ? 'smooth' : 'auto',
    });
  }

  /** The wheel moves the board sideways where it has nothing to scroll up or down. */
  function wheel(event: WheelEvent) {
    if (!boardEl || boardEl.scrollWidth <= boardEl.clientWidth) return;
    const stack = (event.target as HTMLElement).closest<HTMLElement>('.lane-body');
    const pan = wheelPan({
      deltaX: event.deltaX,
      deltaY: event.deltaY,
      deltaMode: event.deltaMode,
      modified: event.shiftKey || event.ctrlKey || event.metaKey,
      overScrollingStack: stack !== null && stack.scrollHeight > stack.clientHeight,
    });
    if (!pan) return;
    event.preventDefault();
    boardEl.scrollLeft += pan;
  }

  /** The listener is added by hand: a wheel handler that prevents must not be passive. */
  function pannable(node: HTMLElement) {
    node.addEventListener('wheel', wheel, { passive: false });
    return { destroy: () => node.removeEventListener('wheel', wheel) };
  }

  /** The empty ground of the board, grabbed with the mouse, pulls it sideways. */
  function grab(event: MouseEvent) {
    const target = event.target as HTMLElement;
    if (!boardEl || event.button !== 0 || target.closest('.lane')) return;
    const board = boardEl;
    const from = { x: event.clientX, left: board.scrollLeft };
    const pull = (move: MouseEvent) => {
      board.scrollLeft = from.left - (move.clientX - from.x);
    };
    const release = () => {
      board.classList.remove('panning');
      window.removeEventListener('mousemove', pull);
      window.removeEventListener('mouseup', release);
    };
    board.classList.add('panning');
    window.addEventListener('mousemove', pull);
    window.addEventListener('mouseup', release);
    event.preventDefault();
  }

  function letGo(event: MouseEvent | TouchEvent) {
    const point = 'changedTouches' in event ? event.changedTouches[0] : event;
    if (point) released = { x: point.clientX, y: point.clientY };
  }

  /**
   * The library drops a card only on a lane's stack of cards and otherwise
   * leaves it in the last stack it crossed. A lane is more than its stack —
   * its header, its add line, and for an empty lane almost all of it — so a
   * card let go anywhere on another lane goes to the end of that lane.
   */
  function dropOnLane(from: number, href: string) {
    const under = document
      .elementsFromPoint(released.x, released.y)
      .map((element) => element.closest<HTMLElement>('[data-lane-index]'))
      .find((lane) => lane !== null);
    const to = under ? Number(under.dataset.laneIndex) : from;
    const item = lanes[from]?.cards.find((c) => c.href === href);
    if (to === from || !item || !lanes[to]) return;
    lanes = lanes.map((lane, i) =>
      i === from
        ? { ...lane, cards: lane.cards.filter((c) => c.href !== href) }
        : i === to
          ? { ...lane, cards: [...lane.cards, item] }
          : lane,
    );
  }

  /** Moves the cursor's card one place up or down, or into the next lane. */
  function nudge(dx: number, dy: number) {
    const card = current();
    const from = lanes[cursor.lane];
    if (!card || !from) return;
    const row = from.cards.findIndex((c) => c.href === card.href);
    const item = from.cards[row];
    if (!item) return; // a completed card stays below the open ones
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
    const cards = rows(lane);
    const row = Math.max(
      0,
      cards.findIndex((c) => c.href === cursor.href),
    );
    if (dy !== 0) {
      const next = cards[row + dy];
      if (next) cursor = { lane: cursor.lane, href: next.href };
      return;
    }
    const target = cursor.lane + dx;
    const other = lanes[target];
    if (!other) return;
    const there = rows(other);
    cursor = { lane: target, href: there[Math.min(row, there.length - 1)]?.href ?? null };
  }

  async function toggle(card: Card) {
    const done = !card.completed;
    const href = card.href;
    const sent = run(
      () => api.edit(latest(href), { completed: done }),
      withCard(href, (c) => ({ ...c, completed: done })),
    );
    if (await sent) say(t(done ? 'completed' : 'reopened', { title: card.title }));
  }

  function remove(card: Card) {
    // A repeating task is one entry on the server: all of its dates go.
    const question = card.repeats ? 'confirmDeleteRepeating' : 'confirmDelete';
    if (!confirm(t(question, { title: card.title }))) return;
    details = null;
    keptChanges = null;
    const href = card.href;
    void run(
      () => api.remove(latest(href)),
      (shown) => ({ ...shown, cards: shown.cards.filter((c) => c.href !== href) }),
    );
  }

  /** A new card at the end of `column`, shown at once and sent behind it. */
  function add(column: string | null, title: string) {
    title = title.replace(/\s+/g, ' ').trim();
    if (!title) return;
    const href = `${GHOST}${++ghosts}`;
    void run(
      () => api.create({ title, note: '', due: '', tags: [], column }),
      (shown) => ({
        ...shown,
        cards: [
          ...shown.cards,
          {
            href,
            etag: '',
            uid: href,
            title,
            note: '',
            due: null,
            completed: false,
            cancelled: false,
            repeats: false,
            tags: [],
            contacts: [],
            sort: lastPlace(shown),
            modified: new Date().toISOString(),
            column,
            keyword: null,
          },
        ],
      }),
    );
  }

  /**
   * Nothing else has been opened since the write was sent, and the card is
   * still on the board: what was typed can go back where it was typed.
   */
  const free = (href: string) =>
    typing === null && details === null && !help && !menu && cardAt(href) !== null;

  function retitle(card: Card, title: string) {
    typing = null;
    keptTitle = null;
    const href = card.href;
    void run(
      () => api.edit(latest(href), { title }),
      withCard(href, (c) => ({ ...c, title, keyword: null })),
      {
        keep: () => {
          if (!free(href)) return false;
          keptTitle = title;
          typing = href;
          return true;
        },
      },
    );
    refocus();
  }

  function edit(card: Card, changes: Changes) {
    details = null;
    keptChanges = null;
    const href = card.href;
    const { due, ...rest } = changes;
    void run(
      () => api.edit(latest(href), changes),
      withCard(href, (c) => ({
        ...c,
        ...rest,
        ...(due === undefined ? {} : { due: due || null }),
      })),
      {
        keep: () => {
          if (!free(href)) return false;
          keptChanges = { href, changes };
          details = cardAt(href);
          return true;
        },
      },
    );
    refocus();
  }

  /**
   * Makes an appointment for `card`, in `calendar` where that is not the
   * list's calendar yet. The dialog stays open and shows it once it is made.
   */
  async function schedule(card: Card, event: NewAppointment, calendar: string | null) {
    if (calendar && !(await run(() => api.setCalendar(calendar)))) return false;
    const before = view?.events[card.uid]?.length ?? 0;
    if (!(await run(() => api.schedule(card, event)))) return false;
    const made = view?.events[card.uid] ?? [];
    const newest = made.length > before ? made.find((e) => e.start === event.start) : undefined;
    if (newest)
      say(t('appointmentMade', { when: eventLabel(newest, new Date(), language.current).text }));
    return true;
  }

  function unschedule(event: Appointment) {
    void run(
      () => api.unschedule(event),
      (shown) => ({
        ...shown,
        events: Object.fromEntries(
          Object.entries(shown.events).map(([uid, events]) => [
            uid,
            events.filter((e) => e.href !== event.href),
          ]),
        ),
      }),
    );
  }

  function startTyping(card: Card) {
    if (frozen || isGhost(card.href)) return;
    typing = card.href;
    keptTitle = null;
  }

  /** Closes the title field kept after a lost race, and drops what it held. */
  function dropKeptTitle() {
    typing = null;
    keptTitle = null;
    refocus();
  }

  /** A click on a card types in it; on its date and tags it opens the details. */
  function cardClick(event: MouseEvent, card: Card) {
    // A title kept after a lost race stays open until Enter or Esc.
    if (keptTitle !== null) return;
    const target = event.target as HTMLElement;
    // A link on the card is followed, and nothing else happens.
    if (target.closest('button, textarea, a')) return;
    if (target.closest('.meta')) details = cardAt(card.href);
    else startTyping(card);
  }

  // ── Sorting, and the completed ones ────────────────────────────────────

  const SORT_TEXT: Record<Sort, keyof Messages> = {
    manual: 'sortManual',
    due: 'sortDue',
    title: 'sortTitle',
    modified: 'sortModified',
  };

  function sortBy(lane: Lane, sort: Sort) {
    const { [lane.id]: _, ...others } = sorts;
    sorts = sort === 'manual' ? others : { ...others, [lane.id]: sort };
    if (view) prefs.keepSorts(view.list, sorts);
    sortMenu = null;
  }

  /** The next way to sort the cursor's lane, said aloud. */
  function cycleSort() {
    const lane = lanes[cursor.lane];
    if (!lane) return;
    const next = SORTS[(SORTS.indexOf(sortOf(sorts, lane.id)) + 1) % SORTS.length]!;
    sortBy(lane, next);
    say(`${lane.column ?? t('noColumn')}: ${t(SORT_TEXT[next])}`);
  }

  function flipDone(lane: Lane) {
    flipped = flipped.includes(lane.id)
      ? flipped.filter((id) => id !== lane.id)
      : [...flipped, lane.id];
  }

  function toggleDone() {
    showDone = !showDone;
    flipped = [];
  }

  // ── Columns ────────────────────────────────────────────────────────────

  function columnsConsider(event: CustomEvent<DndEvent<Lane>>) {
    const { info, items } = event.detail;
    if (info.trigger === TRIGGERS.DRAG_STARTED) lifted(info);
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
    if (columns.join('\n') !== view?.columns.join('\n')) {
      void run(
        () => api.setColumns(columns),
        (shown) => ({ ...shown, columns }),
      );
    } else if (stale) rebuild();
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
    if (await run(() => api.setColumns([...latestColumns(), name]))) {
      newColumn = '';
      cursor = { lane: lanes.length - 1, href: lanes.at(-1)?.cards[0]?.href ?? null };
    }
  }

  const latestColumns = () => confirmed?.columns ?? view?.columns ?? [];

  const STAGE_RULES: { rule: StageRule; name: keyof Messages; cost: keyof Messages }[] = [
    { rule: 'title', name: 'stageRuleTitle', cost: 'stageRuleTitleCost' },
    { rule: 'tags', name: 'stageRuleTags', cost: 'stageRuleTagsCost' },
  ];

  /** Switches where this list reads a card's column from; no task is rewritten. */
  function setStageRule(rule: StageRule) {
    if (!view || view.stage_rule === rule) return;
    void run(
      () => api.setStageRule(rule),
      (shown) => ({ ...shown, stage_rule: rule }),
    );
  }

  async function removeColumn(name: string) {
    if (!view || !confirm(t('confirmRemoveColumn', { name }))) return;
    await run(() => api.setColumns(latestColumns().filter((c) => c !== name)));
  }

  /** Svelte's `autofocus` only takes the focus from the body; a card holds it here. */
  function takeFocus(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  async function rename(from: string, to: string) {
    renaming = null;
    to = to.trim();
    if (to && to !== from && columnOk(to)) {
      // The lane's sort is kept under its name.
      const { [from]: sort, ...others } = sorts;
      if (await run(() => api.renameColumn(from, to))) {
        if (sort) {
          sorts = { ...others, [to]: sort };
          if (view) prefs.keepSorts(view.list, sorts);
        }
      }
    }
  }

  // ── Menu ───────────────────────────────────────────────────────────────

  function closeMenu() {
    if (!menu && sortMenu === null) return;
    menu = false;
    sortMenu = null;
    refocus();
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

  const reloadSaying = () => {
    void fetchLists();
    void reload().then((ok) => ok && say(t('reloaded')));
  };

  // ── Coming back to the board ───────────────────────────────────────────

  /** How long after a load coming back to the board does not load again, in ms. */
  const QUIET = 3000;

  /**
   * The window has the focus again, or the tab is visible again: the board
   * reloads as `r` does, without saying so — but only when nothing is in
   * progress and the last load is more than `QUIET` ago. A failure is said
   * as `r` says it, once: while the server stays away, coming back again
   * keeps the cards and says nothing more. No timer reloads a
   * board that is just looked at: one that rebuilds under the pointer is a
   * fault of its own.
   */
  function comeBack() {
    if (document.visibilityState !== 'visible' || Date.now() - loadedAt < QUIET) return;
    // A text field without a type is an add line, a column's name or the new
    // column; the filter (search) and the stage rule (radio) lose nothing.
    const field = document.activeElement?.matches('input:not([type]), textarea') ?? false;
    const busy =
      dragging ||
      field ||
      typing !== null ||
      renaming !== null ||
      details !== null ||
      help ||
      menu ||
      sortMenu !== null ||
      heading !== null ||
      pending > 0;
    if (busy) return;
    void fetchLists();
    void reload(true);
  }

  /** The pointer let go, or the window lost it: what arrived meanwhile is shown. */
  function letGoOfPointer() {
    held = false;
    if (stale && !dragging) rebuild();
  }

  /** Puts the caret into the add line of a lane. */
  function focusAdd(index: number) {
    document.querySelector<HTMLInputElement>(`[data-add="${index}"]`)?.focus();
  }

  // ── Keyboard ───────────────────────────────────────────────────────────

  function keydown(event: KeyboardEvent) {
    if (menu || sortMenu !== null) {
      if (event.key === 'Escape') closeMenu();
      return;
    }
    if (details || help) {
      if (help && event.key === 'Escape') help = false;
      return;
    }
    const target = event.target as HTMLElement;
    // The title being typed has its own keys (CardView).
    if (target.closest('.title-edit')) return;
    // A title kept after a lost race waits for Enter in its field or Esc;
    // nothing else on the board moves under it.
    if (keptTitle !== null && !target.closest('input, textarea, select')) {
      if (event.key === 'Escape') dropKeptTitle();
      return;
    }
    if (target.closest('input, textarea, select')) {
      if (event.key === 'Escape' && target === filterInput) {
        filter = '';
        filterInput.blur();
        refocus();
      } else if (event.key === 'Escape' || (event.key === 'Enter' && target === filterInput)) {
        target.blur();
        refocus();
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
      else if (!frozen) nudge(...direction);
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
      toggleDone();
    } else if (key === 'b') {
      toggleSidebar();
    } else if (key === 'Home' || key === 'End') {
      const lane = key === 'Home' ? 0 : lanes.length - 1;
      cursor = { lane, href: lanes[lane] ? (rows(lanes[lane])[0]?.href ?? null) : null };
    } else if (key === 's') {
      cycleSort();
    } else if (looking) {
      return;
    } else if (key === 'n' && event.shiftKey) {
      columnInput?.focus();
    } else if (key === 'e' && card && !isGhost(card.href)) {
      details = card;
    } else if (readOnly) {
      // The keys below write a task.
      return;
    } else if (key === 'n') {
      focusAdd(cursor.lane);
    } else if (key === 'Enter' && card) {
      startTyping(card);
    } else if ((key === 'c' || key === 'x') && card && !isGhost(card.href)) {
      void toggle(card);
    } else if ((key === 'Delete' || key === 'Backspace') && card && !isGhost(card.href)) {
      remove(card);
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

  /** A click anywhere but in an open menu closes it; one beside the open sidebar, on a phone, that. */
  function clickAway(event: MouseEvent) {
    const target = event.target as HTMLElement;
    if ((menu || sortMenu !== null) && !target.closest('.menu-anchor')) closeMenu();
  }

  /** The keys, and the text that says what they do. */
  const shortcuts: [keyof Messages | string, keyof Messages][] = [
    ['keysMove', 'kMove'],
    ['keysNudge', 'kNudge'],
    ['keysLift', 'kLift'],
    ['keysEnds', 'kEnds'],
    ['Alt + ← →', 'kColumn'],
    ['n', 'kNew'],
    ['Enter', 'kType'],
    ['e', 'kEdit'],
    ['c', 'kComplete'],
    ['keysDelete', 'kDelete'],
    ['keysFilter', 'kFilter'],
    ['s', 'kSort'],
    ['d', 'kDone'],
    ['b', 'kSidebar'],
    ['r', 'kReload'],
    ['t', 'kTheme'],
    ['Shift + n', 'kNewColumn'],
    ['F2', 'kRename'],
    ['?', 'kHelp'],
  ];
  const keys = (name: string) => (name.startsWith('keys') ? t(name as keyof Messages) : name);
</script>

<svelte:window
  onkeydowncapture={keydown}
  onclick={clickAway}
  onfocus={comeBack}
  onblur={letGoOfPointer}
  onpointerdowncapture={() => (held = true)}
  onpointerupcapture={letGoOfPointer}
  onpointercancelcapture={letGoOfPointer}
  onmouseupcapture={letGo}
  ontouchendcapture={letGo}
  onmousemove={track}
  ontouchmove={track}
  onresize={measure}
/>
<svelte:document onvisibilitychange={comeBack} />

{#snippet entry(icon: IconName, text: string, key = '')}
  <Icon name={icon} /><span>{text}</span>{#if key}<kbd>{key}</kbd>{/if}
{/snippet}

{#snippet cardView(card: Item)}
  <CardView
    {card}
    people={view?.people ?? {}}
    events={view?.events[card.uid] ?? []}
    typing={typing === card.href}
    kept={typing === card.href ? keptTitle : null}
    locked={readOnly}
    ontoggle={() => toggle(card)}
    onsave={(title) => retitle(card, title)}
    oncancel={() => {
      typing = null;
      keptTitle = null;
      refocus();
    }}
    ondetails={() => (details = cardAt(card.href))}
  />
{/snippet}

{#snippet laneView(lane: Lane, index: number)}
  {@const sort = sortOf(sorts, lane.id)}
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
      <h2 ondblclick={() => (renaming = readOnly ? null : lane.column)}>
        {lane.column ?? t('noColumn')}
      </h2>
      <span class="count">{lane.cards.length}</span>
      <span class="actions" class:pinned={sort !== 'manual' || sortMenu === lane.id}>
        {#if lane.column !== null}
          <button
            class="icon-button hover-only"
            title={t('renameKey')}
            aria-label={t('rename')}
            disabled={readOnly}
            onclick={() => (renaming = lane.column)}
          >
            <Icon name="pencil" />
          </button>
          <button
            class="icon-button hover-only"
            title={t('removeColumn')}
            aria-label={t('removeColumn')}
            onclick={() => removeColumn(lane.column!)}
          >
            <Icon name="trash" />
          </button>
        {/if}
        <span class="menu-anchor">
          <button
            class="icon-button"
            class:active={sort !== 'manual'}
            title={`${t('sort')}: ${t(SORT_TEXT[sort])}  (s)`}
            aria-label={t('sort')}
            aria-haspopup="menu"
            aria-expanded={sortMenu === lane.id}
            onclick={() => (sortMenu = sortMenu === lane.id ? null : lane.id)}
          >
            <Icon name="sort" />
          </button>
          {#if sortMenu === lane.id}
            <div class="menu glass" role="menu">
              <div class="menu-title">{t('sort')}</div>
              {#each SORTS as way (way)}
                <button
                  role="menuitemradio"
                  aria-checked={sort === way}
                  onclick={() => sortBy(lane, way)}
                >
                  <span class="tick">
                    {#if sort === way}<Icon name="check" />{/if}
                  </span>
                  <span>{t(SORT_TEXT[way])}</span>
                </button>
              {/each}
            </div>
          {/if}
        </span>
      </span>
    {/if}
  </header>
  <div class="lane-body">
    <div
      class="cards"
      data-lane={index}
      aria-label={lane.column ?? t('noColumn')}
      use:zone={{
        items: lane.cards,
        type: 'card',
        flipDurationMs: FLIP,
        zoneTabIndex: -1,
        dragDisabled: frozen || typing !== null,
        delayTouchStart: true,
        dropTargetStyle: {},
        dropTargetClasses: ['drop-target'],
      }}
      onconsider={(e) => cardsConsider(index, e)}
      onfinalize={(e) => cardsFinalize(index, e)}
    >
      {#each lane.cards as card (card.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <article
          class="card"
          class:current={cursor.href === card.href}
          class:ghost={isGhost(card.href)}
          class:shadow={card[SHADOW_ITEM_MARKER_PROPERTY_NAME as keyof Item]}
          data-href={card.href}
          animate:flip={{ duration: FLIP }}
          onclick={(e) => cardClick(e, card)}
        >
          {@render cardView(card)}
        </article>
      {/each}
    </div>
    <form
      class="add-line"
      onsubmit={(e) => {
        e.preventDefault();
        const input = e.currentTarget.elements.namedItem('title') as HTMLInputElement;
        add(lane.column, input.value);
        input.value = '';
      }}
    >
      <Icon name="plus" />
      <input
        name="title"
        data-add={index}
        placeholder={t('addCard')}
        aria-label={t('addCardIn', { column: lane.column ?? t('noColumn') })}
        autocomplete="off"
        enterkeyhint="done"
        disabled={frozen}
        onfocus={() => {
          if (cursor.lane !== index) cursor = { lane: index, href: rows(lane)[0]?.href ?? null };
        }}
      />
    </form>
    {#if lane.done.length}
      <button class="done-toggle" aria-expanded={doneShown(lane)} onclick={() => flipDone(lane)}>
        <Icon name="chevron" />
        <span>{t('completedCount', { n: lane.done.length })}</span>
      </button>
      {#if doneShown(lane)}
        <div class="cards done" data-lane={index}>
          {#each lane.done as card (card.id)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
            <article
              class="card"
              class:current={cursor.href === card.href}
              data-href={card.href}
              tabindex="0"
              onclick={(e) => cardClick(e, card)}
            >
              {@render cardView(card)}
            </article>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
{/snippet}

<div class="shell" class:with-sidebar={sidebar}>
  <header class="bar glass">
    <button
      class="icon-button"
      class:active={sidebar}
      onclick={toggleSidebar}
      title={t('listsKey')}
      aria-label={t('lists')}
      aria-expanded={sidebar}
    >
      <Icon name="sidebar" />
    </button>
    <span class="brand"><Logo /> davboard</span>
    <h1 class="list">
      <span class="dot" style:--dot={currentList?.color}></span>
      <span class="name">{listName}</span>
    </h1>
    {#if view !== null && !synced}<span class="sync">{t('syncing')}</span>{/if}
    {#if readOnly}
      <span class="read-only" title={t('readOnly')}>
        <Icon name="lock" /><span>{t('readOnly')}</span>
      </span>
    {/if}
    <span class="grow"></span>
    <label class="filter">
      <Icon name="search" />
      <input
        bind:this={filterInput}
        bind:value={filter}
        type="search"
        placeholder={t(roomy ? 'filterKey' : 'filter')}
        aria-label={t('filter')}
      />
    </label>
    <button
      class="icon-button"
      onclick={() => {
        reloadSaying();
        refocus();
      }}
      title={t('reloadKey')}
      aria-label={t('reload')}
    >
      <Icon name="reload" />
    </button>
    <div class="menu-anchor">
      <button
        class="icon-button"
        onclick={() => (menu = !menu)}
        title={t('settings')}
        aria-label={t('settings')}
        aria-haspopup="menu"
        aria-expanded={menu}
      >
        <Icon name="gear" />
      </button>
      {#if menu}
        <div class="menu glass" role="menu">
          <button role="menuitemcheckbox" aria-checked={showDone} onclick={() => pick(toggleDone)}>
            {@render entry('eye', t(showDone ? 'hideCompleted' : 'showCompleted'), 'd')}
          </button>
          <button role="menuitem" onclick={() => pick(() => (theme = toggleTheme()))}>
            {@render entry(
              theme === 'dark' ? 'sun' : 'moon',
              t(theme === 'dark' ? 'light' : 'dark'),
              't',
            )}
          </button>
          <button role="menuitem" onclick={() => pick(language.toggle)}>
            {@render entry('globe', t('language'))}
          </button>
          <button role="menuitem" onclick={() => pick(() => (help = true))}>
            {@render entry('keyboard', t('shortcuts'), '?')}
          </button>
          {#if !session.fixed}
            <hr />
            <div class="who">{who}</div>
            <button role="menuitem" class="danger" onclick={() => pick(() => void signOut())}>
              {@render entry('exit', t('signOut'))}
            </button>
          {/if}
        </div>
      {/if}
    </div>
  </header>
  {#if sidebar}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="scrim" onclick={toggleSidebar}></div>
    <Sidebar
      {lists}
      current={shownList}
      currentName={listName}
      {who}
      onpick={switchList}
      oncolour={colourList}
    />
  {/if}
  <div class="main">
    <!-- svelte-ignore a11y_no_static_element_interactions, a11y_no_noninteractive_element_interactions -->
    <main
      class="board"
      class:syncing={!synced}
      aria-busy={pending > 0}
      bind:this={boardEl}
      use:pannable
      onfocusin={focusin}
      onscroll={measure}
      onmousedown={grab}
    >
      {#if view === null}
        <p class="empty">{pending > 0 || !synced ? t('loadingList') : t('loadFailed')}</p>
      {:else}
        {#if lanes[0]}
          <section class="lane catch-all" class:current={cursor.lane === 0} data-lane-index="0">
            {@render laneView(lanes[0], 0)}
          </section>
        {/if}
        <div
          class="columns"
          use:zone={{
            items: lanes.slice(1),
            type: 'column',
            flipDurationMs: FLIP,
            zoneTabIndex: -1,
            zoneItemTabIndex: -1,
            dragDisabled: !synced || typing !== null,
            delayTouchStart: true,
            dropTargetStyle: {},
          }}
          onconsider={columnsConsider}
          onfinalize={columnsFinalize}
        >
          {#each lanes.slice(1) as lane, i (lane.id)}
            <section
              class="lane"
              class:current={cursor.lane === i + 1}
              data-lane-index={i + 1}
              animate:flip={{ duration: FLIP }}
            >
              {@render laneView(lane, i + 1)}
            </section>
          {/each}
        </div>
        <section class="lane add">
          <form
            class="add-line"
            onsubmit={(e) => {
              e.preventDefault();
              void addColumn(newColumn);
            }}
          >
            <Icon name="plus" />
            <input
              bind:this={columnInput}
              bind:value={newColumn}
              placeholder={t('newColumnKey')}
              aria-label={t('newColumn')}
              autocomplete="off"
            />
          </form>
          {#if view.suggestions.length}
            <p class="hint">{t('suggestions')}</p>
            <div class="suggestions">
              {#each view.suggestions as tag (tag)}
                <button onclick={() => addColumn(tag)} title={t('makeColumn', { tag })}>
                  {tag}
                </button>
              {/each}
            </div>
          {:else if view.columns.length === 0}
            <p class="hint">{t('columnHint')}</p>
          {/if}
          <fieldset class="stage-rule" disabled={!synced}>
            <legend>{t('stageRule')}</legend>
            {#each STAGE_RULES as choice (choice.rule)}
              <label>
                <input
                  type="radio"
                  name="stage-rule"
                  value={choice.rule}
                  checked={view.stage_rule === choice.rule}
                  onchange={() => setStageRule(choice.rule)}
                />
                <span><strong>{t(choice.name)}</strong>: {t(choice.cost)}</span>
              </label>
            {/each}
          </fieldset>
        </section>
      {/if}
    </main>
    {#if more.left}
      <button
        class="icon-button more left"
        tabindex="-1"
        title={t('scrollLeft')}
        aria-label={t('scrollLeft')}
        onclick={() => step(-1)}
      >
        <Icon name="chevron" />
      </button>
    {/if}
    {#if more.right}
      <button
        class="icon-button more right"
        tabindex="-1"
        title={t('scrollRight')}
        aria-label={t('scrollRight')}
        onclick={() => step(1)}
      >
        <Icon name="chevron" />
      </button>
    {/if}
  </div>
</div>

<div aria-live="polite">
  {#if toast}
    <div class="toast glass {toast.kind}" role={toast.kind === 'error' ? 'alert' : 'status'}>
      {toast.text}
    </div>
  {:else if hidden > 0}
    <div class="toast glass quiet">{t('hiddenFilter', { n: hidden })}</div>
  {/if}
</div>

{#if details}
  <CardDialog
    card={details}
    {knownTags}
    people={view?.people ?? {}}
    events={view?.events[details.uid] ?? []}
    calendar={view?.calendar ?? null}
    {readOnly}
    kept={keptChanges?.href === details.href ? keptChanges.changes : null}
    onedit={edit}
    ondelete={remove}
    onschedule={schedule}
    onunschedule={unschedule}
    onclose={() => {
      details = null;
      keptChanges = null;
      refocus();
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
