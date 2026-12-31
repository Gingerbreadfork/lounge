// The TV's HTTP API. One bearer token, obtained by pairing, stored in localStorage and sent as a
// header. Pictures, the live socket and the backup load by URL, so they ride on a session cookie
// the TV sets once the token checks out; the token itself never goes into a URL.

import { t } from './lang.svelte';

export type Tile = {
  id: string; kind: 'POSTER' | 'LANDSCAPE' | 'APP_BANNER' | 'COMPACT' | string; title: string; subtitle?: string | null;
  artworkPath?: string | null; iconPath?: string | null; lightArgb: number; progress?: number | null;
  badge?: string | null; action: string; pinned: boolean; stagePinned: boolean;
  /** The picture is the owning app's banner, standing in for art the item did not bring. */
  borrowedArt?: boolean;
  /** What the tile says over a picture that already says some of the title; empty for nothing. */
  artTitle?: string | null;
  openedRank?: number | null; installedRank?: number | null;
  /** The app or plugin something to continue comes from, as the layout knows it, and its name. */
  provider?: string | null; providerName?: string | null;
  /** A control: the glyph drawn where a picture would go, and whether the thing is on. */
  glyph?: string | null; on?: boolean | null;
  /** The panel that adjusts a control, as its plugin's id, a colon and the panel's own id. */
  more?: string | null;
};
/**
 * What Ask AI answered on the TV. `kind` says how it ended: `told` and `here` are a sentence,
 * `here` with tiles under it, `did` is something done, `opened` something opened, `asks` a
 * question back on the TV, and `failed` no answer. `titles` are what it showed or opened.
 */
