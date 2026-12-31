<script lang="ts">
  // Kids mode from a parent's phone: which apps, the code, and the switch itself. A paired phone
  // needs no code, which is also the way back in when the code is forgotten.
  import { api, explain, type Kids } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { language, t, tc, tn } from '../lib/lang.svelte';
  import { act, app, goBack, quiet, toast, unpair } from '../lib/state.svelte';
  import { closeUp } from '../lib/words';

  type Arrow = 'U' | 'D' | 'L' | 'R';
  const LENGTH = 4;
  const glyphs: Record<Arrow, string> = { U: '↑', D: '↓', L: '←', R: '→' };
  // The same choices the TV offers: minutes each day, and bedtime every half hour.
  const DAILY = [30, 45, 60, 90, 120, 180, 240];
  const FROM = Array.from({ length: 10 }, (_, i) => (36 + i) * 30);
  const TO = Array.from({ length: 11 }, (_, i) => (10 + i) * 30);
  const MORNING = 7 * 60;
  const MORE = [15, 30];
  // When the TV turns the day for Kids mode's time, in minutes after midnight.
  const DAY_TURNS = 4 * 60;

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

  // Times are written as the TV's clock writes them.
  function clock(date: Date): string {
    return date.toLocaleTimeString(language(), { hour: 'numeric', minute: '2-digit', hour12: !kids?.clock24h });
  }

  function minuteOfDay(minute: number): string {
    return clock(new Date(2000, 0, 1, Math.floor(minute / 60), minute % 60));
  }

  function length(minutes: number): string {
    return minutes % 60 === 0 ? tn(minutes / 60, '{n} hour', '{n} hours') : tn(minutes, '{n} minute', '{n} minutes');
  }

  function left(ms: number): string {
    const minutes = Math.ceil(ms / 60_000);
    // Translators: the time left today in Kids mode, such as "1 h 25 min left today"
    if (minutes >= 60) return t('{hours} h {minutes} min left today', { hours: Math.floor(minutes / 60), minutes: minutes % 60 });
    return tn(minutes, '{n} minute left today', '{n} minutes left today');
  }

  function setBedtime(value: string) {
    const from = Number(value);
    change('', { bedtime: from ? { fromMinute: from, toMinute: kids?.bedtime?.toMinute ?? MORNING } : null });
  }

  function setMorning(value: string) {
    if (kids?.bedtime) change('', { bedtime: { fromMinute: kids.bedtime.fromMinute, toMinute: Number(value) } });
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
      <div class="section-head"><h3>{t('Time')}</h3></div>
      {#if kids.on && (kids.dailyMinutes || kids.bedtime)}
        <div class="card now" role="status">
          {#if kids.rest?.bedtime}
            <!-- Translators: {time} is a time of day in the morning -->
            <p>{t('Bedtime. The TV is back at {time}.', { time: clock(new Date(kids.rest.untilMs)) })}</p>
          {:else if kids.rest}
            <p>{t("Today's time is used up.")}</p>
          {:else}
            {#if kids.leftMs != null}<p>{left(kids.leftMs)}</p>{/if}
            {#if kids.bedtimeStartsMs && kids.bedtimeStartsMs > Date.now()}
              <!-- Translators: {time} is a time of day in the evening -->
              <p class="caption">{closeUp(t('Bedtime starts at {time}.', { time: clock(new Date(kids.bedtimeStartsMs)) }))}</p>
            {/if}
          {/if}
          <div class="actions">
            {#each MORE as minutes (minutes)}
              {@const more = tn(minutes, '{n} more minute', '{n} more minutes')}
              <button class="btn" disabled={busy} onclick={() => change(more, { moreMinutes: minutes })}>{more}</button>
            {/each}
          </div>
        </div>
      {/if}
      <div class="field">
        <label for="kids-daily">{t('Time each day')}</label>
        <select id="kids-daily" value={kids.dailyMinutes ?? 0} disabled={busy} onchange={(e) => change('', { dailyMinutes: Number(e.currentTarget.value) })}>
          <option value={0}>{t('Off')}</option>
          {#each DAILY as minutes (minutes)}<option value={minutes}>{length(minutes)}</option>{/each}
        </select>
        <!-- Translators: {time} is a time of day early in the morning -->
        <p class="caption">{t('Counted while the TV is on in Kids mode, and not while the screensaver shows. It starts again each day at {time}.', { time: minuteOfDay(DAY_TURNS) })}</p>
      </div>
      <div class="field">
        <label for="kids-bedtime">{t('Bedtime')}</label>
        <select id="kids-bedtime" value={kids.bedtime?.fromMinute ?? 0} disabled={busy} onchange={(e) => setBedtime(e.currentTarget.value)}>
          <option value={0}>{t('Off')}</option>
          {#each FROM as minute (minute)}<option value={minute}>{minuteOfDay(minute)}</option>{/each}
        </select>
      </div>
      {#if kids.bedtime}
        <div class="field">
          <label for="kids-morning">{t('Bedtime ends')}</label>
          <select id="kids-morning" value={kids.bedtime.toMinute} disabled={busy} onchange={(e) => setMorning(e.currentTarget.value)}>
            {#each TO as minute (minute)}<option value={minute}>{minuteOfDay(minute)}</option>{/each}
          </select>
        </div>
      {/if}
      {#if kids.clockUnset}
        <p class="caption behind" role="status">{t("The TV's clock isn't set, so Kids mode's time each day and bedtime are off until it is.")}</p>
      {:else if kids.clockAfterStart}
        <p class="caption behind" role="status">{t("The TV started again and its clock is not yet confirmed, so the time each day and bedtime are off until it has kept good time for a while, or until a grown-up changes a time setting in Kids mode.")}</p>
      {:else if kids.clockWaiting}
        <p class="caption behind" role="status">{t("The TV's clock changed, so bedtime and the start of a new day wait until it has kept good time for a while, or until a grown-up changes a time setting in Kids mode.")}</p>
      {/if}
      <p class="caption">{t("When the time is up the TV rests until there is time again. The TV's Kids mode settings say how much that locks.")}</p>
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
  .now { display: flex; flex-direction: column; gap: 8px; }
  .behind { color: var(--houselight); }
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
