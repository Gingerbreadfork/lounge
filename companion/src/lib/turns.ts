// Every save and every removal of a plugin's setting takes a number, and those of one setting go
// to the TV one at a time. Only the newest is sent or remembered, so a late one never wins.

let turns = 0;
let visits = 0;
/** The visit to a plugin's page that each set of drafts belongs to, later visits higher. */
const visitOf = new WeakMap<object, number>();
/** A change to a setting: its number, the visit it was made in, and the change it was made over while that one waits. */
type Change = { turn: number; visit: number; before?: Change; removal: boolean; gaveUp?: boolean; sent?: boolean };
/** The newest change to each setting. */
const latest = new Map<string, Change>();
/** The last change to each setting to go out, which the next one waits for. */
const out = new Map<string, Promise<unknown>>();

/** Counts a new visit to a plugin's page, which types into `drafts`. */
export function visit(drafts: object) {
  visitOf.set(drafts, ++visits);
}

/** Whether `drafts` belong to a later visit than `than`. */
export function later(drafts: object | undefined, than: object): boolean {
  return !!drafts && (visitOf.get(drafts) ?? 0) > (visitOf.get(than) ?? 0);
}

/**
 * Takes the next number for a change to setting `at` made from `drafts`, a save or a `removal`.
 * It answers null when a later visit has changed the setting since, as what an earlier visit
 * typed is then out of date.
 */
export function take(at: string, drafts: object, removal = false): number | null {
  const made = visitOf.get(drafts) ?? 0;
  if ((latest.get(at)?.visit ?? 0) > made) return null;
  latest.set(at, { turn: ++turns, visit: made, before: latest.get(at), removal });
  return turns;
}

/**
 * Takes back the newest change to a setting, and with it every save the same visit made before
 * it that has not gone out, down to one that has, a removal or an earlier visit's change, which
 * is then the newest again. It answers true when that is a removal which gave up its turn.
 */
export function callBack(at: string, turn: number): boolean {
  const now = latest.get(at);
  if (now?.turn !== turn) return false;
  let back = now.before;
  while (back && back.visit === now.visit && !back.removal && !back.sent) back = back.before;
  if (back) latest.set(at, back);
  else latest.delete(at);
  return !!back?.removal && !!back.gaveUp;
}

/** Whether no change to the setting has been made since the one with this number. */
export function newest(at: string, turn: number): boolean {
  return latest.get(at)?.turn === turn;
}

/**
 * Sends a change to a setting once those before it are done. It answers null, and sends
 * nothing, when the change is no longer the newest by then.
 */
export function inTurn<T>(at: string, turn: number, send: () => Promise<T>): Promise<T | null> {
  const before = out.get(at);
  const done = (async () => {
    await before;
    const now = latest.get(at);
    if (now?.turn !== turn) {
      for (let made = now; made; made = made.before) if (made.turn === turn) made.gaveUp = true;
      return null;
    }
    // Once the newest goes out, nothing made before it can become the newest again.
    now.before = undefined;
    now.sent = true;
    return send();
  })();
  const kept = done.catch(() => null).finally(() => {
    if (out.get(at) === kept) out.delete(at);
  });
  out.set(at, kept);
  return done;
}

/** What is still going out for a setting, if anything, for whatever must follow it. */
export function goingOut(at: string): Promise<unknown> | undefined {
  return out.get(at);
}