export type AskAnswer = { question?: string; kind: string; words?: string | null; titles?: string[] | null; model?: string | null };
/** What came of a question: the TV's answer, null when none came, and a note beside it. */
export type Asked = { answer: AskAnswer | null; note: string | null };
/** A picture a plugin keeps renewing, such as a camera, and where it is now. */
export type Live = { plugin: string; title: string; url: string };
/** What a press did: words to show, or a panel or a live picture for the phone to open. */
export type Pressed = { say?: string; sheet?: { plugin: string; id: string }; live?: Live };
/** One row of a plugin's panel. A step row says which of down, up and a press of its own it has. */
export type PanelRow = {
  id: string; kind: 'press' | 'step' | 'open' | 'confirm' | 'group' | 'text'; title: string;
  glyph?: string | null; subtitle?: string | null; value?: string | null; on?: boolean | null;
  down?: boolean; up?: boolean; press?: boolean; sheet?: string; ask?: string;
  /** What a row that asks first hands back with its yes: it stands for the question and what the yes does. */
  mark?: string;
};
export type Panel = { title: string; subtitle?: string | null; footnote?: string | null; rows: PanelRow[] };
/** One of the TV's power or input controls; `group` is the label it sits under, and `detail` says why it last failed. */
export type TvControl = { id: string; title: string; value?: string | null; group?: string | null; glyph: string; detail?: string | null };
/** One of the TV's settings in the TV's own words. A `switch` is set to "true" or "false", and a `colour` to any colour as #rrggbb. */
export type TvSetting = { key: string; title: string; about?: string | null; value: string; switch?: boolean; colour?: boolean; choices: { value: string; label: string }[] };
/** A group's `note` says something of all its settings, such as when they apply. */
export type TvSettings = { groups: { title: string; note?: string | null; settings: TvSetting[] }[] };
export type TvNotification = { key: string; app: string; title: string; text: string; postedAt: number; dismissible: boolean };
/** `on` is false while the TV is not reading notifications at all. */
export type TvNotifications = { on: boolean; list: TvNotification[] };
/** With a `note` there is nothing to press, and the note says how to set that up. */
export type TvControls = { note?: string | null; controls: TvControl[] };
export type Row = { id: string; title: string; kind: string; size: string; badge?: string | null; note?: string | null; tiles: Tile[] };
export type Spotlight = {
  id: string; kind: string; category: string; title: string; lines: string[]; progress?: number | null;
  artworkPath?: string | null; backdropPath?: string | null; lightArgb: number;
  primary: { label: string; action: string }; secondary?: { label: string; action: string } | null; explanation?: string | null;
  source?: string | null;
};
export type NowPlaying = {
  package: string; appLabel: string; title: string; subtitle?: string | null; artPath?: string | null; lightArgb: number;
  durationMs?: number | null; positionMs?: number | null; status: string; canPause: boolean; canPlay: boolean;
  canSkipNext: boolean; canSkipPrevious: boolean; updatedMs: number;
};
export type Snapshot = { revision: number; generatedAtMs: number; stage: { spotlights: Spotlight[]; strip: Tile[] }; rows: Row[]; nowPlaying?: NowPlaying | null };
/** The snapshot is null while the TV is shutting down. */
export type State = { device: { name: string; model: string; version: string; tier: string; lang?: string; ask?: boolean }; snapshot: Snapshot | null };
/** One row the home could show: whether it is on, and one line on what it holds. */
export type RowRef = { id: string; title: string; shown: boolean; chosen: boolean; count: number; detail: string };
export type NamedRef = { id: string; title: string; iconPath?: string | null };
export type AppRef = { package: string; title: string; iconPath?: string | null; pinned: boolean };
/** A group of apps: a row of its own on the TV, holding these packages in this order. */
export type GroupRef = { id: string; name: string; apps: string[] };
/** An app or plugin Continue watching draws on: how many titles it brings and whether it is shown. */
export type SourceRef = { id: string; title: string; iconPath?: string | null; count: number; shown: boolean };
export type Layout = {
  rowOrder: string[]; availableRows: RowRef[]; hidden: string[]; pinnedApps: string[]; stagePins: string[]; enabledChannels: number[];
  /** Rows shown or hidden by hand; a row not listed follows its default. */
  rowVisibility: Record<string, boolean>;
  apps: AppRef[]; hiddenItems: NamedRef[]; stageItems: NamedRef[];
  /** How many recently opened apps follow the pins in Your apps; zero keeps the row to pins. */
  recentApps: number;
  /** Apps and plugins left out of Continue watching, each as a tile's `provider`, and everything it draws on. */
  mutedProviders: string[]; continueSources: SourceRef[];
  /** Notice tiles the person chose not to see again, by id. */
  dismissedNotices: string[];
  /** The groups of apps the person made. */
  groups: GroupRef[];
  /** The apps that go by a name the person gave them, each by its package with its own name. */
  renamedApps: Record<string, string>;
};
/** A change to the layout. `hide` and `show` name the items hidden and shown again, `groups` holds only the groups changed, `newGroups` those made and `deletedGroups` the ids of those deleted. */
export type LayoutPatch = Partial<Omit<Layout, 'hidden'>> & { hide?: string[]; show?: string[]; newGroups?: GroupRef[]; deletedGroups?: string[]; appNames?: Record<string, string> };
export type PluginSetting = {
  key: string; label: string; kind: string; required: boolean; help?: string | null; defaultValue?: string | null; value?: string | null; hasValue: boolean;
  /** What a choice offers, in order. */
  options?: { value: string; label: string }[];
  /** The least and the most a number may be. */
  min?: number | null; max?: number | null;
};
/** A step a plugin waits on the person for, such as a sign-in. */
export type PluginAsk = { say: string; link?: string | null; linkText?: string | null; code?: string | null; after?: string | null; newCode?: boolean; watched?: boolean };
export type Plugin = {
  id: string; name: string; version: string; description: string; publisher: string; publisherName: string; kinds: string[];
  fetchHosts: string[]; selfSignedServers: boolean; enabled: boolean; builtIn: boolean; configured: boolean; refreshMinutes: number;
  /** Whether it is told what the person marks as watched or hides among its items. */
  told?: boolean;
  /** Its own icon, or that of an app on the TV it is for, as a file the TV serves. */
  iconPath?: string | null;
  /** Set for a plugin that follows things at home by the second; 0 otherwise. */
  refreshSeconds?: number;
  lastRefreshMs?: number | null; lastError?: string | null; ask?: PluginAsk | null; items: number; settings: PluginSetting[];
  /** Something the plugin says of what it shows, though nothing failed. */
  note?: string | null;
  /** Whether a refresh of the plugin is waiting or running. */
  refreshing?: boolean;
  /** Whether it keeps a sign-in on the TV that can be forgotten now. */
  canSignOut?: boolean;
  /** Where an update that turned the plugin off also asks to reach; empty otherwise. */
  updateAsksToReach?: string[];
};
export type Diagnostics = Record<string, string | number>;
export type Device = { id: string; name: string; createdMs: number; lastSeenMs: number; current: boolean };

