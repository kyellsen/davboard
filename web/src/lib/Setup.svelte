<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { setup, type State, type TaskList } from './api';
  import { explain, t } from './i18n.svelte';
  import Logo from './Logo.svelte';
  import * as snapshot from './snapshot';

  // What comes before the board: signing in, and choosing the task list.

  type Props = {
    session: State;
    /** The list picker was opened from the board; there is a way back. */
    switching: boolean;
    notice: string;
    onsession: (next: State, said?: string) => void;
    onback: () => void;
    onrefresh: () => void;
  };
  let { session, switching, notice, onsession, onback, onrefresh }: Props = $props();

  let other = $state(false);
  let busy = $state(false);
  let problem = $state('');
  let address = $state('');
  let user = $state('');
  let password = $state('');
  /** The Nextcloud page of the login that is waiting, for the "open again" link. */
  let loginUrl = $state('');
  let lists = $state.raw<TaskList[] | null>(null);
  let timer: ReturnType<typeof setInterval> | undefined;

  const picking = $derived(session.stage === 'list' || (session.stage === 'board' && switching));

  function fail(error: unknown) {
    problem = explain(error);
  }

  // ── Nextcloud: sign in on its own page ─────────────────────────────────

  async function nextcloud(event: SubmitEvent) {
    event.preventDefault();
    if (!address.trim()) return void (problem = t('addressMissing'));
    // Opened now, inside the click: a tab opened after the answer arrived
    // would be stopped as a pop-up.
    const tab = window.open('', '_blank');
    busy = true;
    problem = '';
    try {
      const { login_url } = await setup.nextcloud(address);
      loginUrl = login_url;
      if (tab) {
        tab.opener = null;
        tab.location.href = login_url;
      }
      onsession({ ...session, waiting: true, login_problem: null });
    } catch (error) {
      tab?.close();
      fail(error);
    } finally {
      busy = false;
    }
  }

  // While a login waits, ask the board every other second whether it is done.
  $effect(() => {
    clearInterval(timer);
    if (!session.waiting) return;
    timer = setInterval(async () => {
      try {
        const next = await setup.state();
        if (!next.waiting) {
          if (next.login_problem) problem = next.login_problem;
          onsession(next);
        }
      } catch (error) {
        fail(error);
      }
    }, 1500);
  });

  onDestroy(() => clearInterval(timer));

  async function cancel() {
    try {
      onsession(await setup.cancel());
    } catch (error) {
      fail(error);
    }
  }

  // ── Any CalDAV server: address, user name, app password ────────────────

  async function signIn(event: SubmitEvent) {
    event.preventDefault();
    if (!address.trim() || !user.trim() || !password) return void (problem = t('fieldsMissing'));
    busy = true;
    problem = '';
    try {
      const next = await setup.password(address, user, password);
      password = '';
      onsession(next);
    } catch (error) {
      fail(error);
    } finally {
      busy = false;
    }
  }

  // ── The list ───────────────────────────────────────────────────────────

  async function fetchLists() {
    busy = true;
    problem = '';
    try {
      lists = (await setup.lists()).lists;
    } catch (error) {
      fail(error);
    } finally {
      busy = false;
    }
  }

  $effect(() => {
    if (picking) untrack(() => void fetchLists());
  });

  async function choose(list: TaskList) {
    busy = true;
    try {
      const next = await setup.choose(list.href);
      snapshot.clear();
      onsession(next);
    } catch (error) {
      fail(error);
    } finally {
      busy = false;
    }
  }

  async function signOut() {
    if (!confirm(t('confirmSignOut'))) return;
    try {
      const next = await setup.signOut();
      snapshot.clear();
      lists = null;
      onsession(next, next.left_behind ? t('revokeFailed', { detail: next.left_behind }) : '');
    } catch (error) {
      fail(error);
    }
  }
</script>

