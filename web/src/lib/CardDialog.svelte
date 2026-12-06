<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import {
    api,
    type Appointment,
    type Card,
    type Changes,
    type ContactRef,
    type NewAppointment,
    type Person,
    type TaskList,
  } from './api';
  import { noteChips, personChips } from './chips';
  import { fromFields, label as dueLabel, toFields } from './due';
  import { label as eventLabel } from './events';
  import { explain, language, t } from './i18n.svelte';
  import Icon from './Icon.svelte';
  import LinkChip from './LinkChip.svelte';

  type Props = {
    card: Card;
    knownTags: string[];
    /** The contacts the board's cards link to, by the address of the link. */
    people: Record<string, Person>;
    /** The appointments made from this card, the earliest first. */
    events: Appointment[];
    /** The calendar this list's appointments are made in, if one is chosen. */
    calendar: string | null;
    /** The account may only read the list: the task is shown and not changed. */
    readOnly?: boolean;
    /**
     * What was typed here and lost a race: laid over the card as it is now,
     * so that Save sends what still differs from that and nothing else.
     */
    kept?: Changes | null;
    onedit: (card: Card, changes: Changes) => void;
    ondelete: (card: Card) => void;
    onclose: () => void;
    /** Makes an appointment; `calendar` is the one to choose first, where it changes. */
    onschedule: (card: Card, event: NewAppointment, calendar: string | null) => Promise<boolean>;
    onunschedule: (event: Appointment) => void;
  };
  let {
    card,
    knownTags,
    people,
    events,
    calendar,
    readOnly = false,
    kept = null,
    onedit,
    ondelete,
    onclose,
    onschedule,
    onunschedule,
  }: Props = $props();

  // The form starts from the card as it was opened and is compared with it on
  // save, so only what the user changed is written.
  const initial = untrack(() => ({
    title: card.title,
    note: card.note,
    tags: card.tags.join(', '),
    ...toFields(card.due),
    completed: card.completed,
  }));
  const draft = untrack(() => kept);
  let form = $state({
    ...initial,
    ...(draft?.title === undefined ? {} : { title: draft.title }),
    ...(draft?.note === undefined ? {} : { note: draft.note }),
    ...(draft?.tags === undefined ? {} : { tags: draft.tags.join(', ') }),
    ...(draft?.due === undefined ? {} : toFields(draft.due || null)),
    ...(draft?.completed === undefined ? {} : { completed: draft.completed }),
  });
  /** What the fields that were typed in hold now, beside the sentence that the task changed. */
  const heldNow = untrack(() => {
    if (!draft) return [];
    const none = '–';
    const now: [keyof Changes, string, string][] = [
      ['title', t('title'), card.title],
      ['note', t('note'), card.note || none],
      ['due', t('due'), dueLabel(card.due, new Date(), language.current)?.text ?? none],
      ['tags', t('tags'), card.tags.join(', ') || none],
      ['contacts', t('contacts'), card.contacts.map((c) => c.name).join(', ') || none],
      ['completed', t('done'), card.completed ? '✓' : none],
    ];
    return now.filter(([key]) => draft[key] !== undefined).map(([, name, value]) => [name, value]);
  });
  let element: HTMLDialogElement;

  onMount(() => element.showModal());

  const tagList = (text: string) =>
    text
      .split(',')
      .map((t) => t.trim())
      .filter(Boolean);

  // ── Contacts ───────────────────────────────────────────────────────────
  // Linked and unlinked here, written with Save like everything else of the
  // form. The address book itself is only read.

  const linkedAtOpen = untrack(() => JSON.stringify(card.contacts));
  let contacts = $state<ContactRef[]>(
    untrack(() => (kept?.contacts ?? card.contacts).map((c) => ({ ...c }))),
  );
  /** The people picked in this dialog: the board does not know them yet. */
  let picked = $state<Record<string, Person>>({});
  const personOf = (contact: ContactRef) => people[contact.href] ?? picked[contact.href];

  // A button that is pressed and then gone would leave the focus on the page
  // behind the dialog, where Ctrl+Enter and Esc reach nothing: it is handed on.
  let searchField = $state<HTMLInputElement>();
  let planButton = $state<HTMLButtonElement>();
  const focusOn = (element: () => HTMLElement | undefined) =>
    void tick().then(() => element()?.focus());

  function unlink(index: number) {
    contacts.splice(index, 1);
    focusOn(() => searchField);
  }

  let query = $state('');
  let found = $state<Person[] | null>(null);
  let searchProblem = $state('');
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let asked = 0;

  /** Asks the address books a moment after the last letter. */
  function search() {
    clearTimeout(searchTimer);
    searchProblem = '';
    const text = query.trim();
    const mine = ++asked;
    if (text.length < 2) {
      found = null;
      return;
    }
    searchTimer = setTimeout(async () => {
      try {
        const answer = await api.searchContacts(text);
        // An answer that was overtaken by another letter is dropped.
        if (mine === asked)
          found = answer.contacts.filter((p) => !contacts.some((c) => c.href === p.href));
      } catch (error) {
        if (mine === asked) {
          found = null;
          searchProblem = explain(error);
        }
      }
    }, 250);
  }

  function link(person: Person) {
    picked[person.href] = person;
    contacts.push({ name: person.name, href: person.href });
    query = '';
    found = null;
    asked += 1;
  }

  function searchKey(event: KeyboardEvent) {
    // Enter picks the first one found; it never saves the form from here.
    if (event.key !== 'Enter') return;
    event.preventDefault();
    const first = found?.[0];
    if (first) link(first);
  }

  // ── Appointments ───────────────────────────────────────────────────────
  // Made at once, in the calendar: an appointment is an entry of its own and
  // no part of the task, so it does not wait for Save.

  const now = new Date();
  const whenOf = (event: Appointment) => eventLabel(event, now, language.current).text;

  let planning = $state(false);
  let busy = $state(false);
  let plan = $state({ date: '', from: '', until: '', place: '', calendar: '' });
  let calendars = $state<TaskList[] | null>(null);
  let calendarProblem = $state('');
  const same = (a: string | null, b: string | null) =>
    (a ?? '').replace(/\/+$/, '') === (b ?? '').replace(/\/+$/, '');

  let planForm = $state<HTMLElement>();

  async function startPlanning() {
    planning = true;
    // The form opens at the foot of a long dialog: bring it into view.
    void tick().then(() => planForm?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }));
    plan.calendar = calendar ?? '';
    // Where the first contact lives is where most appointments are.
    if (!plan.place) plan.place = contacts.map(personOf).find(Boolean)?.addresses[0] ?? '';
    if (calendars) return;
    try {
      calendars = (await api.calendars()).calendars;
      const only = calendars.length === 1 ? calendars[0] : undefined;
      if (!plan.calendar && only) plan.calendar = only.href;
    } catch (error) {
      calendarProblem = explain(error);
    }
  }

  async function createAppointment() {
    if (!plan.date || !plan.calendar || busy) return;
    const start = fromFields({ date: plan.date, time: plan.from });
    const end = plan.from && plan.until ? fromFields({ date: plan.date, time: plan.until }) : '';
    busy = true;
    const made = await onschedule(
      card,
      { start, end, location: plan.place },
      same(plan.calendar, calendar) ? null : plan.calendar,
    );
    busy = false;
    if (made) {
      planning = false;
      plan = { ...plan, date: '', from: '', until: '' };
      focusOn(() => planButton);
    }
  }

  function planKey(event: KeyboardEvent) {
    // Enter in the appointment's fields makes the appointment, not the save.
    if (event.key !== 'Enter' || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    void createAppointment();
  }

  function save(event: SubmitEvent) {
    event.preventDefault();
    if (readOnly) return onclose();
    const due = fromFields(form);
    const changes: Changes = {};
    if (form.title !== initial.title) changes.title = form.title;
    if (form.note !== initial.note) changes.note = form.note;
    if (form.tags !== initial.tags) changes.tags = tagList(form.tags);
    if (form.date !== initial.date || form.time !== initial.time) changes.due = due;
    if (form.completed !== initial.completed) changes.completed = form.completed;
    if (JSON.stringify(contacts) !== linkedAtOpen) changes.contacts = $state.snapshot(contacts);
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
    {#if readOnly}<p class="hint">{t('readOnly')}</p>{/if}
    {#if heldNow.length}
      <div class="kept" role="alert">
        <p>{t('keptChanges')}</p>
        <dl>
          {#each heldNow as [name, value] (name)}<dt>{name}</dt>
            <dd>{value}</dd>{/each}
        </dl>
      </div>
    {/if}
    <label>
      {t('title')}
      <!-- svelte-ignore a11y_autofocus -->
      <input bind:value={form.title} required autofocus autocomplete="off" disabled={readOnly} />
    </label>
    <label>
      {t('note')}
      <textarea bind:value={form.note} rows="4" disabled={readOnly}></textarea>
    </label>
    {#if noteChips(form.note).length}
      <div class="chips" aria-label={t('links')}>
        {#each noteChips(form.note) as chip (chip.href)}
          <LinkChip kind={chip.kind} href={chip.href} text={chip.text} title={chip.title} tab />
        {/each}
      </div>
    {/if}
    <div class="row">
      <label>
        {t('due')}
        <input type="date" bind:value={form.date} disabled={readOnly} />
      </label>
      <label>
        {t('time')}
        <input type="time" bind:value={form.time} disabled={!form.date || readOnly} />
      </label>
    </div>
    {#if !readOnly}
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
    {/if}
    <label>
      {t('tags')}
      <input
        bind:value={form.tags}
        placeholder={t('tagsPlaceholder')}
        list="known-tags"
        autocomplete="off"
        disabled={readOnly}
      />
    </label>
    <datalist id="known-tags">
      {#each knownTags as tag (tag)}<option value={tag}></option>{/each}
    </datalist>

    <section aria-label={t('contacts')}>
      <h3>{t('contacts')}</h3>
      {#each contacts as contact, index (contact.href + contact.name)}
        {@const person = personOf(contact)}
        <div class="entry">
          <div class="who">
            <Icon name="person" />
            <span class="name">{person?.name ?? contact.name}</span>
            {#if person?.org}<span class="aside">{person.org}</span>{/if}
            {#if !person && contact.href}<span class="aside">{t('contactGone')}</span>{/if}
            <button
              type="button"
              class="drop"
              title={t('unlinkContact', { name: contact.name })}
              aria-label={t('unlinkContact', { name: contact.name })}
              disabled={readOnly}
              onclick={() => unlink(index)}
            >
              <Icon name="close" />
            </button>
          </div>
          {#if person}
            <div class="chips">
              {#each personChips(person) as chip (chip.href)}
                <LinkChip
                  kind={chip.kind}
                  href={chip.href}
                  text={chip.text}
                  title={chip.title}
                  tab
                />
              {/each}
            </div>
          {/if}
        </div>
      {/each}
      <input
        type="search"
        bind:this={searchField}
        bind:value={query}
        placeholder={t('findContact')}
        aria-label={t('findContact')}
        autocomplete="off"
        disabled={readOnly}
        oninput={search}
        onkeydown={searchKey}
      />
      {#if found}
        <div class="found">
          {#each found as person (person.href)}
            <button type="button" onclick={() => link(person)}>
              <span class="name">{person.name}</span>
              <span class="aside">
                {[person.org, person.emails[0]?.value ?? person.phones[0]?.value]
                  .filter(Boolean)
                  .join(' · ')}
              </span>
            </button>
          {:else}
            <p class="hint">{t('nobodyFound')}</p>
          {/each}
        </div>
      {/if}
      <p class="hint" class:problem={searchProblem}>{searchProblem || t('contactsHint')}</p>
    </section>

    <section aria-label={t('appointments')}>
      <h3>{t('appointments')}</h3>
      {#each events as event (event.href)}
        <div class="entry">
          <div class="who">
            <Icon name="clock" />
            <span class="name">{whenOf(event)}</span>
            <button
              type="button"
              class="drop"
              title={t('deleteAppointment')}
              aria-label={t('deleteAppointment')}
              onclick={() => {
                if (!confirm(t('confirmUnschedule', { when: whenOf(event) }))) return;
                onunschedule(event);
                focusOn(() => planButton ?? searchField);
              }}
            >
              <Icon name="trash" />
            </button>
          </div>
          {#if event.location}
            <div class="chips">
              <LinkChip
                kind="place"
                href={`https://www.openstreetmap.org/search?query=${encodeURIComponent(event.location)}`}
                text={event.location}
                title={t('showPlace', { text: event.location })}
                tab
              />
            </div>
          {/if}
        </div>
      {/each}
      {#if planning}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="plan" bind:this={planForm} onkeydown={planKey}>
          <div class="row three">
            <label>
              {t('day')}
              <input type="date" bind:value={plan.date} />
            </label>
            <label>
              {t('from')}
              <input type="time" bind:value={plan.from} disabled={!plan.date} />
            </label>
            <label>
              {t('until')}
              <input type="time" bind:value={plan.until} disabled={!plan.from} />
            </label>
          </div>
          <label>
            {t('place')}
            <input bind:value={plan.place} autocomplete="off" />
          </label>
          <label>
            {t('calendar')}
            <select bind:value={plan.calendar} disabled={!calendars}>
              <option value="" disabled>{t('chooseCalendar')}</option>
              {#each calendars ?? [] as entry (entry.href)}
                <option value={entry.href}>{entry.name || entry.href}</option>
              {/each}
            </select>
          </label>
          {#if calendarProblem || calendars?.length === 0}
            <p class="hint problem">{calendarProblem || t('noCalendars')}</p>
          {:else}
            <p class="hint">{t('appointmentHint')}</p>
          {/if}
          <div class="actions">
            <button
              type="button"
              onclick={() => {
                planning = false;
                focusOn(() => planButton);
              }}
            >
              {t('cancel')}
            </button>
            <button
              type="button"
              class="primary"
              disabled={!plan.date || !plan.calendar || busy}
              onclick={createAppointment}
            >
              {t('createAppointment')}
            </button>
          </div>
        </div>
      {:else}
        <div class="quick">
          <button type="button" bind:this={planButton} onclick={startPlanning}>
            <Icon name="plus" />{t('newAppointment')}
          </button>
        </div>
      {/if}
    </section>

    <label class="inline">
      <input type="checkbox" bind:checked={form.completed} disabled={readOnly} />
      {t('done')}
    </label>
    <footer>
      <button type="button" class="danger" disabled={readOnly} onclick={() => ondelete(card)}>
        {t('delete')}
      </button>
      <span class="spacer"></span>
      <button type="button" onclick={() => element.close()}>{t('cancel')}</button>
      <button type="submit" class="primary" title="Ctrl+Enter" disabled={readOnly}>
        {t('save')}
      </button>
    </footer>
  </form>
</dialog>

<style>
  form {
    display: grid;
    /* One column that never grows with what it holds: a long address is cut,
       the dialog is not widened. */
    grid-template-columns: minmax(0, 1fr);
    gap: 0.8rem;
    /* The window less the dialog's own margin, padding and border. */
    width: min(32rem, calc(100vw - 5.5rem));
  }
  h2 {
    margin: 0;
    font-size: 1.05rem;
    font-weight: 600;
  }
  h3 {
    margin: 0;
    color: var(--muted);
    font-size: 0.82rem;
    font-weight: 400;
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
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 0.8rem;
  }
  .row.three {
    grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr) minmax(0, 1fr);
  }
  @media (max-width: 30rem) {
    /* On a phone the day takes a line of its own above the two times. */
    .row.three {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
    .row.three label:first-child {
      grid-column: 1 / -1;
    }
  }
  .quick {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin-top: -0.3rem;
  }
  .quick button {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.2rem 0.75rem;
    border-radius: var(--radius-pill);
    font-size: 0.86rem;
    --icon: 1em;
  }
  textarea {
    resize: vertical;
  }
  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.45rem;
    padding-top: 0.7rem;
    border-top: 1px solid var(--line);
  }
  section .quick {
    margin-top: 0;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    min-width: 0;
    font-size: 0.84rem;
  }
  form > .chips {
    margin-top: -0.4rem;
  }
  .entry {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.3rem;
    min-width: 0;
  }
  .who {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    min-width: 0;
    --icon: 1.05em;
  }
  .name {
    overflow: hidden;
    font-size: 0.92rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .aside {
    overflow: hidden;
    color: var(--muted);
    font-size: 0.82rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .drop {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--control-small);
    height: var(--control-small);
    margin-left: auto;
    padding: 0;
    border-color: transparent;
    border-radius: 50%;
    background: none;
    color: var(--muted);
    --icon: 1em;
  }
  .drop:hover {
    background: var(--chip);
    color: var(--text);
  }
  .entry .chips {
    padding-left: 1.5rem;
  }
  .found {
    display: grid;
    gap: 0.15rem;
    max-height: 11rem;
    overflow-y: auto;
  }
  .found button {
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
    min-width: 0;
    padding: 0.35rem 0.6rem;
    border-color: transparent;
    background: none;
    text-align: left;
  }
  .found button:hover,
  .found button:focus-visible {
    background: var(--chip);
  }
  .hint {
    margin: 0;
    color: var(--muted);
    font-size: 0.78rem;
  }
  .hint.problem {
    color: var(--danger);
  }
  .kept {
    color: var(--danger);
    font-size: 0.86rem;
  }
  .kept p {
    margin: 0 0 0.3rem;
  }
  .kept dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0.15rem 0.6rem;
    margin: 0;
    color: var(--text);
  }
  .kept dt {
    color: var(--muted);
  }
  .kept dd {
    margin: 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  .plan {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.6rem;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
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