const TOKEN_KEY = 'lounge.token';

export function token(): string | null {
  try { return localStorage.getItem(TOKEN_KEY); } catch { return null; }
}
export function setToken(held: string | null) {
  try { if (held) localStorage.setItem(TOKEN_KEY, held); else localStorage.removeItem(TOKEN_KEY); } catch { /* private mode */ }
}

/**
 * Whether the TV still takes this browser's session cookie. Only what loads by URL takes the
 * cookie, so a picture is asked for with no token and no path: the TV says "not found" to a
 * cookie it knows and refuses any other.
 */
export async function cookieKnown(): Promise<boolean> {
  try {
    return (await fetch('/api/art?path=', { cache: 'no-store' })).status === 404;
  } catch {
    return false;
  }
}

/** A request that failed, with a sentence to show for it. `status` is 0 when the TV did not answer. */
export class ApiError extends Error {
  constructor(public status: number, message: string) { super(message); }
}

/** What the phone says while the TV cannot be reached. */
export function away(): string {
  return t("Lounge on the TV isn't answering. Check the TV is on and this phone is on the same Wi-Fi.");
}
function slow(): string {
  return t('The TV took too long to answer. Check it is on, then try again.');
}
/** How long a request may take before the phone gives up on it; uploads and installs get longer. */
const WAIT_MS = 8000;
const UPLOAD_WAIT_MS = 120000;
/** The TV gives a plugin 15 s to answer a press or describe a panel. The phone waits a little longer,
 *  so it never gives up on something the TV is still doing. */
const PLUGIN_WAIT_MS = 18000;
/** A press in a panel the TV has forgotten since it was shown reads the panel again first. */
const PANEL_PRESS_WAIT_MS = 33000;
/** A TV control is tried for as long as the TV itself tries it. */
const CONTROL_WAIT_MS = 25000;
/** The TV waits 90 s for Ask AI to answer a question. The phone waits a little longer. */
const ASK_WAIT_MS = 100000;
/** A live picture's frame may take as long as the TV waits for the camera. */
const LIVE_WAIT_MS = 10000;

/** Told whenever the TV answers, or fails to, so the page can say when it is away. */
export const contact = { heard: () => {}, missed: () => {} };
/** Told when the TV answers a request, so a live socket waiting to try again tries now. */
let answered = () => {};

