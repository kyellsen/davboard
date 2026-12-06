<script lang="ts">
  import type { TaskList } from './api';
  import { t } from './i18n.svelte';
  import Icon from './Icon.svelte';
  import Logo from './Logo.svelte';

  // The account's task lists, one click apart. The list that is shown is
  // marked; the others open at once on their last picture.

  type Props = {
    /** Null until the account has answered; then the current list alone is shown. */
    lists: TaskList[] | null;
    /** The path of the list the board shows. */
    current: string;
    currentName: string;
    /** Who is signed in, and where; empty for an account from the environment. */
    who: string;
    onpick: (list: TaskList) => void;
  };
  let { lists, current, currentName, who, onpick }: Props = $props();

  const same = (a: string, b: string) => a.replace(/\/+$/, '') === b.replace(/\/+$/, '');
  const shown = $derived(lists ?? [{ href: current, name: currentName, color: null }]);
</script>

<aside class="sidebar glass" aria-label={t('lists')}>
  <div class="brand"><Logo /> davboard</div>
  <h2>{t('lists')}</h2>
  <nav>
    {#each shown as list (list.href)}
      <button
        class="list-row"
        class:current={same(list.href, current)}
        aria-current={same(list.href, current) ? 'page' : undefined}
        onclick={() => onpick(list)}
      >
        <span class="dot" style:--dot={list.color}></span>
        <span class="name">{list.name}</span>
        {#if list.read_only}
          <span class="lock" role="img" title={t('readOnly')} aria-label={t('readOnly')}>
            <Icon name="lock" />
          </span>
        {/if}
      </button>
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
    padding: 0.9rem 0.6rem 0.7rem;
    border-radius: var(--radius-pane);
    background: var(--glass-strong);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    padding: 0 0.55rem 0.7rem;
    font-size: 1.1rem;
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .brand :global(svg) {
    width: 1.5rem;
    height: 1.5rem;
    color: var(--accent);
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
    gap: 0.7rem;
    min-height: var(--control);
    padding: 0.35rem 0.6rem;
    border-color: transparent;
    border-radius: var(--radius-control);
    background: none;
    text-align: left;
  }
  .list-row:hover:not(:disabled) {
    background: var(--chip);
  }
  .list-row.current {
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 650;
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
