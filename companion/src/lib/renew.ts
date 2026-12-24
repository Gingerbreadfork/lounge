// A page left open while Lounge on the TV is updated goes on running the script it came with.
// Once the TV names another version, the page loads again at a moment when that takes nothing
// from the person's hands.
import { inFlight } from './api';
import { layered } from './layers';

/** How long the page must be left alone before it may load again while it is in view. */
const IDLE_MS = 5000;
/** How often a page waiting to load again looks whether it may. */
const LOOK_MS = 2000;

/** The version of Lounge this page came from: the first one the TV named. */
let from: string | null = null;
let waiting: ReturnType<typeof setInterval> | undefined;
let touchedAt = Date.now();
/** The fingers and buttons that are down: each pointer with its kind. */
const down = new Map<number, string>();
/** Whether a file chooser opened from the page is still open. */
let choosing = false;

const touched = () => (touchedAt = Date.now());
const chooser = (e: Event) => e.target instanceof HTMLInputElement && e.target.type === 'file';
window.addEventListener('pointerdown', (e) => {
  // A first finger means no other finger is down, whatever became of earlier ones.
  if (e.isPrimary) for (const [id, kind] of down) if (kind === e.pointerType) down.delete(id);
  down.set(e.pointerId, e.pointerType);
  // A press on the page means no chooser is open over it.
  choosing = false;
  touched();
}, true);
for (const lifted of ['pointerup', 'pointercancel'] as const) window.addEventListener(lifted, (e) => { down.delete(e.pointerId); touched(); }, true);
for (const sign of ['pointermove', 'keydown', 'input', 'scroll']) window.addEventListener(sign, touched, { capture: true, passive: true });
window.addEventListener('click', (e) => { if (chooser(e)) choosing = true; }, true);
for (const closed of ['change', 'cancel']) window.addEventListener(closed, (e) => { if (chooser(e)) choosing = false; }, true);

/** Whether the keyboard is in a field, or a field holds text other than what its `data-saved` says the TV has. */
function typing(): boolean {
  const at = document.activeElement;
  if (at instanceof HTMLInputElement || at instanceof HTMLTextAreaElement || at instanceof HTMLSelectElement) return true;
  return [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input:not([type=file]), textarea')].some((field) => field.value !== (field.dataset.saved ?? ''));
}

/**
 * Whether loading again now would interrupt nothing: no finger down, no chooser open, nothing
 * typed, open over the page or on its way, and nothing shown that a page marks `data-keep`
 * because it cannot be had again.
 */
function resting(): boolean {
  if (down.size > 0 || choosing || layered() || typing() || inFlight() > 0 || document.querySelector('[data-keep]')) return false;
  return document.hidden || Date.now() - touchedAt >= IDLE_MS;
}

/**
 * Takes the version of Lounge the TV names. When it is no longer the one this page came from,
 * the page loads again as soon as it rests and `free` agrees.
 */
export function versionHeard(version: string, free: () => boolean) {
  from ??= version;
  if (version === from) {
    clearInterval(waiting);
    waiting = undefined;
    return;
  }
  waiting ??= setInterval(async () => {
    if (!free() || !resting()) return;
    // The page is asked for first, so a TV that has just gone does not leave the browser's own error page.
    const there = await fetch('/', { cache: 'no-store' }).then((res) => res.ok, () => false);
    if (there && free() && resting()) location.reload();
  }, LOOK_MS);
}
