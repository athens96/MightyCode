// What the 봇 tab keeps in this window's storage. The web client swaps this for one that keeps it in the page alone (MC-522).

/** The value kept under `key`, null when there is none or storage is off. */
export function keptPref(key: string): string | null {
  try { return window.localStorage.getItem(key); } catch { return null; }
}

export function keepPref(key: string, value: string) {
  try { window.localStorage.setItem(key, value); } catch { /* storage off: this session only */ }
}
