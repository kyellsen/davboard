<script lang="ts">
  import type { Card } from './api';
  import { label } from './due';
  import { language, t } from './i18n.svelte';
  import { labels } from './lanes';

  type Props = { card: Card; ontoggle: () => void };
  let { card, ontoggle }: Props = $props();

  const due = $derived(label(card.due, new Date(), language.current));
  const rest = $derived(
    card.keyword
      ? card.title.slice(card.title.indexOf(card.keyword) + card.keyword.length)
      : card.title,
  );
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
></button>
<div class="body" class:done={card.completed}>
  <div class="title">
    {#if card.keyword}<span class="keyword">{card.keyword}</span>{/if}{rest}
  </div>
  {#if card.note}
    <div class="note">{card.note.split('\n')[0]}</div>
  {/if}
  {#if due || labels(card).length}
    <div class="meta">
      {#if due}<span class="due {card.completed ? 'later' : due.state}">{due.text}</span>{/if}
      {#each labels(card) as tag (tag)}<span class="tag">{tag}</span>{/each}
    </div>
  {/if}
</div>

<style>
  .check {
    flex: none;
    width: 1.05rem;
    height: 1.05rem;
    margin-top: 0.15rem;
    padding: 0;
    border: 1.5px solid var(--muted);
    border-radius: 50%;
    background: none;
    cursor: pointer;
  }
  .check:hover {
    border-color: var(--accent);
  }
  .check.done {
    border-color: var(--accent);
    background: var(--accent);
  }
  .body {
    min-width: 0;
    flex: 1;
  }
  .body.done .title {
    color: var(--muted);
    text-decoration: line-through;
  }
  .title {
    overflow-wrap: anywhere;
    line-height: 1.35;
  }
  .keyword {
    margin-right: 0.15em;
    color: var(--muted);
    font-size: 0.72em;
    font-weight: 600;
    letter-spacing: 0.05em;
  }
  .note {
    overflow: hidden;
    margin-top: 0.15rem;
    color: var(--muted);
    font-size: 0.85em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    margin-top: 0.4rem;
    font-size: 0.78em;
  }
  .due,
  .tag {
    padding: 0.05rem 0.4rem;
    border-radius: 999px;
    background: var(--chip);
    color: var(--muted);
  }
  .due.today {
    color: var(--today);
  }
  .due.overdue {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    color: var(--danger);
  }
</style>
