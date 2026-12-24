// What the page can tell of the browser it runs in.

/** Whether the page was opened from the Home Screen or as an installed app, not in a browser's tab. */
export function standalone(): boolean {
  return (navigator as { standalone?: boolean }).standalone === true || matchMedia('(display-mode: standalone)').matches;
}

/** The part of the browser's description of itself that `safari` reads. */
type Described = Pick<Navigator, 'userAgent' | 'platform' | 'maxTouchPoints'>;

/**
 * Whether the browser is Safari on an iPhone or iPad. An iPad calls itself a Mac and is known by
 * its touch screen. Other browsers there use Safari's words and add a name of their own.
 */
export function safari(described: Described = navigator): boolean {
  const ua = described.userAgent;
  const apple = /iPhone|iPad|iPod/.test(ua) || (described.platform === 'MacIntel' && described.maxTouchPoints > 1);
  return apple && /Version\/\S+.* Safari\//.test(ua) && !/(CriOS|FxiOS|EdgiOS|OPiOS|OPT|DuckDuckGo|Ddg|GSA|YaBrowser)\//.test(ua);
}
