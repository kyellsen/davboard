<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Card, Changes } from './api';
  import { fromFields, toFields } from './due';
  import { t } from './i18n.svelte';

  type Props = {
    card: Card;
    knownTags: string[];
    onedit: (card: Card, changes: Changes) => void;
    ondelete: (card: Card) => void;
    onclose: () => void;
  };
  let { card, knownTags, onedit, ondelete, onclose }: Props = $props();

  // The form starts from the card as it was opened and is compared with it on
  // save, so only what the user changed is written.
  const initial = untrack(() => ({
    title: card.title,
    note: card.note,
    tags: card.tags.join(', '),
    ...toFields(card.due),
    completed: card.completed,
  }));
  let form = $state({ ...initial });
  let element: HTMLDialogElement;

  onMount(() => element.showModal());

  const tagList = (text: string) =>
    text
      .split(',')
      .map((t) => t.trim())
      .filter(Boolean);

  function save(event: SubmitEvent) {
    event.preventDefault();
    const due = fromFields(form);
    const changes: Changes = {};
    if (form.title !== initial.title) changes.title = form.title;
    if (form.note !== initial.note) changes.note = form.note;
    if (form.tags !== initial.tags) changes.tags = tagList(form.tags);
    if (form.date !== initial.date || form.time !== initial.time) changes.due = due;
    if (form.completed !== initial.completed) changes.completed = form.completed;
    if (Object.keys(changes).length) onedit(card, changes);
    else onclose();
  }

  /** The day `days` from today, as the date field wants it. */
  function inDays(days: number): string {
    const day = new Date();
    day.setDate(day.getDate() + days);
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
  }
  const quick = [
    ['today', 0],
    ['tomorrow', 1],
    ['nextWeek', 7],
  ] as const;

  function keydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey))
      element.querySelector('form')?.requestSubmit();
  }
</script>

<dialog bind:this={element} {onclose} onkeydown={keydown}>
  <form onsubmit={save}>
    <h2>{t('editTask')}</h2>
    <label>
      {t('title')}
      <!-- svelte-ignore a11y_autofocus -->
      <input bind:value={form.title} required autofocus autocomplete="off" />
    </label>
    <label>
      {t('note')}
      <textarea bind:value={form.note} rows="4"></textarea>
    </label>
    <div class="row">
      <label>
        {t('due')}
        <input type="date" bind:value={form.date} />
      </label>
      <label>
        {t('time')}
        <input type="time" bind:value={form.time} disabled={!form.date} />
      </label>
    </div>
    <div class="quick">
      {#each quick as [name, days] (name)}
        <button type="button" onclick={() => (form.date = inDays(days))}>{t(name)}</button>
      {/each}
      {#if form.date}
        <button type="button" onclick={() => ((form.date = ''), (form.time = ''))}>
          {t('noDate')}
        </button>
      {/if}
    </div>
    <label>
      {t('tags')}
      <input
        bind:value={form.tags}
        placeholder={t('tagsPlaceholder')}
        list="known-tags"
        autocomplete="off"
      />
    </label>
    <datalist id="known-tags">
      {#each knownTags as tag (tag)}<option value={tag}></option>{/each}
    </datalist>
    <label class="inline">
      <input type="checkbox" bind:checked={form.completed} />
      {t('done')}
    </label>
    <footer>
      <button type="button" class="danger" onclick={() => ondelete(card)}>{t('delete')}</button>
      <span class="spacer"></span>
      <button type="button" onclick={() => element.close()}>{t('cancel')}</button>
      <button type="submit" class="primary" title="Ctrl+Enter">{t('save')}</button>
    </footer>
  </form>
</dialog>

<style>
  form {
    display: grid;
    gap: 0.8rem;
    width: min(32rem, 86vw);
  }
  h2 {
    margin: 0;
    font-size: 1.05rem;
    font-weight: 600;
  }
  label {
    display: grid;
    gap: 0.25rem;
    color: var(--muted);
    font-size: 0.82rem;
  }
  label.inline {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    color: var(--text);
    font-size: 0.92rem;
  }
  .row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.8rem;
  }
  .quick {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin-top: -0.3rem;
  }
  .quick button {
    padding: 0.2rem 0.75rem;
    border-radius: var(--radius-pill);
    font-size: 0.86rem;
  }
  textarea {
    resize: vertical;
  }
  footer {
    display: flex;
    gap: 0.5rem;
    margin-top: 0.3rem;
  }
  .spacer {
    flex: 1;
  }
</style>