/** Whether the TV's text already reads as a sentence for a person rather than for a developer. */
function written(text: string): boolean {
  // A full-width mark ends only written text, and Chinese has no capitals to open with.
  return (/^[¿¡«„“"‹\s]*\p{Lu}.*[.?]$/su.test(text) || /[。？！]$/.test(text)) && !text.includes('Exception') && text.length <= 400;
}

/** The TV's own sentence for a failure, or one for its status when it sent none. */
function said(status: number, text: string): string {
  if (written(text)) return text;
  if (text) console.warn(`The TV answered ${status}: ${text}`);
  if (status === 401) return t('Pair this phone with the TV first.');
  if (status === 413) return t('That is too much to send to the TV at once.');
  if (status >= 500) return t('Lounge on the TV ran into a problem. Try again in a moment.');
  return t("The TV couldn't do that. Try again.");
}

/** The sentence for any failure, ready for a toast. */
export function explain(e: unknown): string {
  if (e instanceof ApiError) return e.message;
  console.warn(e);
  return t("That didn't work. Try again.");
}

/** A picture from the TV, sent with the token as every request is. */
async function picture(path: string): Promise<Blob> {
  const headers: Record<string, string> = {};
  const held = token();
  if (held) headers.Authorization = `Bearer ${held}`;
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), LIVE_WAIT_MS);
  try {
    const res = await fetch(path, { headers, signal: abort.signal, cache: 'no-store' });
    if (!res.ok) throw new ApiError(res.status, said(res.status, ''));
    return await res.blob();
  } catch (e) {
    if (e instanceof ApiError) throw e;
    throw new ApiError(0, abort.signal.aborted ? slow() : away());
  } finally {
    clearTimeout(timer);
  }
}

let calls = 0;
/** How many requests are on their way to the TV. */
export function inFlight(): number {
  return calls;
}

async function call<T>(method: string, path: string, body?: unknown, raw?: BodyInit, wait = WAIT_MS): Promise<T> {
  const headers: Record<string, string> = {};
  const held = token();
  if (held) headers.Authorization = `Bearer ${held}`;
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), wait);
  calls++;
  try {
    // Every answer says how the TV stands now, so none is kept. A browser that keeps answers
    // makes two reads of one address wait for each other, and a slow one then holds up the rest.
    const res = await fetch(path, { method, headers, body: raw ?? (body !== undefined ? JSON.stringify(body) : undefined), signal: abort.signal, cache: 'no-store' });
    const text = await res.text();
    contact.heard();
    answered();
    if (!res.ok) {
      let message = text;
      try { message = JSON.parse(text).error ?? text; } catch { /* plain text */ }
      throw new ApiError(res.status, said(res.status, String(message ?? '').trim()));
    }
    return (text ? JSON.parse(text) : undefined) as T;
  } catch (e) {
    if (e instanceof ApiError) throw e;
    if (e instanceof SyntaxError) throw new ApiError(500, said(500, ''));
    // The request never got an answer: the TV is off, asleep or on another network.
    contact.missed();
    throw new ApiError(0, abort.signal.aborted ? slow() : away());
  } finally {
    clearTimeout(timer);
    calls--;
  }
}

/** What the TV tells an address in the home, and how the last call went. */
export interface Tell {
  address: string | null;
  /** The names of everything the TV tells of. */
  events: string[];
  last: { event: string; atMs: number; ok: boolean; problem: string | null } | null;
}

/** Kids mode as the TV has it, with every app that could be allowed. */
export interface Kids {
  on: boolean;
  hasCode: boolean;
  /** The packages of the apps children may open. */
  apps: string[];
  /** When a reset started on the TV ends the mode, if one is under way. */
  resetAtMs: number | null;
  waitUntilMs: number | null;
  installed: { package: string; title: string }[];
  /** How long may be watched each day, in minutes, when there is a limit. */
  dailyMinutes?: number | null;
  /** Bedtime, each end in minutes after midnight. */
  bedtime?: KidsBedtime | null;
  /** The time left today, when there is a daily limit. */
  leftMs?: number | null;
  /** When the bedtime under way or the next one starts and ends. */
  bedtimeStartsMs?: number | null;
  bedtimeEndsMs?: number | null;
  /** Whether the mode rests now, its time up for today or at bedtime, and until when. */
  rest?: { bedtime: boolean; untilMs: number } | null;
  /** Whether the TV shows a 24-hour clock. */
  clock24h?: boolean;
  /** A time limit waits on the TV's clock, which changed and has not yet kept good time long enough. */
  clockWaiting?: boolean;
  /** A time limit is set but the TV's clock has never read a time that could be right. */
  clockUnset?: boolean;
  /** The TV started again and its clock is not yet confirmed, so the limits are off until it is. */
  clockAfterStart?: boolean;
}

