<script lang="ts">
  import { onMount } from 'svelte';
  import { setup, type State } from './lib/api';
  import Board from './lib/Board.svelte';
  import { explain, t } from './lib/i18n.svelte';
  import Setup from './lib/Setup.svelte';

  // The shell: asks the server where the session stands and shows the view
  // for it — sign in, choose the list, or the board.

  let session = $state.raw<State | null>(null);
  let problem = $state('');
  /** The list picker was asked for while a list is chosen. */
  let switching = $state(false);
  /** Said once on the sign-in view, after a sign-out that left something behind. */
  let notice = $state('');

  async function refresh() {
    try {
      session = await setup.state();
      problem = '';
    } catch (error) {
      problem = explain(error);
    }
  }

  onMount(refresh);

  function moved(next: State, said = '') {
    session = next;
    switching = false;
    notice = said;
  }
</script>

{#if session === null}
  <main class="setup">
    {#if problem}
      <div class="sheet glass">
        <p class="problem">{problem}</p>
        <button onclick={refresh}>{t('tryAgain')}</button>
      </div>
    {/if}
  </main>
{:else if session.stage === 'board' && !switching}
  <Board {session} onswitch={() => (switching = true)} onsession={moved} onlost={refresh} />
{:else}
  <Setup
    {session}
    {switching}
    {notice}
    onsession={moved}
    onback={() => (switching = false)}
    onrefresh={refresh}
  />
{/if}