<main class="setup">
  <section class="sheet glass">
    <h1 class="brand"><Logo /> davboard</h1>

    {#if session.stage === 'keyring'}
      <h2>{t('keyringTitle')}</h2>
      <p>{t('keyringLead')}</p>
      {#if problem}<p class="problem">{problem}</p>{/if}
      <button class="primary" onclick={onrefresh}>{t('tryAgain')}</button>
      <div class="foot">
        <span>{session.user}</span>
        <button class="link" onclick={signOut}>{t('signOut')}</button>
      </div>
    {:else if picking}
      <h2>{t('chooseTitle')}</h2>
      <p>{t('chooseLead', { user: session.user })}</p>
      {#if problem}<p class="problem">{problem}</p>{/if}
      {#if lists === null}
        {#if busy}<div class="waiting"><span class="spinner"></span> {t('loading')}</div>{/if}
      {:else if lists.length === 0}
        <p class="notice">{t('noLists')}</p>
      {:else}
        <ul class="lists">
          {#each lists as list (list.href)}
            <li>
              <button onclick={() => choose(list)} disabled={busy}>
                <span>{list.name}</span>
                {#if list.href === session.list}<small>{t('current')}</small>{/if}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
      <div class="foot">
        {#if switching}
          <button class="link" onclick={onback}>{t('back')}</button>
        {:else}
          <button class="link" onclick={fetchLists}>{t('lookAgain')}</button>
        {/if}
        {#if !session.fixed}
          <button class="link" onclick={signOut}>{t('signOut')}</button>
        {/if}
      </div>
    {:else if session.waiting}
      <h2>{t('waitingTitle')}</h2>
      <p>{t('waitingLead')}</p>
      <div class="waiting">
        <span class="spinner"></span>
        {#if loginUrl}
          <a href={loginUrl} target="_blank" rel="noopener noreferrer">{t('openAgain')}</a>
        {/if}
      </div>
      {#if problem}<p class="problem">{problem}</p>{/if}
      <div class="foot">
        <button onclick={cancel}>{t('cancel')}</button>
      </div>
    {:else if other}
      <h2>{t('otherServer')}</h2>
      <p>{t('otherLead')}</p>
      <form onsubmit={signIn}>
        <label>
          {t('serverAddress')}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            bind:value={address}
            placeholder={t('serverPlaceholder')}
            inputmode="url"
            autocomplete="url"
            autocapitalize="off"
            spellcheck="false"
            autofocus
          />
        </label>
        <label>
          {t('userName')}
          <input
            bind:value={user}
            autocomplete="username"
            autocapitalize="off"
            spellcheck="false"
          />
        </label>
        <label>
          {t('appPassword')}
          <input type="password" bind:value={password} autocomplete="off" />
        </label>
        {#if problem}<p class="problem">{problem}</p>{/if}
        <button class="primary" disabled={busy}>{t('signIn')}</button>
      </form>
      <div class="foot">
        <button
          class="link"
          onclick={() => {
            other = false;
            problem = '';
          }}
        >
          {t('backToNextcloud')}
        </button>
      </div>
    {:else}
      <h2>{t('signInTitle')}</h2>
      <p>{t('signInLead')}</p>
      {#if notice}<p class="notice">{notice}</p>{/if}
      <form onsubmit={nextcloud}>
        <label>
          {t('nextcloudAddress')}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            bind:value={address}
            placeholder={t('nextcloudPlaceholder')}
            inputmode="url"
            autocomplete="url"
            autocapitalize="off"
            spellcheck="false"
            autofocus
          />
        </label>
        {#if problem}<p class="problem">{problem}</p>{/if}
        <button class="primary" disabled={busy}>{t('signInNextcloud')}</button>
      </form>
      <p class="small">{t('nextcloudHint')}</p>
      <div class="foot">
        <button
          class="link"
          onclick={() => {
            other = true;
            problem = '';
          }}
        >
          {t('otherServer')}
        </button>
      </div>
    {/if}

    {#if !session.keyring && !session.fixed && session.stage !== 'keyring'}
      <p class="notice">{t('noKeyring')}</p>
    {/if}
  </section>
</main>
