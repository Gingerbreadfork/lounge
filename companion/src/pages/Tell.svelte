<script lang="ts">
  // Tell your home: the TV calls an address when something happens on it, so an automation in
  // the home can act. Off until an address is given here.
  import { api, explain, type Tell } from '../lib/api';
  import Confirm from '../lib/Confirm.svelte';
  import { copyText } from '../lib/giving';
  import { t } from '../lib/lang.svelte';
  import { app, goBack, quiet, toast, unpair } from '../lib/state.svelte';
  import { ago } from '../lib/words';

  let tell = $state<Tell | null>(null);
  let unread = $state(false);
  let typed = $state('');
  let busy = $state(false);

  /** What each event means, in the order the TV lists them. A name not known here is shown bare. */
  const meaning: Record<string, () => string> = {
    playing: () => t('Something starts playing, or goes on to its next title'),
    paused: () => t('It is paused'),
    stopped: () => t('It ends or is closed'),
    awake: () => t('The TV wakes'),
    asleep: () => t('The TV goes to sleep'),
    screensaver_on: () => t('The screensaver starts'),
    screensaver_off: () => t('The screensaver ends'),
    home: () => t("Lounge's home screen comes to the front"),
    opened: () => t('Something is opened on the TV through Lounge'),
    kids_on: () => t('Kids mode starts'),
    kids_off: () => t('Kids mode ends'),
    button: () => t('A button on the remote that was given this job is pressed'),
  };
  let events = $derived((tell?.events ?? []).filter((e) => e !== 'test'));

  /** Opens Home Assistant on the page that imports Lounge's blueprint for acting on what the TV tells. */
  const blueprint =
    'https://my.home-assistant.io/redirect/blueprint_import/?blueprint_url=' +
    encodeURIComponent('https://github.com/Gingerbreadfork/lounge/blob/main/docs/home-assistant/lounge-events.yaml');
  const guide = 'https://github.com/Gingerbreadfork/lounge/blob/main/docs/TELL_YOUR_HOME.md';

  let example = $derived(`{
  "event": "playing",
  "tv": "${app.state?.device.name ?? 'TV'}",
  "awake": true,
  "screensaver": false,
  "kids": false,
  "playback": "playing",
  "title": "A long film",
  "subtitle": null,
  "app": "Jellyfin",
  "package": "org.jellyfin.androidtv"
}`);

  // Counts the changes made here, so an answer asked for before one does not undo it on the page.
  let changes = 0;

  async function read() {
    const before = changes;
    const fresh = await quiet(() => api.tell());
    if (before !== changes || busy) return;
    if (fresh) {
      if (!tell) typed = fresh.address ?? '';
      tell = fresh;
    } else if (!tell) unread = true;
  }
  read();
  // How the last call went changes as the TV tells, and a TV that was not answering may answer now.
  $effect(() => {
    const again = setInterval(() => { if (!busy) read(); }, 5000);
    return () => clearInterval(again);
  });

  async function run(said: string, what: () => Promise<Tell | void>): Promise<boolean> {
    if (busy) return false;
    busy = true;
    changes++;
    try {
      const fresh = await what();
      if (fresh) tell = fresh;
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

  const save = () => run(t('Saved. The TV tells that address from now on.'), () => api.setTell(typed.trim()));
  async function stop() {
    if (await run(t('The TV tells nothing any more'), () => api.setTell(null))) typed = '';
  }
  async function test() {
    await run(t('The address took it'), () => api.testTell());
    // How it went is kept on the TV either way.
    read();
  }
  async function copy(text: string) {
    toast((await copyText(text)) ? t('Copied') : t("Couldn't copy it. Press and hold the text to copy it."));
  }
</script>

<main class="page">
  <header class="page-head">
    <div>
      <button class="btn ghost back" onclick={() => goBack('more')}>← {t('More')}</button>
      <h1>{t('Tell your home')}</h1>
      <p class="meta">{app.state?.device.name ?? t('Your TV')}</p>
    </div>
  </header>

  {#if tell}
    <section class="section">
      <p class="caption">{t('The TV can call an address in your home whenever something happens on it: a film starts or is paused, the TV wakes or sleeps, an app is opened. Home Assistant, or anything else that takes a webhook, can then dim the lights for the film. Nothing is sent until you give an address, and it goes nowhere but there.')}</p>
      <div class="field">
        <label for="tell-address">{t('Address to call')}</label>
        <input id="tell-address" type="url" inputmode="url" autocapitalize="off" autocomplete="off" spellcheck="false" placeholder="http://homeassistant.local:8123/api/webhook/…" bind:value={typed} data-saved={tell.address ?? ''} />
      </div>
      <div class="actions">
        <button class="btn primary" disabled={busy || !typed.trim() || typed.trim() === tell.address} onclick={save}>{t('Save')}</button>
        {#if tell.address}
          <button class="btn" disabled={busy} onclick={test}>{t('Send a test')}</button>
          <!-- Translators: a button that stops the TV telling the home anything, and the question it asks first -->
          <Confirm quiet label={t('Stop telling')} confirm={t('Yes, forget the address')} disabled={busy} onconfirm={stop} />
        {/if}
      </div>
      {#if tell.address && tell.last}
        <!-- Translators: under the address; {event} is the name of what was told, such as "playing", and {when} how long ago, such as "3 minutes ago" -->
        <p class="caption" class:bad={!tell.last.ok} role="status">
          {tell.last.ok
            ? t('Last told: {event}, {when}.', { event: tell.last.event, when: ago(tell.last.atMs) })
            : t('Last try: {event}, {when}. {problem}', { event: tell.last.event, when: ago(tell.last.atMs), problem: tell.last.problem ?? '' })}
        </p>
      {/if}
    </section>

    <section class="section">
      <div class="section-head"><h3>{t('With Home Assistant')}</h3></div>
      <p class="caption">{t("Import the blueprint and choose a webhook ID in it, a name of your own that is hard to guess. The address to put above is your Home Assistant's address, then /api/webhook/, then that ID. The blueprint then asks what to do when something plays, is paused or ends, and when the TV wakes or sleeps.")}</p>
      <p class="caption">{t('Home Assistant takes a call for any webhook ID, known to it or not, so a test that is taken does not show the ID is right. The trace of the automation does.')}</p>
      <div class="actions">
        <a class="btn" href={blueprint} target="_blank" rel="noopener">{t('Import the blueprint')}</a>
        <a class="btn ghost" href={guide} target="_blank" rel="noopener">{t('More examples')}</a>
      </div>
    </section>

    <section class="section">
      <div class="section-head"><h3>{t('What the TV tells')}</h3></div>
      <div class="card events">
        {#each events as e (e)}
          <div class="kv"><span class="meta mono">{e}</span><span class="caption">{meaning[e]?.() ?? ''}</span></div>
        {/each}
      </div>
      <p class="caption">{t('Each call is a POST with JSON like this. Every one says what happened and how the TV stands, so an automation needs no memory of its own.')}</p>
      <pre class="yaml">{example}</pre>
      <button class="btn small" onclick={() => copy(example)}>{t('Copy')}</button>
      <p class="caption">{t('Playing, pausing and ending are what apps report of themselves, which Lounge sees through its access to notifications: Settings on the TV, then Access. For an address on your home network use http, unless its certificate is one the TV trusts.')}</p>
      <p class="caption">{t('To give a button on the remote this job, open Settings on the TV, then Remote and sounds, Remote buttons, press the button and choose Tell your home.')}</p>
    </section>
  {:else}
    <p class="empty">{unread ? t("The TV isn't answering. Check it is on, then open this again.") : t('Asking the TV…')}</p>
  {/if}
</main>

<style>
  .back { padding-left: 0; }
  .section { display: flex; flex-direction: column; align-items: flex-start; gap: 10px; }
  .field { align-self: stretch; }
  .bad { color: var(--ember); }
  .events { align-self: stretch; display: flex; flex-direction: column; gap: 10px; }
  .kv { display: flex; flex-direction: column; gap: 2px; }
  .mono { font-family: ui-monospace, monospace; }
  .yaml { align-self: stretch; margin: 0; padding: 12px 14px; border-radius: 10px; background: var(--velvet); color: var(--limelight); font: 13px/1.5 ui-monospace, monospace; white-space: pre; overflow-x: auto; }
</style>
