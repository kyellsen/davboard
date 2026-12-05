<script lang="ts">
  import { onMount } from 'svelte';
  import { setup, type State } from './lib/api';
  import Board from './lib/Board.svelte';
  import { explain, t } from './lib/i18n.svelte';
  import Setup from './lib/Setup.svelte';

  // The shell: asks the server where the session stands and shows the view
  // for it — sign in, choose the first list, or the board. Switching between
  // lists afterwards is the board's own business (its sidebar).

  let session = $state.raw<State | null>(null);
  let problem = $state('');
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
{:else if session.stage === 'board'}
  <Board {session} onsession={moved} onlost={refresh} />
{:else}
  <Setup {session} {notice} onsession={moved} onrefresh={refresh} />
{/if}
