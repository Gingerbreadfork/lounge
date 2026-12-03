<script lang="ts">
  // Kids mode from a parent's phone: which apps, the code, and the switch itself. A paired phone
  // needs no code, which is also the way back in when the code is forgotten.
  import { api, explain, type Kids } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { language, t, tc } from '../lib/lang.svelte';
  import { act, app, goBack, quiet, toast, unpair } from '../lib/state.svelte';

  type Arrow = 'U' | 'D' | 'L' | 'R';
  const LENGTH = 4;
  const glyphs: Record<Arrow, string> = { U: '↑', D: '↓', L: '←', R: '→' };

  let kids = $state<Kids | null>(null);
  let unread = $state(false);
  let busy = $state(false);
  let choosing = $state(false);
  let code = $state<Arrow[]>([]);

  let allowed = $derived(kids ? kids.installed.filter((a) => kids!.apps.includes(a.package)) : []);
  let needs = $derived(!kids ? '' : allowed.length === 0 ? t('Choose at least one app below first.') : !kids.hasCode ? t('Set a code below first, so Kids mode can be left on the TV.') : '');

  // Counts the changes made here, so an answer asked for before one does not undo it on the page.
  let changes = 0;

  async function read() {
    const before = changes;
    const fresh = await quiet(() => api.kids());
    if (before !== changes || busy) return;
    if (fresh) kids = fresh;
    else if (!kids) unread = true;
  }
  read();
  // The TV can change this too: a child may start the wait for a forgotten code.
  $effect(() => {
    const again = setInterval(() => { if (!busy) read(); }, 5000);
    return () => clearInterval(again);
  });

  async function change(said: string, what: Parameters<typeof api.setKids>[0]): Promise<boolean> {
    if (busy) return false;
    busy = true;
    changes++;
    try {
      kids = await api.setKids(what);
      if (said) toast(said);
      return true;
    } catch (e: any) {
      if (e?.status === 401) unpair();
      else toast(explain(e));
      return false;
    } finally {
      busy = false;
    }
  }

  function flip() {
    if (!kids) return;
    if (kids.on) change(t('Kids mode is off'), { on: false });
    else if (needs) toast(needs);
    else change(t('Kids mode is on'), { on: true });
  }

  function allow(pkg: string) {
    if (!kids) return;
    const next = kids.apps.includes(pkg) ? kids.apps.filter((p) => p !== pkg) : [...kids.apps, pkg];
    // The last app cannot go while the mode is on, or the TV would show an empty home.
    if (kids.on && !kids.installed.some((a) => next.includes(a.package))) return toast(t('Kids mode needs at least one app. Turn it off first.'));
    change('', { apps: next });
  }

  function press(arrow: Arrow) {
    if (code.length < LENGTH) code = [...code, arrow];
  }

  async function save() {
    if (await change(t('The code is set'), { code: code.join('') })) {
      choosing = false;
      code = [];
    }
  }

  function when(ms: number): string {
    return new Date(ms).toLocaleString(language(), { weekday: 'long', hour: 'numeric', minute: '2-digit' });
  }
</script>

