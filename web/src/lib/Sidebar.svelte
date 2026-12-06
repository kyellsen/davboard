<script lang="ts">
  import { tick } from 'svelte';
  import type { TaskList } from './api';
  import { t } from './i18n.svelte';
  import Icon from './Icon.svelte';
  import type { Messages } from './messages';

  // The account's task lists, one click apart. The list that is shown is
  // marked; the others open at once on their last picture. A list's dot
  // opens the colours it can be given: the colour is the list's on the
  // server, which every client that shows list colours reads.

  type Props = {
    /** Null until the account has answered; then the current list alone is shown. */
    lists: TaskList[] | null;
    /** The path of the list the board shows. */
    current: string;
    currentName: string;
    /** Who is signed in, and where; empty for an account from the environment. */
    who: string;
    onpick: (list: TaskList) => void;
    /** Gives `list` the colour `color`, `#rrggbb`. */
    oncolour: (list: TaskList, color: string) => void;
  };
  let { lists, current, currentName, who, onpick, oncolour }: Props = $props();

  const same = (a: string, b: string) => a.replace(/\/+$/, '') === b.replace(/\/+$/, '');
  const shown = $derived(lists ?? [{ href: current, name: currentName, color: null }]);

  /** The colours on offer, each a token of tokens.css, and the name it is called by. */
  const PALETTE: [string, keyof Messages][] = [
    ['red', 'colourRed'],
    ['orange', 'colourOrange'],
    ['ochre', 'colourOchre'],
    ['green', 'colourGreen'],
    ['teal', 'colourTeal'],
    ['blue', 'colourBlue'],
    ['indigo', 'colourIndigo'],
    ['purple', 'colourPurple'],
    ['pink', 'colourPink'],
    ['brown', 'colourBrown'],
  ];
  /** A colour's value as the server is to keep it: the token's, read from the page. */
  const valueOf = (name: string) =>
    getComputedStyle(document.documentElement)
      .getPropertyValue(`--palette-${name}`)
      .trim()
      .toLowerCase();

  /** The list whose colours are open. */
  let palette = $state<string | null>(null);

  /** Opens the colours of `list` with the focus on its own, or closes them. */
  function toggle(list: TaskList) {
    palette = palette === list.href ? null : list.href;
    if (palette === null) return;
    void tick().then(() => {
      const swatches = [...document.querySelectorAll<HTMLElement>('.palette .swatch')];
      (swatches.find((s) => s.getAttribute('aria-pressed') === 'true') ?? swatches[0])?.focus();
    });
  }

  /** Closes the colours, and puts the focus back on the dot that opened them. */
  function close() {
    const href = palette;
    palette = null;
    if (href === null) return;
    void tick().then(() =>
      document.querySelector<HTMLElement>(`[data-colour-of="${CSS.escape(href)}"]`)?.focus(),
    );
  }

  function choose(list: TaskList, color: string) {
    close();
    if (color !== list.color) oncolour(list, color);
  }

  /** Esc closes the colours; the arrows go from one to the next. */
  function keydown(event: KeyboardEvent) {
    const swatches = [
      ...(event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('.swatch'),
    ];
    const at = swatches.indexOf(document.activeElement as HTMLElement);
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (event.key === 'Escape') close();
    else if (step) swatches[(at + step + swatches.length) % swatches.length]?.focus();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  /** A click beside the open colours closes them. */
  function clickAway(event: MouseEvent) {
    const target = event.target as HTMLElement;
    if (palette !== null && !target.closest('.palette, .dot-button')) palette = null;
  }
</script>

<svelte:window onclick={clickAway} />

<aside class="sidebar glass" aria-label={t('lists')}>
  <h2>{t('lists')}</h2>
  <nav>
    {#each shown as list (list.href)}
      <div class="list-row" class:current={same(list.href, current)}>
        {#if lists !== null && !list.read_only}
          <button
            class="dot-button"
            data-colour-of={list.href}
            title={t('listColour', { list: list.name })}
            aria-label={t('listColour', { list: list.name })}
            aria-expanded={palette === list.href}
            onclick={() => toggle(list)}
          >
            <span class="dot" style:--dot={list.color}></span>
          </button>
        {:else}
          <span class="dot-place"><span class="dot" style:--dot={list.color}></span></span>
        {/if}
        <button
          class="pick"
          aria-current={same(list.href, current) ? 'page' : undefined}
          onclick={() => onpick(list)}
        >
          <span class="name">{list.name}</span>
          {#if list.read_only}
            <span class="lock" role="img" title={t('readOnly')} aria-label={t('readOnly')}>
              <Icon name="lock" />
            </span>
          {/if}
        </button>
      </div>
      {#if palette === list.href}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class="palette"
          role="group"
          aria-label={t('listColour', { list: list.name })}
          onkeydown={keydown}
        >
          {#each PALETTE as [name, label] (name)}
            {@const value = valueOf(name)}
            <button
              class="swatch"
              style:--swatch={`var(--palette-${name})`}
              title={t(label)}
              aria-label={t(label)}
              aria-pressed={value === list.color}
              onclick={() => choose(list, value)}
            >
              {#if value === list.color}<Icon name="check" />{/if}
            </button>
          {/each}
        </div>
      {/if}
    {/each}
  </nav>
  {#if who}<div class="who" title={who}>{who}</div>{/if}
</aside>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    width: var(--sidebar-width);
    margin: var(--edge) 0 var(--edge) var(--edge);
    padding: 0.6rem 0.6rem 0.7rem;
    border-radius: var(--radius-pane);
    background: var(--glass-strong);
  }
  h2 {
    margin: 0;
    padding: 0.3rem 0.6rem;
    color: var(--muted);
    font-size: 0.76rem;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }
  nav {
    display: grid;
    flex: 1;
    align-content: start;
    gap: 0.15rem;
    overflow-y: auto;
  }
  .list-row {
    display: flex;
    align-items: center;
    min-height: var(--control);
    border-radius: var(--radius-control);
  }
  .list-row:hover {
    background: var(--chip);
  }
  .list-row.current {
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 650;
  }
  /* The dot, and the room around it a finger needs to hit it. */
  .dot-button,
  .dot-place {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--control-small);
    height: var(--control-small);
  }
  .dot-button {
    padding: 0;
    border-color: transparent;
    border-radius: 50%;
    background: none;
  }
  .dot-button:hover:not(:disabled),
  .dot-button[aria-expanded='true'] {
    background: var(--chip);
  }
  .pick {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 0.7rem;
    min-width: 0;
    align-self: stretch;
    /* The dot's button and this padding keep the name where it stood
       before the dot was a button. */
    padding: 0.35rem 0.6rem 0.35rem 0.1rem;
    border-color: transparent;
    background: none;
    color: inherit;
    font-weight: inherit;
    text-align: left;
  }
  .pick:hover:not(:disabled) {
    background: none;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .lock {
    display: grid;
    flex: none;
    margin-left: auto;
    color: var(--muted);
    --icon: 0.95rem;
  }
  .palette {
    display: grid;
    grid-template-columns: repeat(5, var(--control-small));
    justify-content: center;
    gap: 0.35rem;
    padding: 0.4rem 0.2rem 0.5rem;
  }
  .swatch {
    display: grid;
    place-items: center;
    width: var(--control-small);
    height: var(--control-small);
    padding: 0;
    border: 2px solid transparent;
    border-radius: 50%;
    background: var(--swatch);
    color: var(--on-palette);
    --icon: 1rem;
  }
  .swatch:hover:not(:disabled) {
    background: var(--swatch);
    border-color: var(--card);
    box-shadow: 0 0 0 2px var(--swatch);
  }
  .swatch[aria-pressed='true'] {
    border-color: var(--card);
    box-shadow: 0 0 0 2px var(--text);
  }
  .who {
    overflow: hidden;
    padding: 0.5rem 0.6rem 0;
    border-top: 1px solid var(--line);
    color: var(--muted);
    font-size: 0.8rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
