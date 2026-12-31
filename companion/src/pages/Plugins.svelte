<script module lang="ts">
  // What every visit to a plugin's page shares, so one that was left and one opened since know
  // of each other's saves.
  type Drafts = Record<string, string>;
  /** The saves on their way to the TV, so a visit does not send a value twice while the first is still going. */
  const sending = new Map<string, { mine: Drafts; value: string; turn: number; saved: Promise<string> }>();
  /** The saves the TV has answered whose typed or picked value still shows, each with the count of reads asked for by then. */
  const landed = new Map<string, { mine: Drafts; key: string; value: string; after: number }>();
  /** What the TV last took for each address, as far as the page knows. */
  const held = new Map<string, string | null>();
  /** The drafts of the visit whose save last moved each address to another host, at which the TV forgets passwords. */
  const moved = new Map<string, Drafts>();
  /** How many times the TV has been asked for its list of plugins. */
  let reads = 0;
  /** How many saves and removals the TV has taken. */
  let taken = 0;
</script>

<script lang="ts">
  import { api, art, explain, type Plugin, type PluginSetting } from '../lib/api';
  import Confirm from '../lib/Confirm.svelte';
  import { complete, forgets, movesOrigin, secret, sent } from '../lib/drafts';
  import Icon from '../lib/Icon.svelte';
  import { t, tc, tn } from '../lib/lang.svelte';
  import { act, app, done, go, goBack, quiet, toast, unpair } from '../lib/state.svelte';
  import { callBack, goingOut, inTurn, later, newest, take, visit } from '../lib/turns';
  import { ago, around, list, sentences } from '../lib/words';
  import { onDestroy, untrack } from 'svelte';

  let { id }: { id?: string } = $props();
  let plugins = $state<Plugin[]>([]);
  /** Whether the TV has listed its plugins yet, so an empty list is not shown while it has not. */
  let loaded = $state(false);
  /** Icons the TV could not serve, so their plugins are shown with the glyph. */
  let lost = $state<string[]>([]);
  let log = $state<string[]>([]);
  let showLog = $state(false);
  let url = $state('');
  let drafts = $state<Record<string, string>>({});
  /** What was picked for a switch or a choice, shown while its save is on its way. */
  let picked = $state<Record<string, string>>({});
  /** Whether Turn on is waiting for a field the keyboard is still in, which the page then says. */
  let waitingOnField = $state(false);
  let installing = $state(false);
  let picker = $state<HTMLInputElement>();
  // Translators: {ending} is where the file ending .lgp goes
  const bundle = $derived(around(t('A signed {ending} bundle, from a file on this phone or a link.'), 'ending'));

  // What was typed or read on one plugin's page does not follow to another's. Back takes a page
  // away before its field loses focus, so what was still being typed is saved as the page goes.
  $effect.pre(() => {
    const leaving = id;
    drafts = {};
    untrack(() => visit(drafts));
    picked = {};
    waitingOnField = false;
    log = [];
    showLog = false;
    return () => {
      const p = plugins.find((plugin) => plugin.id === leaving);
      if (!p) return;
      // What the TV has already refused as it stands is not sent again on the way out, and
      // neither is a password that would wait for a refused address.
      const stuck = (key: string) => refused.get(`${p.id} ${key}`) === drafts[key];
      const held = p.settings.some((s) => movesOrigin(p.fetchHosts, s) && drafts[s.key] !== undefined && stuck(s.key));
      for (const key of Object.keys(drafts)) {
        const st = p.settings.find((s) => s.key === key);
        const waits = held && !!st && secret(st) && !movesOrigin(p.fetchHosts, st);
        if (!stuck(key) && !waits) commit(p, key);
      }
    };
  });
  let gone = false;
  onDestroy(() => (gone = true));

  /** How often the list is read: often while something on screen is about to change, then now and then. */
  const SOON_MS = 3000;
  const LATER_MS = 15000;
  const SOON_FOR_MS = 60000;
  let tappedAt = Date.now();
  /** When the list was last asked for, and whether the clock's own read is still out. */
  let readAt = 0;
  let reading = false;
  /** Whether what is on screen may change at any moment: a tap just made, a sign-in, a refresh, a first fetch, the log, or a save the list has yet to show. */
  function lively(): boolean {
    if (!loaded || showLog || landed.size > 0 || Date.now() - tappedAt < SOON_FOR_MS) return true;
    const waits = (p: Plugin) => p.enabled && (!!p.ask || !!p.refreshing || (!p.lastRefreshMs && !p.lastError));
    return id ? !!current && waits(current) : plugins.some(waits);
  }
  // One clock looks every few seconds whether the list is due, so a tap brings the quick reads
  // back at its next look. It reads one list at a time, and nothing while the page is out of sight.
  $effect(() => {
    const look = async () => {
      if (reading || document.hidden) return;
      if (!lively() && Date.now() - readAt < LATER_MS) return;
      reading = true;
      await load();
      reading = false;
    };
    // Coming back into view counts as a tap, and the list is read at once.
    const back = () => {
      if (document.hidden) return;
      tappedAt = Date.now();
      look();
    };
    untrack(look);
    const clock = setInterval(look, SOON_MS);
    document.addEventListener('visibilitychange', back);
    return () => {
      clearInterval(clock);
      document.removeEventListener('visibilitychange', back);
    };
  });

  // Reads are counted as they are asked for. An answer older than the one showing changes
  // nothing, so a late one cannot put an older list back.
  let shown = 0;
  async function load() {
    if (gone) return;
    const turn = ++reads;
    readAt = Date.now();
    const p = await quiet(() => api.plugins());
    if (p && turn > shown) {
      shown = turn;
      plugins = p;
      loaded = true;
      // What was typed or picked gives way to the TV's value once a list asked for after its save shows.
      for (const [at, held] of landed) {
        if (turn <= held.after) continue;
        if (held.mine[held.key] === held.value) delete held.mine[held.key];
        landed.delete(at);
      }
    }
    if (id && showLog) log = (await quiet(() => api.pluginLog(id!))) ?? log;
    // While this page shows a sign-in, the TV keeps checking whether it is done.
    if (id && p?.find((plugin) => plugin.id === id)?.ask?.watched) quiet(() => api.pluginCommand(id!, 'watch'));
  }
  let current = $derived(plugins.find((p) => p.id === id) ?? null);

  async function command(p: Plugin, cmd: 'enable' | 'disable' | 'refresh' | 'new-code' | 'sign-out' | 'remove') {
    const labels = {
      enable: t('{plugin} is on', { plugin: p.name }),
      disable: t('{plugin} is off', { plugin: p.name }),
      refresh: t('Refreshing…'),
      'new-code': t('Asking for a new code…'),
      // Translators: said once the TV has forgotten the account a plugin was signed in with
      'sign-out': t('Signed out of {plugin}', { plugin: p.name }),
      remove: t('{plugin} removed', { plugin: p.name }),
    };
    const worked = await done(labels[cmd], () => api.pluginCommand(p.id, cmd));
    if (worked && cmd === 'remove') {
      // Nothing typed is saved for a plugin that is gone.
      drafts = {};
      goBack('plugins');
    }
    load();
  }
  /** The value of each setting the TV last answered with a refusal. */
  const refused = new Map<string, string>();
  /** Whether what is typed for a setting is still to be saved. */
  function unsaved(p: Plugin, key: string, mine: Drafts): boolean {
    const held = landed.get(`${p.id} ${key}`);
    return mine[key] !== undefined && !(held?.mine === mine && held.value === mine[key]);
  }
  /** Whether the keyboard is in a setting's field, on the page these drafts belong to. */
  function typing(key: string, mine: Drafts): boolean {
    return !gone && mine === drafts && document.activeElement?.id === key;
  }
  const pause = (ms: number) => new Promise((later) => setTimeout(later, ms));
  /** Whether a later visit has moved an address of the plugin to another host, at which the TV forgets a password typed in this one. */
  function orphaned(p: Plugin, st: PluginSetting | undefined, mine: Drafts): boolean {
    if (!st || !secret(st) || movesOrigin(p.fetchHosts, st)) return false;
    return p.settings.some((s) => movesOrigin(p.fetchHosts, s) && later(moved.get(`${p.id} ${s.key}`), mine));
  }
  /**
   * Notes an address the TV has taken from a visit, and whether that moved it to another host.
   * A save that got no answer may have been taken, so it counts for the move it would make.
   * `st` is the setting as the page last had it.
   */
  function tookAddress(at: string, st: PluginSetting, value: string | null, mine: Drafts, answered = true) {
    // A saved address that is kept out of sight cannot be compared, so it counts as moved.
    const unknown = !held.has(at) && secret(st) && st.hasValue;
    if (unknown || forgets(held.has(at) ? held.get(at)! : (st.value ?? null), value)) moved.set(at, mine);
    if (answered) held.set(at, value);
  }
  /**
   * Saves what is typed for a setting. It answers with why that failed, or nothing when no typed
   * value is left to save. `mine` is the page's own drafts, since another plugin's page may be
   * open by the time the TV answers.
   */
  function commit(p: Plugin, key: string, mine: Drafts = drafts): Promise<string> {
    if (!unsaved(p, key, mine)) return Promise.resolve('');
    const value = mine[key];
    const at = `${p.id} ${key}`;
    const going = sending.get(at);
    // Another visit's save of the same value is not borrowed, as it can be dropped for reasons of its own.
    if (going?.mine === mine && going.value === value && newest(at, going.turn)) return going.saved;
    const st = p.settings.find((s) => s.key === key);
    // A saved secret is not shown, so its field starts empty. Left empty, it goes back to what is
    // saved: what this visit typed for it and is still waiting is called back. A removal that
    // gave up its turn to that is sent after all.
    if (st && secret(st) && !value.trim()) {
      const removed = going?.mine === mine && newest(at, going.turn) && callBack(at, going.turn);
      delete mine[key];
      if (removed) removeSecret(p, key);
      return Promise.resolve('');
    }
    const turn = orphaned(p, st, mine) ? null : take(at, mine);
    // A later visit has changed the setting, or moved the address a password was typed for, so
    // what this one typed is dropped unsent.
    if (turn === null) {
      delete mine[key];
      return Promise.resolve('');
    }
    const saved = send(p, key, st, value, mine, turn).then((why) => {
      if (sending.get(at)?.turn === turn) sending.delete(at);
      // What was typed stays until the TV's own list holds it, so the field and Turn on never
      // fall back to the older value in between. A save that failed keeps it to be tried again.
      if (why === '') {
        taken++;
        if (newest(at, turn)) landed.set(at, { mine, key, value, after: reads });
        if (st && movesOrigin(p.fetchHosts, st)) {
          tookAddress(at, st, sent(st, value) || null, mine);
          // A password held back while the address failed is sent, unless the keyboard is in it,
          // or the TV has refused it or an address still typed for the plugin as it stands.
          const stuck = (s: PluginSetting) => unsaved(p, s.key, mine) && refused.get(`${p.id} ${s.key}`) === mine[s.key];
          const blocked = p.settings.some((s) => movesOrigin(p.fetchHosts, s) && stuck(s));
          for (const s of p.settings) {
            const waits = !blocked && secret(s) && !movesOrigin(p.fetchHosts, s) && unsaved(p, s.key, mine);
            if (waits && !typing(s.key, mine) && !stuck(s)) commit(p, s.key, mine);
          }
        }
        load();
      }
      return why ?? '';
    });
    sending.set(at, { mine, value, turn, saved });
    return saved;
  }
  /** Sends one save in its turn. It answers with why it failed, nothing when the TV took it, or null when it was given up for a newer change. */
  async function send(p: Plugin, key: string, st: PluginSetting | undefined, value: string, mine: Drafts, turn: number): Promise<string | null> {
    // A password follows the addresses typed with it and any address still going out, or their
    // save would make the TV forget it. No address follows a password, so this cannot lock up.
    const password = !!st && secret(st) && !movesOrigin(p.fetchHosts, st);
    const addresses = password ? p.settings.filter((s) => movesOrigin(p.fetchHosts, s)) : [];
    const out = () => addresses.flatMap((s) => goingOut(`${p.id} ${s.key}`) ?? []);
    if (password) {
      // An address the keyboard is in is left to be finished.
      const toSave = () => addresses.filter((s) => unsaved(p, s.key, mine));
      for (;;) {
        const first = toSave();
        // The page says so while Turn on waits here, as it does for its own wait.
        const inUse = first.some((s) => typing(s.key, mine));
        if (mine === drafts) waitingOnField = inUse;
        if (inUse) {
          await pause(200);
          continue;
        }
        if (first.length > 0) {
          const why = (await Promise.all(first.map((s) => commit(p, s.key, mine)))).find(Boolean);
          if (why) return why;
          continue;
        }
        await Promise.all(out());
        if (toSave().length === 0) break;
      }
    }
    const at = `${p.id} ${key}`;
    const typed = sent(st, value);
    return inTurn(at, turn, async () => {
      // A later visit may be moving the address as this password's turn comes, so an address
      // still going out lands first. The password is dropped if that moved it to another host.
      while (out().length > 0) await Promise.all(out());
      if (!newest(at, turn)) return null;
      if (orphaned(p, st, mine)) {
        delete mine[key];
        return null;
      }
      refused.delete(at);
      try {
        await api.pluginSetting(p.id, key, typed ? typed : null);
        toast(t('Saved'));
        return '';
      } catch (e: any) {
        const why = explain(e);
        if (e?.status === 401) unpair();
        else toast(why);
        // The TV refuses a value with a status in the four hundreds. No answer at all, or a fault
        // of the TV's own, is worth another try.
        if (e?.status >= 400 && e.status < 500) refused.set(at, value);
        if (!e?.status && st && movesOrigin(p.fetchHosts, st)) tookAddress(at, st, typed || null, mine, false);
        return why;
      }
    });
  }
  /**
   * Saves what is typed for a plugin's settings and waits for every change to them that is still
   * going out. It answers false, having said why, when a save failed. A field the keyboard is in
   * is finished first.
   */
  async function settled(p: Plugin, mine: Drafts): Promise<boolean> {
    for (;;) {
      const keys = Object.keys(mine).filter((key) => unsaved(p, key, mine));
      waitingOnField = keys.some((key) => typing(key, mine));
      if (waitingOnField) {
        await pause(200);
        continue;
      }
      if (keys.length > 0) {
        const why = (await Promise.all(keys.map((key) => commit(p, key, mine)))).find(Boolean);
        // The reason comes after every other save's word, so it is the one left to read.
        if (why) {
          toast(why);
          return false;
        }
        continue;
      }
      const out = p.settings.flatMap((s) => goingOut(`${p.id} ${s.key}`) ?? []);
      if (out.length === 0) return true;
      await Promise.all(out);
    }
  }
  /** Every change to a plugin's settings that is on its way to the TV: typed, picked or removed. */
  function onTheirWay(p: Plugin): Promise<unknown>[] {
    const typed = [...sending].filter(([at]) => at.startsWith(`${p.id} `)).map(([, save]) => save.saved);
    return [...typed, ...p.settings.flatMap((s) => goingOut(`${p.id} ${s.key}`) ?? [])];
  }
  let signingOut = $state(false);
  /**
   * Signs a plugin out once what is on its way for its settings is with the TV, so the refresh
   * that follows does not sign in again with a password that is being taken away. A value the
   * TV refuses says so itself and does not stand in the way. One sign-out at a time.
   */
  async function signOut(p: Plugin) {
    if (signingOut) return;
    signingOut = true;
    // A tap can leave the keyboard in a field, whose save then sets out with the others.
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    try {
      for (let out = onTheirWay(p); out.length > 0; out = onTheirWay(p)) await Promise.allSettled(out);
      await command(p, 'sign-out');
    } finally {
      signingOut = false;
    }
  }
  /** Whether Turn on can be pressed: every setting the plugin needs is saved or typed. */
  let ready = $derived(!!current && complete(current.settings, drafts));
  let turning = $state(false);
  /** Turns a plugin on. What is still in its fields is saved first, so one tap does both. */
  async function turnOn(p: Plugin) {
    if (turning) return;
    turning = true;
    // A tap can leave the keyboard in a field, and a password would then wait on it for ever.
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    // The plugin's own drafts, since another plugin's page may be open before the saves are done.
    const mine = drafts;
    const pending = () => Object.keys(mine).filter((key) => unsaved(p, key, mine));
    // The changes to the plugin's settings still going out, from this visit or another.
    const out = () => p.settings.flatMap((s) => goingOut(`${p.id} ${s.key}`) ?? []);
    try {
      // What is typed while the saves are out or the list is read is saved too, so nothing is
      // on its way when the plugin is turned on.
      let list: Plugin[] | undefined;
      for (;;) {
        if (!(await settled(p, mine))) return;
        // Saving an address can take a password with it, so the TV is asked how the plugin stands.
        // It is asked whether or not the page is still in view, and a failure says its own reason.
        const before = taken;
        list = await act('', () => api.plugins());
        if (!list) return;
        // A change the TV took during the read may not be in the list, which is then read again.
        if (pending().length === 0 && out().length === 0 && taken === before) break;
      }
      if (list.find((plugin) => plugin.id === p.id)?.configured) await command(p, 'enable');
      else toast(t('Fill in the settings, then turn it on.'));
    } finally {
      turning = false;
    }
  }
  async function removeSecret(p: Plugin, key: string) {
    const at = `${p.id} ${key}`;
    const mine = drafts;
    // What is typed for the setting goes with what is saved, and at once. What the TV was known
    // to hold is forgotten, so the same value typed again counts as unsaved.
    delete mine[key];
    landed.delete(at);
    const turn = take(at, mine, true);
    if (turn === null) return;
    // Translators: said once a saved password, key or address has been removed from the TV
    if (await inTurn(at, turn, () => done(t('Removed'), () => api.pluginSetting(p.id, key, null)))) {
      taken++;
      const st = p.settings.find((s) => s.key === key);
      if (st && movesOrigin(p.fetchHosts, st)) tookAddress(at, st, null, mine);
    }
    load();
  }
  /**
   * Saves a switch or a choice in its turn. What was picked shows until the TV has answered and
   * a list asked for after that is shown, so a slow or refused save leaves no older value on screen.
   */
  async function set(p: Plugin, key: string, value: string) {
    const at = `${p.id} ${key}`;
    const mine = picked;
    const turn = take(at, drafts);
    if (turn === null) return;
    mine[key] = value;
    if (await inTurn(at, turn, () => act(t('Saved'), () => api.pluginSetting(p.id, key, value).then(() => true)))) taken++;
    // A newer pick is still on its way when this is not the newest, and goes on showing.
    if (newest(at, turn)) landed.set(at, { mine, key, value, after: reads });
    load();
  }
  // One install at a time, from a file or a link, and both end the same way: on the plugin's page.
  async function installWith(f: () => Promise<Plugin>): Promise<boolean> {
    if (installing) return false;
    installing = true;
    const p = await act('', f);
    installing = false;
    if (!p) return false;
    toast(t('{plugin} installed', { plugin: p.name }));
    go('plugins', p.id);
    return true;
  }
  async function install(e: Event) {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (file) await installWith(() => api.installPlugin(file));
  }
  async function installUrl() {
    const link = url.trim();
    if (link && (await installWith(() => api.installPluginUrl(link)))) url = '';
  }
  /** A plugin's text split into words and the links in it, so a sign-in address can be tapped. A
   *  bare name counts only with a path after it, so a file name such as guide.xml stays text. In
   *  `help`, an address that only shows what one looks like stays text too. */
  function linked(text: string, help = false): { text: string; href?: string }[] {
    const parts: { text: string; href?: string }[] = [];
    // Chinese sets no space after an address, so its letters and full-width marks end one.
    const link = /https?:\/\/[^\s\p{Script=Han}\u3000-\u303f\uff00-\uffef]+|\b(?:[a-z0-9-]+\.)+[a-z]{2,}\/[^\s\p{Script=Han}\u3000-\u303f\uff00-\uffef]*/giu;
    let last = 0;
    for (const m of text.matchAll(link)) {
      let found = m[0];
      // Punctuation that ends the sentence is not part of the address.
      while (/[.,;:)!?…”]$/.test(found)) found = found.slice(0, -1);
      if (!found || /^https?:\/\/$/i.test(found) || (help && example(found))) continue;
      const start = m.index ?? 0;
      if (start > last) parts.push({ text: text.slice(last, start) });
      parts.push({ text: found, href: /^https?:\/\//i.test(found) ? found : `https://${found}` });
      last = start + found.length;
    }
    if (last < text.length) parts.push({ text: text.slice(last) });
    return parts;
  }
  /** Whether an address only shows what one looks like: a made-up home address or name. */
  function example(address: string) {
    const name = host(/^https?:\/\//i.test(address) ? address : `https://${address}`).replace(/:\d+$/, '');
    return /^(localhost|192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|(.+\.)?example(\.[a-z]+)?)$/i.test(name);
  }
  /** A setting's help as the lines before its steps and the steps, which are the lines numbered "1.", "2." and so on. */
  function steps(help: string): { intro: string; steps: string[] } {
    const lines = help.split('\n').map((line) => line.trim()).filter(Boolean);
    const first = lines.findIndex((line) => /^\d+\.\s/.test(line));
    if (first < 0 || !lines.slice(first).every((line) => /^\d+\.\s/.test(line))) return { intro: lines.join('\n'), steps: [] };
    return { intro: lines.slice(0, first).join('\n'), steps: lines.slice(first).map((line) => line.replace(/^\d+\.\s+/, '')) };
  }
  /** What stands in the field of a secret that has a value saved. */
  function savedHint() {
    // Translators: stands in a password field that already has a value saved
    return t('•••••••• (saved)');
  }
  /** The list's order: what is on or waiting on the person first, then the rest, each by name. */
  let listed = $derived.by(() => {
    const first = (p: Plugin) => (p.enabled || p.updateAsksToReach?.length ? 0 : 1);
    return [...plugins].sort((a, b) => first(a) - first(b) || a.name.localeCompare(b.name, app.state?.device.lang));
  });
  /** Where a link leads, for its button, or the link itself when it cannot be read. */
  function host(link: string) {
    try { return new URL(link).host; } catch { return link; }
  }
  function status(p: Plugin) {
    // A plugin waiting on you is not a problem: a sign-in when there is a page or a code.
    // Translators: a plugin's state, in a small label beside its name: it waits for a sign-in, or for its settings
    if (p.enabled && p.ask) return { text: p.ask.link || p.ask.code ? t('Sign in') : t('Needs setup'), cls: 'ask' };
    // Translators: a plugin's state, in a small label beside its name: its last try failed
    if (p.enabled && p.lastError) return { text: t('Problem'), cls: 'bad' };
    // Translators: the state of a plugin or of one of its settings: turned on
    // Translators: a plugin's state in the list: it is turned on.
    if (p.enabled) return { text: tc('a plugin', 'On'), cls: 'on' };
    // As on the TV, an update's ask comes before a setting still to fill in.
    if (p.updateAsksToReach?.length) return { text: t('Turned off by its update'), cls: 'ask' };
    if (!p.configured) return { text: t('Needs setup'), cls: '' };
    // Translators: the state of a plugin or of one of its settings: turned off
    // Translators: a plugin's state in the list: it is turned off.
    return { text: tc('a plugin', 'Off'), cls: '' };
  }
  /** Where a plugin may connect, as a sentence; a host it names is shown as it is. */
  function reachText(p: Plugin) {
    const parts: string[] = [];
    for (const h of p.fetchHosts) {
      let part: string | undefined;
      if (h.startsWith('$')) {
        const setting = p.settings.find((s) => s.key === h.slice(1));
        // Translators: a place a plugin may connect to, listed in "It can reach {places}."; {setting} is the label of one of its settings
        part = setting ? t('what you enter in {setting}', { setting: setting.label }) : undefined;
      }
      // Translators: a place a plugin may connect to, listed in "It can reach {places}."
      else if (h === '*') part = t('any public site');
      // Translators: a place a plugin may connect to, listed in "It can reach {places}."
      else if (h === 'local-network') part = t('devices on your home network');
      // Translators: a place a plugin may connect to, listed in "It can reach {places}."
      else if (h === 'localhost' || h === '127.0.0.1' || h === '::1') part = t('this TV');
      else part = h;
      if (part && !parts.includes(part)) parts.push(part);
    }
    if (parts.length === 0) return t('It can reach nothing.');
    const places = list(parts);
    // Translators: {places} lists where a plugin may connect, such as "example.com and devices on your home network"
    return p.selfSignedServers ? t("It can reach {places}, accepting a home server's own certificate.", { places }) : t('It can reach {places}.', { places });
  }
  /** How often a plugin fetches again, as a sentence. */
  function refreshText(p: Plugin) {
    if (p.refreshSeconds) return tn(p.refreshSeconds, "It refreshes every {n} second while Lounge is on the TV's screen.", "It refreshes every {n} seconds while Lounge is on the TV's screen.");
    return tn(p.refreshMinutes, 'It refreshes every {n} minute while the TV is on.', 'It refreshes every {n} minutes while the TV is on.');
  }
</script>

{#snippet words(text: string)}{#each linked(text, true) as part, i (i)}{#if part.href}<a href={part.href} target="_blank" rel="noopener">{part.text}</a>{:else}{part.text}{/if}{/each}{/snippet}

<main class="page" onpointerdowncapture={() => (tappedAt = Date.now())} onkeydowncapture={() => (tappedAt = Date.now())}>
  {#if id && !current}
    <button class="btn ghost back" onclick={() => goBack('plugins')}>← {t('Plugins')}</button>
    <p class="empty">{loaded ? t("That plugin isn't installed on the TV any more.") : app.away ? t("The TV isn't answering, so this plugin can't be shown yet.") : t('Reading the plugin from the TV…')}</p>
  {:else if current}
    {@const s = status(current)}
    <header class="page-head">
      <div>
        <button class="btn ghost back" onclick={() => goBack('plugins')}>← {t('Plugins')}</button>
        <h1>{current.name}</h1>
        <!-- Translators: {version} is a plugin's version number and {publisher} is who made it -->
        <p class="meta">{current.publisherName ? t('Version {version}, by {publisher}', { version: current.version, publisher: current.publisherName }) : t('Version {version}', { version: current.version })}</p>
      </div>
      <span class="pill {s.cls}">{s.text}</span>
    </header>

    {#if current.description}<p class="dust">{current.description}</p>{/if}

    <section class="card status">
      {#if current.enabled && current.ask}
        {@const ask = current.ask}
        {#if ask.link || ask.code}
          <p class="houselight">{t('Sign in')}</p>
          {#if ask.link}
            <!-- Translators: a button; {page} is the name or address of a sign-in page -->
            <a class="btn primary" href={ask.link} target="_blank" rel="noopener">{t('Open {page}', { page: ask.linkText ?? host(ask.link) })}</a>
            <!-- Translators: between the button "Open {page}" and a sign-in code set large below: open the page and enter the code -->
            {#if ask.code}<p class="dust">{t('and enter')}</p>{/if}
          {:else if ask.after}
            <p class="dust">{ask.after}</p>
          {/if}
          {#if ask.code}<p class="code">{ask.code}</p>{/if}
          {#if ask.link && ask.after}<p class="dust">{ask.after}</p>{/if}
          {#if ask.watched}<p class="caption">{t('The TV carries on by itself once you have signed in.')}</p>{/if}
        {:else}
          <p class="houselight">{#each linked(ask.say) as part, i (i)}{#if part.href}<a href={part.href} target="_blank" rel="noopener">{part.text}</a>{:else}{part.text}{/if}{/each}</p>
        {/if}
      {:else if current.enabled && current.lastError}
        <p class="ember">{#each linked(current.lastError) as part, i (i)}{#if part.href}<a href={part.href} target="_blank" rel="noopener">{part.text}</a>{:else}{part.text}{/if}{/each}</p>
      {:else if current.enabled && current.lastRefreshMs}
        {#if current.kinds.includes('assistant') && !current.items}
          <!-- Translators: for the plugin that reaches an AI model, which brings no items; {when} is how long ago, such as "3 minutes ago" or "just now" -->
          <p class="signal">{t("The AI model's server answered {when}", { when: ago(current.lastRefreshMs) })}</p>
        {:else}
          <!-- Translators: how many items a plugin brought; {when} is how long ago, such as "3 minutes ago" or "just now" -->
          <p class="signal">{tn(current.items, '{n} item, refreshed {when}', '{n} items, refreshed {when}', { when: ago(current.lastRefreshMs) })}</p>
        {/if}
      {:else if current.enabled}
        <p class="dust">{t('Fetching for the first time…')}</p>
      {:else if current.updateAsksToReach?.length}
        <!-- Translators: {places} lists the sites a plugin's update wants to connect to -->
        <p class="houselight">{t('Turned off by its update, which also asks to reach {places}.', { places: list(current.updateAsksToReach) })}</p>
      {:else if !current.configured}
        <p class="houselight">{t('Fill in the settings, then turn it on.')}</p>
      {:else}
        <p class="dust">{tc('a plugin', 'Off')}</p>
      {/if}
      {#if current.note}<p class="houselight">{current.note}</p>{/if}
      <div class="status-actions">
        <!-- Translators: buttons that turn a plugin off or on; "Allow" lets its update connect to what it asks for -->
        <button class="btn {current.enabled ? '' : 'primary'}" disabled={!current.enabled && (turning || !ready)} onclick={() => (current!.enabled ? command(current!, 'disable') : turnOn(current!))}>{current.enabled ? t('Turn off') : current.updateAsksToReach?.length ? t('Allow and turn on') : t('Turn on')}</button>
        {#if current.enabled}<button class="btn" disabled={current.refreshing} onclick={() => command(current!, 'refresh')}>{current.refreshing ? t('Refreshing…') : t('Refresh now')}</button>{/if}
        <!-- Translators: a button beside a sign-in code: has the plugin ask its service for another code -->
        {#if current.enabled && current.ask?.newCode}<button class="btn" onclick={() => command(current!, 'new-code')}>{t('Get a new code')}</button>{/if}
        {#if current.canSignOut}
          <!-- Translators: a button that has the TV forget the account a plugin is signed in with, what it turns into to ask again, and what it says under itself while it asks; the settings are the plugin's own -->
          <Confirm label={t('Sign out')} confirm={t('Yes, sign out')} note={t('The settings stay as they are. A password saved there signs in again.')} disabled={signingOut} onconfirm={() => signOut(current!)} />
        {/if}
        <!-- Translators: under the Turn on button while it waits for a setting that is still being typed; "it" is the plugin -->
        {#if turning && waitingOnField}<p class="caption wait" role="status">{t('Finish typing and leave the field, and it turns on.')}</p>{/if}
      </div>
    </section>

    {#if current.settings.length}
      <section class="section">
        <div class="section-head"><h3>{t('Settings')}</h3></div>
        {#each current.settings as st (st.key)}
          <div class="field">
            <!-- Translators: {label} is the label of a setting that may be left empty -->
            <label for={st.key}>{st.required || st.kind === 'toggle' || st.kind === 'choice' ? st.label : t('{label} (optional)', { label: st.label })}</label>
            {#if st.kind === 'toggle'}
              {@const on = (picked[st.key] ?? st.value ?? st.defaultValue) === 'true'}
              <button id={st.key} class="list-row" role="switch" aria-checked={on} aria-label={st.label} onclick={() => set(current!, st.key, on ? 'false' : 'true')}>
                <span class="grow title" aria-hidden="true">{on ? t('On') : t('Off')}</span><span class="toggle" class:on></span>
              </button>
            {:else if st.kind === 'choice'}
              <select id={st.key} value={picked[st.key] ?? st.value ?? st.defaultValue ?? ''} onchange={(e) => set(current!, st.key, e.currentTarget.value)}>
                {#each st.options ?? [] as option (option.value)}
                  <option value={option.value}>{option.label}</option>
                {/each}
              </select>
            {:else if st.kind === 'list'}
              <textarea
                id={st.key}
                rows="4"
                placeholder={st.defaultValue ?? ''}
                value={drafts[st.key] ?? st.value ?? ''}
                data-saved={st.value ?? ''}
                oninput={(e) => (drafts[st.key] = (e.target as HTMLTextAreaElement).value)}
                onblur={() => commit(current!, st.key)}
                autocapitalize="off" spellcheck="false"
              ></textarea>
            {:else}
              <input
                id={st.key}
                type={st.kind === 'password' ? 'password' : st.kind === 'url' || st.kind === 'secret_url' ? 'url' : st.kind === 'number' ? 'number' : 'text'}
                placeholder={secret(st) && st.hasValue ? savedHint() : (st.defaultValue ?? '')}
                min={st.kind === 'number' ? (st.min ?? undefined) : undefined}
                max={st.kind === 'number' ? (st.max ?? undefined) : undefined}
                step={st.kind === 'number' ? 'any' : undefined}
                value={drafts[st.key] ?? st.value ?? ''}
                data-saved={st.value ?? ''}
                oninput={(e) => (drafts[st.key] = (e.target as HTMLInputElement).value)}
                onblur={() => commit(current!, st.key)}
                onkeydown={(e) => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); }}
                autocapitalize="off" autocorrect="off" spellcheck="false"
              />
            {/if}
            {#if st.help}
              {@const help = steps(st.help)}
              {#if help.intro}<p class="caption help">{@render words(help.intro)}</p>{/if}
              {#if help.steps.length}
                <ol class="caption steps">{#each help.steps as step, n (n)}<li>{@render words(step)}</li>{/each}</ol>
              {/if}
            {/if}
            {#if secret(st) && st.hasValue}
              <!-- Translators: a button under a field that has a password, key or address saved on the TV, and what it turns into to ask again -->
              <div class="remove"><Confirm quiet label={t('Remove what is saved')} confirm={tc('what is saved', 'Yes, remove it')} onconfirm={() => removeSecret(current!, st.key)} /></div>
            {/if}
          </div>
        {/each}
      </section>
    {/if}

    <section class="section">
      <!-- Translators: the heading over what a plugin has written down while working, and the button that hides or shows it -->
      <div class="section-head"><h3>{t('Log')}</h3><button class="btn ghost" onclick={() => { showLog = !showLog; load(); }}>{showLog ? tc('log', 'Hide') : tc('log', 'Show')}</button></div>
      {#if showLog}
        <pre class="log">{log.length ? log.map((l) => l.replace(/^\d+ /, '')).join('\n') : t('Nothing logged yet.')}</pre>
      {/if}
    </section>

    <section class="section">
      <!-- Translators: {key} is the first eight characters of the key the plugin's publisher signs with -->
      <p class="caption">{sentences(reachText(current), current.told ? t('It is told what you mark as watched or hide.') : '', refreshText(current), t('Updates are taken only from its publisher, whose key starts {key}.', { key: `${current.publisher.slice(0, 4)} ${current.publisher.slice(4, 8)}` }))}</p>
      {#if !current.builtIn}<Confirm label={t('Remove plugin')} confirm={t('Yes, remove it and its settings')} onconfirm={() => command(current!, 'remove')} />{/if}
    </section>
  {:else}
    <header class="page-head"><div><p class="meta">{app.state?.device.name ?? t('Your TV')}</p><h1>{t('Plugins')}</h1></div></header>
    <p class="dust">{t('They add rows, channels and guide data from your services. Each plugin can reach only the places it names, and sees only its own settings.')}</p>

    <section class="list">
      {#each listed as p (p.id)}
        {@const s = status(p)}
        <button class="list-row plugin" onclick={() => go('plugins', p.id)}>
          {#if p.iconPath && !lost.includes(p.iconPath)}<img class="plugin-icon" src={art(p.iconPath)} alt="" loading="lazy" onerror={() => (lost = [...lost, p.iconPath!])} />{:else}<span class="glyph" aria-hidden="true"><Icon name="plugin" size={24} /></span>{/if}
          <!-- Translators: under the name of a plugin that is on: how many things it brings to the TV -->
          <div class="grow"><div class="title">{p.name}</div><div class="caption about">{p.enabled && p.items ? tn(p.items, '{n} item', '{n} items') : p.description}</div></div>
          <span class="pill {s.cls}">{s.text}</span>
        </button>
      {/each}
      {#if !loaded}
        <p class="empty">{app.away ? t("The TV isn't answering, so its plugins can't be listed yet.") : t('Reading the plugins on the TV…')}</p>
      {:else if plugins.length === 0}
        <p class="empty">{t('No plugins yet. Install one below.')}</p>
      {/if}
    </section>

    <section class="card install">
      <h3>{t('Install a plugin')}</h3>
      <p class="caption">{bundle[0]}<code>.lgp</code>{bundle[1]}</p>
      <button class="btn" disabled={installing} onclick={() => picker?.click()}>{installing ? t('Installing…') : t('Choose file')}</button>
      <input type="file" accept=".lgp,application/zip" onchange={install} hidden bind:this={picker} />
      <div class="url-row">
        <input placeholder="https://…/plugin.lgp" bind:value={url} inputmode="url" autocapitalize="off" aria-label={t('Link to a plugin')} />
        <button class="btn primary" onclick={installUrl} disabled={installing || !url.trim()}>{installing ? t('Installing…') : t('Install')}</button>
      </div>
    </section>
  {/if}
</main>

<style>
  .ember a, .houselight a, .caption a { text-decoration: underline; text-underline-offset: 3px; word-break: break-all; }
  .help { white-space: pre-line; }
  .plugin-icon { width: 32px; height: 32px; border-radius: 8px; object-fit: cover; flex: none; }
  .list-row .glyph { width: 32px; height: 32px; display: grid; place-items: center; }
  .about { display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .list-row .pill { flex: none; }
  /* A status too long to sit beside the plugin's name goes under it, in line with it. */
  .list-row.plugin { flex-wrap: wrap; row-gap: 6px; padding-left: calc(16px + 32px + 14px); }
  .list-row.plugin .grow { flex-basis: min-content; max-width: 100%; }
  .list-row.plugin .glyph, .list-row.plugin .plugin-icon { margin-left: calc(-32px - 14px); }
  .steps { margin: 0; padding-left: 1.6em; display: flex; flex-direction: column; gap: 6px; }
  .steps a { word-break: normal; overflow-wrap: anywhere; }
  .code { font: 600 32px/1.1 ui-monospace, SFMono-Regular, Menlo, monospace; letter-spacing: 0.08em; color: var(--limelight); user-select: all; }
  .status .btn.primary { align-self: flex-start; }
  .back { padding: 0 12px; margin: 0 0 4px -12px; min-height: 44px; align-self: flex-start; }
  .remove { align-self: flex-start; margin-left: -8px; }
  .status { display: flex; flex-direction: column; gap: 12px; }
  .status-actions { display: flex; flex-wrap: wrap; gap: 10px; }
  .wait { flex-basis: 100%; }
  .log { margin: 0; padding: 12px; border-radius: var(--radius); background: var(--velvet); border: 1px solid var(--curtain-edge); font: 12px/1.5 ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--dust); white-space: pre-wrap; word-break: break-word; max-height: 40vh; overflow: auto; }
  .install { display: flex; flex-direction: column; gap: 12px; }
  .url-row { display: flex; gap: 8px; }
  .url-row input { flex: 1; min-height: 48px; padding: 0 14px; border-radius: var(--radius); background: var(--velvet); border: 1px solid var(--curtain-edge); color: var(--limelight); outline: none; min-width: 0; }
  code { font-family: ui-monospace, monospace; color: var(--limelight); }
</style>