<main class="page">
  <header class="page-head">
    <div>
      <button class="btn ghost back" onclick={() => goBack('more')}>← {t('More')}</button>
      <h1>{t('Kids mode')}</h1>
      <p class="meta">{app.state?.device.name ?? t('Your TV')}</p>
    </div>
  </header>

  {#if kids}
    <section class="section">
      <button class="list-row main" class:on={kids.on} role="switch" aria-checked={kids.on} disabled={busy} onclick={flip}>
        <span class="grow">
          <span class="title">{t('Kids mode')}</span>
          <span class="caption about">
            {#if kids.on}{t('On. The TV shows only the apps you allowed.')}
            {:else if needs}{needs}
            {:else}{t('Off. Turn it on and the TV shows only the apps you allowed.')}{/if}
          </span>
        </span>
        <span class="toggle" class:on={kids.on}></span>
      </button>
      {#if kids.on && kids.resetAtMs}
        <div class="card warn" role="status">
          <!-- Translators: {when} is a weekday and a time, such as "Friday 16:40" -->
          <p>{t('Someone told the TV the code was forgotten. Kids mode ends by itself on {when}.', { when: when(kids.resetAtMs) })}</p>
          <div class="actions">
            <button class="btn" disabled={busy} onclick={() => change(t('Kids mode stays on'), { cancelReset: true })}>{t('Keep Kids mode on')}</button>
          </div>
        </div>
      {/if}
    </section>

    <section class="section">
      <div class="section-head"><h3>{t('Apps children may open')}</h3></div>
      <p class="caption">{t('Everything else stays off the TV in Kids mode. What there is to watch shows only when it opens in one of these.')}</p>
      <div class="list">
        {#each kids.installed as a (a.package)}
          {@const on = kids.apps.includes(a.package)}
          <button class="list-row" role="switch" aria-checked={on} disabled={busy} onclick={() => allow(a.package)}>
            <span class="grow"><span class="title">{a.title}</span></span>
            <span class="toggle" class:on></span>
          </button>
        {/each}
      </div>
    </section>

    <section class="section">
      <div class="section-head"><h3>{t('Code')}</h3></div>
      <p class="caption">
        {kids.hasCode
          ? t('Four arrow presses on the TV remote leave Kids mode. Forgotten it? Set a new one here.')
          : t('Four arrow presses on the TV remote leave Kids mode. None is set yet.')}
      </p>
      {#if choosing}
        <div class="card code">
          <!-- Translators: read out as the arrows of a new code are tapped; {n} of {of} -->
          <div class="dots" role="status" aria-label={t('{n} of {of} chosen', { n: code.length, of: LENGTH })}>
            {#each { length: LENGTH } as _, i (i)}
              <span class="dot" class:full={i < code.length}>{code[i] ? glyphs[code[i]] : ''}</span>
            {/each}
          </div>
          <div class="arrows">
            <button class="pad up" onclick={() => press('U')} aria-label={tc('remote key', 'Up')}><Icon name="up" size={26} /></button>
            <button class="pad left" onclick={() => press('L')} aria-label={tc('remote key', 'Left')}><Icon name="left" size={26} /></button>
            <button class="pad right" onclick={() => press('R')} aria-label={tc('remote key', 'Right')}><Icon name="right" size={26} /></button>
            <button class="pad down" onclick={() => press('D')} aria-label={tc('remote key', 'Down')}><Icon name="down" size={26} /></button>
          </div>
          <div class="actions">
            <button class="btn primary" disabled={busy || code.length < LENGTH} onclick={save}>{t('Save code')}</button>
            <button class="btn" disabled={code.length === 0} onclick={() => (code = [])}>{t('Start again')}</button>
            <button class="btn ghost" onclick={() => { choosing = false; code = []; }}>{t('Not now')}</button>
          </div>
        </div>
      {:else}
        <div class="actions">
          <button class="btn" onclick={() => (choosing = true)}>{kids.hasCode ? t('Set a new code') : t('Set a code')}</button>
        </div>
      {/if}
    </section>

    <p class="caption">{t("Kids mode cannot see inside an app. For what an app itself shows, use that app's own profile for children.")}</p>
  {:else}
    <p class="empty">{unread ? t("The TV isn't answering. Check it is on, then open this again.") : t('Asking the TV…')}</p>
  {/if}
</main>

<style>
  .back { padding-left: 0; }
  .section { display: flex; flex-direction: column; gap: 10px; }
  .grow { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .list-row .title, .about { white-space: normal; }
  .main { min-height: 76px; }
  .main.on { box-shadow: inset 0 0 0 1px var(--signal); }
  .warn { display: flex; flex-direction: column; gap: 12px; box-shadow: inset 0 0 0 1px var(--houselight); }
  .code { display: flex; flex-direction: column; align-items: center; gap: 18px; }
  .dots { display: flex; gap: 12px; }
  .dot { width: 46px; height: 46px; border-radius: 50%; display: grid; place-items: center; font-size: 22px; font-weight: 600; box-shadow: inset 0 0 0 2px var(--curtain-edge); color: var(--on-light); }
  .dot.full { background: var(--light); box-shadow: none; }
  .arrows { display: grid; grid-template-areas: '. up .' 'left . right' '. down .'; grid-template-columns: repeat(3, 1fr); gap: 10px; width: min(64vw, 240px); }
  .pad { aspect-ratio: 1; border-radius: 20px; background: var(--velvet); color: var(--limelight); display: grid; place-items: center; box-shadow: inset 0 0 0 1px var(--curtain-edge); transition: transform 90ms ease-out, background 90ms ease-out; }
  .pad:active { transform: scale(0.95); background: var(--curtain-edge); }
  .pad.up { grid-area: up; } .pad.down { grid-area: down; } .pad.left { grid-area: left; } .pad.right { grid-area: right; }
  .code .actions { justify-content: center; }
</style>
