<script lang="ts">
  // The pill that says whether the TV is connected. It keeps room for the longest thing it can
  // say, so the header it sits in holds its shape when the words change.
  import { app, connectionLabel, connectionLabels } from './state.svelte';
</script>

<span class="room">
  <span class="pill" class:on={app.connected}>{connectionLabel()}</span>
  {#each connectionLabels() as words, i (i)}<span class="pill" aria-hidden="true">{words}</span>{/each}
</span>

<style>
  .room { display: inline-grid; justify-items: end; }
  .room > * { grid-area: 1 / 1; }
  .room > [aria-hidden] { visibility: hidden; }
</style>
