// What is typed for a plugin's settings before the TV has it.
import type { PluginSetting } from './api';

/** Whether what is saved for a setting is kept out of sight. */
export function secret(st: PluginSetting): boolean {
  return st.kind === 'password' || st.kind === 'secret_url';
}

/** What the TV is sent for what was typed. A password goes as typed, since spaces at its ends can be part of it. */
export function sent(st: PluginSetting | undefined, typed: string): string {
  return st?.kind === 'password' ? typed : typed.trim();
}

/**
 * Whether saving a setting can move where the plugin connects. The TV forgets a plugin's
 * passwords when it does, so such a setting is saved before them.
 */
export function movesOrigin(fetchHosts: string[], st: PluginSetting): boolean {
  return st.kind === 'url' || fetchHosts.includes(`$${st.key}`);
}

/** The host of a URL as the TV reads it: lowercased, without user name, port or brackets. */
function hostOf(url: string): string | null {
  const authority = url.split('://')[1]?.split(/[/?#]/)[0];
  const host = authority?.split('@').pop() ?? '';
  const name = host.startsWith('[') ? host.slice(1).split(']')[0] : host.split(':')[0];
  return name ? name.toLowerCase() : null;
}

/** Every host an address setting names: one address or several, each with or without its scheme. */
export function hosts(value: string): string[] {
  const parts = value.split(/[ ,;，；、\n\t]/).map((part) => part.trim()).filter(Boolean);
  return parts.flatMap((part) => hostOf(part) ?? hostOf(`http://${part}`) ?? []);
}

/**
 * Whether the TV forgets a plugin's passwords when an address goes from `before` to `after`. It
 * does when it held an address and the new one names a host the old did not, or names none.
 */
export function forgets(before: string | null, after: string | null): boolean {
  if (!before) return false;
  const [was, now] = [hosts(before), hosts(after ?? '')];
  return now.some((host) => !was.includes(host)) || (now.length === 0 && was.length > 0);
}

/** Whether a setting holds a value once what is typed for it has been saved. */
function filled(st: PluginSetting, typed: string | undefined): boolean {
  // A secret's field left empty keeps what is saved.
  if (typed === undefined || (secret(st) && !typed.trim())) return st.hasValue;
  return sent(st, typed) !== '';
}

/** Whether every setting a plugin needs is saved or typed, so it can be turned on. */
export function complete(settings: PluginSetting[], drafts: Record<string, string>): boolean {
  return settings.every((st) => !st.required || filled(st, drafts[st.key]));
}