export interface KidsBedtime {
  fromMinute: number;
  toMinute: number;
}

export const api = {
  pair: (code: string) => call<{ token: string; device: string }>('POST', '/api/pair', { code }),
  pairLink: (link: string) => call<{ token: string; device: string }>('POST', '/api/pair', { link }),
  session: () => call<void>('POST', '/api/session'),
  state: () => call<State>('GET', '/api/state'),
  key: (key: string) => call<void>('POST', '/api/key', { key }),
  text: (text: string) => call<void>('POST', '/api/text', { text }),
  /** Answers with what the press said, when it said anything. */
  open: (action: string) => call<{ say?: string } | undefined>('POST', '/api/open', { action }, undefined, PLUGIN_WAIT_MS),
  /** Presses a tile for this phone: a panel or a live picture comes back to be shown here. */
  press: (action: string) => call<Pressed | undefined>('POST', '/api/open', { action, here: true }, undefined, PLUGIN_WAIT_MS),
  panel: (plugin: string, id: string) => call<Panel>('GET', `/api/plugins/${encodeURIComponent(plugin)}/sheet?id=${encodeURIComponent(id)}`, undefined, undefined, PLUGIN_WAIT_MS),
  /**
   * Presses a row of a panel this phone was given: its own press, or a step down or up. A row
   * that asks first is pressed with `confirmed` and its mark, once its question has had a yes.
   */
  panelPress: (plugin: string, sheet: string, row: string, which: 'press' | 'down' | 'up' | 'confirmed', mark = '') =>
    call<Pressed>('POST', `/api/plugins/${encodeURIComponent(plugin)}/sheet`, { sheet, row, which, mark }, undefined, PANEL_PRESS_WAIT_MS),
  livePicture: (live: Live) => picture(`/api/plugins/${encodeURIComponent(live.plugin)}/picture?url=${encodeURIComponent(live.url)}`),
  /** A new address for a live picture whose address has stopped answering. */
  liveAgain: (live: Live) => call<{ url: string }>('POST', `/api/plugins/${encodeURIComponent(live.plugin)}/live`, { url: live.url }, undefined, PLUGIN_WAIT_MS),
  liveOnTv: (live: Live) => call<void>('POST', `/api/plugins/${encodeURIComponent(live.plugin)}/live`, { url: live.url, title: live.title, tv: true }, undefined, PLUGIN_WAIT_MS),
  tv: () => call<TvControls>('GET', '/api/tv'),
  tvControl: (id: string) => call<void>('POST', '/api/tv', { id }, undefined, CONTROL_WAIT_MS),
  launch: (pkg: string) => call<void>('POST', '/api/launch', { package: pkg }),
  search: (query: string) => call<void>('POST', '/api/search', { query }),
  /** Asks Ask AI on the TV and waits for its answer, which shows there too. */
  ask: (question: string) => call<Asked>('POST', '/api/ask', { question }, undefined, ASK_WAIT_MS),
  layout: () => call<Layout>('GET', '/api/layout'),
  setLayout: (l: LayoutPatch) => call<Layout>('PUT', '/api/layout', l),
  plugins: () => call<Plugin[]>('GET', '/api/plugins'),
  pluginCommand: (id: string, cmd: 'enable' | 'disable' | 'refresh' | 'new-code' | 'watch' | 'sign-out' | 'remove') => call<void>('POST', `/api/plugins/${encodeURIComponent(id)}/${cmd}`),
  pluginSetting: (id: string, key: string, value: string | null) => call<void>('PUT', `/api/plugins/${encodeURIComponent(id)}/settings`, { key, value }),
  pluginLog: (id: string) => call<string[]>('GET', `/api/plugins/${encodeURIComponent(id)}/log`),
  installPlugin: (file: File) => call<Plugin>('POST', '/api/plugins/install', undefined, file, UPLOAD_WAIT_MS),
  installPluginUrl: (url: string) => call<Plugin>('POST', '/api/plugins/install-url', { url }, undefined, UPLOAD_WAIT_MS),
  diagnostics: () => call<Diagnostics>('GET', '/api/diagnostics'),
  devices: () => call<Device[]>('GET', '/api/devices'),
  revokeDevice: (id: string) => call<void>('DELETE', `/api/devices/${encodeURIComponent(id)}`),
  settings: () => call<TvSettings>('GET', '/api/settings'),
  setSetting: (key: string, value: string) => call<void>('PUT', '/api/settings', { key, value }),
  notifications: () => call<TvNotifications>('GET', '/api/notifications'),
  /** Dismisses one notification on the TV, or with no key every one that can be. */
  dismissNotification: (key?: string) => call<void>('POST', '/api/notifications/dismiss', key === undefined ? {} : { key }),
  /** Shows a few words on the TV as a pop-up. */
  message: (text: string) => call<void>('POST', '/api/message', { text }),
  /** Whether a key for pop-ups from the home has been made. */
  alerts: () => call<{ keySet: boolean }>('GET', '/api/alerts'),
  /** A new key for pop-ups, shown this once. It retires any key before it. */
  newAlertKey: () => call<{ key: string }>('POST', '/api/alerts/key'),
  clearAlertKey: () => call<void>('DELETE', '/api/alerts/key'),
  testAlert: () => call<void>('POST', '/api/alerts/test'),
  tell: () => call<Tell>('GET', '/api/tell'),
  /** Sets the address the TV calls when something happens on it, or with null stops it calling. */
  setTell: (address: string | null) => call<Tell>('PUT', '/api/tell', { address }),
  /** Calls the address once now. It fails with the reason when the address does not take it. */
  testTell: () => call<void>('POST', '/api/tell/test', undefined, undefined, CONTROL_WAIT_MS),
  kids: () => call<Kids>('GET', '/api/kids'),
  /** Changes Kids mode and answers how it stands after. A paired phone needs no code for any of it. */
  setKids: (change: { on?: boolean; apps?: string[]; code?: string; cancelReset?: boolean; dailyMinutes?: number; bedtime?: KidsBedtime | null; moreMinutes?: number }) =>
    call<Kids>('PUT', '/api/kids', change),
  backupUrl: () => '/api/backup',
  restore: (json: string) => call<void>('POST', '/api/restore', undefined, json, UPLOAD_WAIT_MS),
  /** When the TV made each backup it keeps by itself, newest first. */
  keptBackups: () => call<number[]>('GET', '/api/backups'),
  restoreKept: (at: number) => call<void>('POST', `/api/backups/${at}/restore`, undefined, undefined, UPLOAD_WAIT_MS),
};

