<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Card, Changes, NewCard } from './api';
  import { fromFields, toFields } from './due';
  import { t } from './i18n.svelte';

  type Props = {
    /** The card to edit; null creates one in `column`. */
    card: Card | null;
    column: string | null;
    knownTags: string[];
    oncreate: (card: NewCard) => void;
    onedit: (card: Card, changes: Changes) => void;
    ondelete: (card: Card) => void;
    onclose: () => void;
  };
  let { card, column, knownTags, oncreate, onedit, ondelete, onclose }: Props = $props();

  // The form starts from the card as it was opened and is compared with it on
  // save, so only what the user changed is written.
  const initial = untrack(() => ({
    title: card?.title ?? '',
    note: card?.note ?? '',
    tags: (card?.tags ?? []).join(', '),
    ...toFields(card?.due ?? null),
    completed: card?.completed ?? false,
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
    if (!card) {
      oncreate({ title: form.title, note: form.note, due, tags: tagList(form.tags), column });
      return;
    }
    const changes: Changes = {};
    if (form.title !== initial.title) changes.title = form.title;
    if (form.note !== initial.note) changes.note = form.note;
    if (form.tags !== initial.tags) changes.tags = tagList(form.tags);
    if (form.date !== initial.date || form.time !== initial.time) changes.due = due;
    if (form.completed !== initial.completed) changes.completed = form.completed;
    if (Object.keys(changes).length) onedit(card, changes);
    else onclose();
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey))
      element.querySelector('form')?.requestSubmit();
  }
</script>

<dialog bind:this={element} {onclose} onkeydown={keydown}>
  <form onsubmit={save}>
    <h2>{card ? t('editTask') : column ? t('newTaskIn', { column }) : t('newCard')}</h2>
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
    {#if card}
      <label class="inline">
        <input type="checkbox" bind:checked={form.completed} />
        {t('done')}
      </label>
    {/if}
    <footer>
      {#if card}
        <button type="button" class="danger" onclick={() => ondelete(card)}>{t('delete')}</button>
      {/if}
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
    width: min(30rem, 86vw);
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
