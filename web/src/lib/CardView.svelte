<script lang="ts">
  import type { Card } from './api';
  import { label } from './due';
  import { language, t } from './i18n.svelte';
  import Icon from './Icon.svelte';
  import { labels } from './lanes';

  type Props = {
    card: Card;
    /** The title is being typed in place. */
    typing: boolean;
    ontoggle: () => void;
    /** The typing ended with a title to keep. */
    onsave: (title: string) => void;
    /** The typing ended and nothing is kept. */
    oncancel: () => void;
    /** Open the dialog with everything else: note, due date, tags. */
    ondetails: () => void;
  };
  let { card, typing, ontoggle, onsave, oncancel, ondetails }: Props = $props();

  const due = $derived(label(card.due, new Date(), language.current));
  /**
   * The keyword is not repeated in front of the title: in a column it is what
   * the column head says, and elsewhere the tags carry it (stage rule 1). Only
   * a keyword no tag carries yet is shown. Typing shows the whole title.
   */
  const keyword = $derived(
    card.keyword &&
      card.keyword !== card.column?.toUpperCase() &&
      !labels(card).some((tag) => tag.toUpperCase() === card.keyword)
      ? card.keyword
      : null,
  );
  const rest = $derived(
    card.keyword
      ? card.title.slice(card.title.indexOf(card.keyword) + card.keyword.length).trimStart()
      : card.title,
  );

  /** Esc was pressed: the blur that follows keeps nothing. */
  let dropped = false;

  /** Takes the focus, puts the caret at the end and grows with the text. */
  function field(node: HTMLTextAreaElement) {
    const fit = () => {
      node.style.height = 'auto';
      node.style.height = `${node.scrollHeight}px`;
    };
    dropped = false;
    fit();
    node.focus();
    node.setSelectionRange(node.value.length, node.value.length);
    node.addEventListener('input', fit);
    return { destroy: () => node.removeEventListener('input', fit) };
  }

  function keydown(event: KeyboardEvent & { currentTarget: HTMLTextAreaElement }) {
    if (event.key === 'Enter') {
      // A title is one line; Enter keeps it.
      event.preventDefault();
      event.currentTarget.blur();
    } else if (event.key === 'Escape') {
      dropped = true;
      oncancel();
    }
  }

  function blur(event: FocusEvent & { currentTarget: HTMLTextAreaElement }) {
    if (dropped) return;
    const title = event.currentTarget.value.replace(/\s+/g, ' ').trim();
    if (title && title !== card.title) onsave(title);
    else oncancel();
  }
</script>

<button
  class="check"
  class:done={card.completed}
  tabindex="-1"
  title={t(card.completed ? 'reopenKey' : 'completeKey')}
  aria-label={t(card.completed ? 'reopen' : 'complete')}
  onclick={(e) => {
    e.stopPropagation();
    ontoggle();
  }}
>
  <Icon name="check" />
</button>
<div class="body" class:done={card.completed}>
  {#if typing}
    <textarea
      class="title-edit"
      rows="1"
      value={card.title}
      aria-label={t('title')}
      use:field
      onkeydown={keydown}
      onblur={blur}></textarea>
  {:else}
    <div class="title">
      {#if keyword}<span class="keyword">{keyword}</span>{/if}{rest}
    </div>
  {/if}
  {#if card.note}
    <div class="note">{card.note.split('\n')[0]}</div>
  {/if}
  {#if due || labels(card).length}
    <div class="meta">
      {#if due}
        <span class="due {card.completed ? 'later' : due.state}">
          <Icon name="calendar" />{due.text}
        </span>
      {/if}
      {#each labels(card) as tag (tag)}<span class="tag">{tag}</span>{/each}
    </div>
  {/if}
</div>
<button
  class="details"
  tabindex="-1"
  title={t('detailsKey')}
  aria-label={t('details')}
  onclick={(e) => {
    e.stopPropagation();
    ondetails();
  }}
>
  <Icon name="more" />
</button>

<style>
  .check {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--check);
    height: var(--check);
    margin-top: 0.05rem;
    padding: 0;
    border: 2px solid var(--check-line);
    border-radius: 50%;
    background: none;
    color: transparent;
    --icon: calc(var(--check) * 0.62);
  }
  .check:hover:not(:disabled) {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent);
  }
  .check.done {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--on-accent);
  }
  .check.done:hover:not(:disabled) {
    background: var(--accent);
    color: var(--on-accent);
  }
  .body {
    min-width: 0;
    flex: 1;
  }
  .body.done .title {
    color: var(--muted);
    text-decoration: line-through;
  }
  .title,
  .title-edit {
    overflow-wrap: anywhere;
    line-height: 1.4;
  }
  .title {
    cursor: text;
  }
  .title-edit {
    display: block;
    overflow: hidden;
    margin: -0.2rem -0.35rem;
    padding: 0.2rem 0.35rem;
    width: calc(100% + 0.7rem);
    border-radius: calc(var(--radius-control) - 3px);
    background: var(--field);
    resize: none;
  }
  /* A small label in front of the title. An inline block, so that the line
     through a completed title passes it by instead of crossing it at a height
     of its own. */
  .keyword {
    display: inline-block;
    margin-right: 0.4em;
    padding: 0 0.4em;
    border-radius: 0.3em;
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-size: 0.72em;
    font-weight: 650;
    letter-spacing: 0.04em;
    line-height: 1.6;
    vertical-align: 0.1em;
  }
  .note {
    overflow: hidden;
    margin-top: 0.2rem;
    color: var(--muted);
    font-size: 0.86em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    margin-top: 0.5rem;
    font-size: 0.8em;
    cursor: pointer;
  }
  .due,
  .tag {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    padding: 0.12rem 0.5rem;
    border-radius: var(--radius-pill);
    background: var(--chip);
    color: var(--chip-text);
    --icon: 1em;
  }
  .due.today {
    background: color-mix(in srgb, var(--today) 16%, transparent);
    color: var(--today);
  }
  .due.overdue {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    color: var(--danger);
  }
  .details {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--control-small);
    height: var(--control-small);
    margin: -0.25rem -0.35rem 0 0;
    padding: 0;
    border-color: transparent;
    border-radius: 50%;
    background: none;
    color: var(--muted);
    opacity: 0;
  }
  .details:hover:not(:disabled) {
    background: var(--chip);
    color: var(--text);
  }
  :global(.card:hover) > .details,
  :global(.card.current) > .details,
  .details:focus-visible {
    opacity: 1;
  }
  /* A finger cannot hover: the way to the details is always there. */
  @media (pointer: coarse) {
    .details {
      opacity: 1;
    }
  }
</style>
