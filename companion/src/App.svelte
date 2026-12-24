<script lang="ts">
  import { away, light, onLight } from './lib/api';
  import { mark, t, tr } from './lib/lang.svelte';
  import { app, go } from './lib/state.svelte';
  import LiveView from './lib/LiveView.svelte';
  import PluginPanel from './lib/PluginPanel.svelte';
  import TvControls from './lib/TvControls.svelte';
  import Apps from './pages/Apps.svelte';
  import Home from './pages/Home.svelte';
  import Remote from './pages/Remote.svelte';
  import Layout from './pages/Layout.svelte';
  import Plugins from './pages/Plugins.svelte';
  import More from './pages/More.svelte';
  import Kids from './pages/Kids.svelte';
  import Tell from './pages/Tell.svelte';
  import Settings from './pages/Settings.svelte';
  import Pair from './pages/Pair.svelte';

  const tabs = [
    // Translators: the first tab, which shows what is on the TV's home screen
    { page: 'home', label: mark('Home'), d: 'M4 11 12 4l8 7v9H4z M10 20v-6h4v6' },
    // Translators: the tab with the remote control for the TV
    { page: 'remote', label: mark('Remote'), d: 'M8 3h8a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z M12 9v6 M9 12h6' },
    // Translators: the tab that arranges the TV's home screen
    { page: 'layout', label: mark('Layout'), d: 'M4 5h16v4H4z M4 11h16v4H4z M4 17h16v2H4z' },
    { page: 'plugins', label: mark('Plugins'), d: 'M9 4h6v3a2 2 0 0 0 2 2h3v6h-3a2 2 0 0 0-2 2v3H9v-3a2 2 0 0 0-2-2H4V9h3a2 2 0 0 0 2-2z' },
    // Translators: the last tab, for backups, paired phones, diagnostics and about
    { page: 'more', label: mark('More'), d: 'M5 12h.01 M12 12h.01 M19 12h.01' },
  ] as const;

  // The light follows what is on the TV: the spotlight's palette tints the companion's accent,
  // and without one the room's own lamp stands in.
  $effect(() => {
    const sp = app.state?.snapshot?.stage.spotlights[0];
    const root = document.documentElement.style;
    if (sp) {
      const l = light(sp.lightArgb);
      root.setProperty('--light', l);
      root.setProperty('--on-light', onLight(l));
    } else {
      root.removeProperty('--light');
      root.removeProperty('--on-light');
    }
  });
</script>

{#if app.route.page === 'pair' || !app.paired}
  <Pair />
{:else}
  <div class="away-region" role="status">
    {#if app.away}<p class="away">{away()}</p>{/if}
  </div>

  {#if app.route.page === 'home' && app.route.id === 'apps'}<Apps />
  {:else if app.route.page === 'home'}<Home />
  {:else if app.route.page === 'remote'}<Remote />
  {:else if app.route.page === 'layout'}<Layout />
  {:else if app.route.page === 'plugins'}<Plugins id={app.route.id} />
  {:else if app.route.id === 'settings'}<Settings />
  {:else if app.route.id === 'kids'}<Kids />
  {:else if app.route.id === 'tell'}<Tell />
  {:else}<More />{/if}

  {#if app.panel}
    {#key app.panel}<PluginPanel plugin={app.panel.plugin} id={app.panel.id} onclose={() => (app.panel = null)} />{/key}
  {/if}
  {#if app.tvControls}<TvControls onclose={() => (app.tvControls = false)} />{/if}
  {#if app.live}
    {#key app.live}<LiveView live={app.live} onclose={() => (app.live = null)} />{/key}
  {/if}

  <nav class="tabs" aria-label={t('Sections')}>
    {#each tabs as tab (tab.page)}
      <button class="tab" class:active={app.route.page === tab.page} onclick={() => go(tab.page, undefined, { replace: true })} aria-current={app.route.page === tab.page ? 'page' : undefined}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={tab.d} /></svg>
        {tr(tab.label)}
      </button>
    {/each}
  </nav>
{/if}

<div class="toast-region" role="status">
  {#if app.toast}<div class="toast">{app.toast}</div>{/if}
</div>

<style>
  .away-region { position: fixed; top: calc(env(safe-area-inset-top) + 8px); left: var(--side-l); right: var(--side-r); max-width: calc(var(--column) - 2 * var(--gutter)); margin: 0 auto; z-index: 25; pointer-events: none; }
  .away { background: var(--curtain); border: 1px solid var(--curtain-edge); border-left: 3px solid var(--houselight); border-radius: 14px; padding: 12px 16px; font-weight: 600; box-shadow: 0 12px 32px -16px rgb(0 0 0 / 0.8); }
</style>