/** An enum name as the TV sends it ("AppBanner", "Live", "Playing") in the page's own form: "APP_BANNER". */
export function tag(name: string | null | undefined): string {
  return (name ?? '').replace(/([a-z0-9])([A-Z])/g, '$1_$2').toUpperCase();
}

/** Artwork files live on the TV; the server exposes them by path under this route. */
export function art(path: string | null | undefined): string | undefined {
  if (!path) return undefined;
  return `/api/art?path=${encodeURIComponent(path)}`;
}

/** The light the core falls back on is House's lamp; the phone's room is Dusk, so it shows its own. */
const CORE_FALLBACK_LIGHT = 0xf2b263;
const HOUSELIGHT = '#ffa86b';
const VELVET = '#120e27';
const LIMELIGHT = '#f6efe7';

/** A tile's or the spotlight's light as a CSS colour. */
export function light(v: number): string {
  const rgb = (v >>> 0) & 0xffffff;
  return rgb === CORE_FALLBACK_LIGHT ? HOUSELIGHT : `#${rgb.toString(16).padStart(6, '0')}`;
}

function luminance(hex: string): number {
  const channel = (i: number) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
}

function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
}

/** Velvet or limelight, whichever reads better on `hex`, for text that sits on a light. */
export function onLight(hex: string): string {
  return contrast(VELVET, hex) >= contrast(LIMELIGHT, hex) ? VELVET : LIMELIGHT;
}

