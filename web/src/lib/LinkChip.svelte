<script lang="ts">
  // A link as a small chip: to a page, a new mail, a call, one mail in the
  // mail program, a place on the map. What the click does is the browser's
  // and the system's business — the chip is an ordinary link.
  import Icon, { type IconName } from './Icon.svelte';
  import type { LinkKind } from './links';

  type Props = {
    kind: LinkKind;
    href: string;
    /** What stands beside the icon; without it the chip is the icon alone. */
    text?: string;
    /** What the pointer is told, and a screen reader instead of the icon. */
    title: string;
    /** In a dialog the chip is on the way of the Tab key; on a card it is not. */
    tab?: boolean;
  };
  let { kind, href, text = '', title, tab = false }: Props = $props();

  const ICONS: Record<LinkKind, IconName> = {
    web: 'link',
    mail: 'mail',
    phone: 'phone',
    message: 'mail',
    place: 'pin',
  };
  // A page opens beside the board; the rest is handed to another program.
  const outside = $derived(href.startsWith('http'));
  /** A press on a link starts no drag of the card around it. */
  const hold = (event: Event) => event.stopPropagation();
</script>

<a
  class="chip"
  class:bare={!text}
  {href}
  {title}
  aria-label={title}
  target={outside ? '_blank' : undefined}
  rel="noopener noreferrer"
  draggable="false"
  tabindex={tab ? 0 : -1}
  onmousedown={hold}
  ontouchstart={hold}
>
  <Icon name={ICONS[kind]} />{#if text}<span>{text}</span>{/if}
</a>

<style>
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    max-width: 100%;
    padding: 0.12rem 0.5rem;
    border-radius: var(--radius-pill);
    background: var(--accent-soft);
    color: var(--accent-strong);
    text-decoration: none;
    --icon: 1em;
  }
  .chip.bare {
    padding: 0.12rem 0.4rem;
  }
  .chip span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip:hover {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
  }
</style>