/** The style for something lit by `v`: its light and the text colour that reads on it. */
export function lit(v: number): string {
  const l = light(v);
  return `--light: ${l}; --on-light: ${onLight(l)}`;
}

/** The live socket's close code for a phone the TV has forgotten. */
const UNPAIRED = 4401;
/** The TV sends this every few seconds between snapshots. */
const HEARTBEAT = 'ping';
/** A socket silent for this long counts as gone, though the browser may not have noticed. */
const SILENCE_MS = 15000;

/** Live snapshots over one WebSocket; reconnects with backoff until the TV has forgotten this
 *  phone, then calls `onUnpaired`. */
export function liveState(onState: (s: State) => void, onStatus: (connected: boolean) => void, onUnpaired: () => void): () => void {
  let ws: WebSocket | null = null;
  let closed = false;
  let delay = 1000;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let watchdog: ReturnType<typeof setTimeout> | undefined;
  let lastHeard = 0;
  let drop: (() => void) | null = null;
  /** Whether an answer from the TV has already brought this wait's try forward. */
  let early = false;
  const unpaired = () => {
    if (closed) return;
    closed = true;
    onUnpaired();
  };
  const connect = () => {
    if (closed) return;
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    let opened = false;
    const socket = new WebSocket(`${proto}://${location.host}/api/ws`);
    ws = socket;
    const ended = (code?: number) => {
      clearTimeout(watchdog);
      if (ws !== socket) return;
      ws = null;
      drop = null;
      onStatus(false);
      if (closed) return;
      if (code === UNPAIRED) { unpaired(); return; }
      // A refused socket looks the same as an unreachable TV. A new session tells a forgotten
      // phone apart, and renews the cookie if that was what failed.
      if (!opened) api.session().catch((err) => { if (err?.status === 401) unpaired(); });
      timer = setTimeout(() => { early = false; connect(); }, delay);
      delay = Math.min(delay * 2, 15000);
    };
    // A connection the TV stopped answering on can take minutes to close by itself, so it is let go at once.
    drop = () => {
      socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
      socket.close();
      ended();
    };
    const listen = () => {
      lastHeard = Date.now();
      clearTimeout(watchdog);
      watchdog = setTimeout(() => drop?.(), SILENCE_MS);
    };
    listen();
    socket.onopen = () => { opened = true; delay = 1000; early = false; listen(); onStatus(true); };
    socket.onmessage = (e) => {
      listen();
      contact.heard();
      if (e.data === HEARTBEAT) return;
      try { onState(JSON.parse(e.data)); } catch { /* ignore */ }
    };
    socket.onclose = (e) => ended(e.code);
    socket.onerror = () => socket.close();
  };
  // Coming back to the app, or to the network, tries at once rather than waiting out the backoff.
  const retry = () => {
    if (closed || document.hidden) return;
    if (ws && Date.now() - lastHeard > SILENCE_MS) drop?.();
    if (ws) return;
    clearTimeout(timer);
    delay = 1000;
    connect();
  };
  // A request the TV answers shows it is there, so the wait is cut short, once for each wait.
  answered = () => {
    if (closed || ws || early || document.hidden) return;
    early = true;
    clearTimeout(timer);
    connect();
  };
  document.addEventListener('visibilitychange', retry);
  window.addEventListener('online', retry);
  connect();
  return () => {
    closed = true;
    answered = () => {};
    clearTimeout(timer);
    clearTimeout(watchdog);
    document.removeEventListener('visibilitychange', retry);
    window.removeEventListener('online', retry);
    ws?.close();
  };
}
