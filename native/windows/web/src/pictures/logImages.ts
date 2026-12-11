// MC-330: a pane's log picture is served as bytes on the host's `mightyimage` protocol; the page holds only its address
// (`<imageBase>/<paneId>/<hash>`, page_logs.rs), never a data URL.

interface Caller {
  call<T = unknown>(method: string, args?: unknown): Promise<T>;
}

let base: Promise<string | null> | null = null;

/** Where the picture addresses start, asked of the host once (null when it gives none; asked again next time). */
export function imageBase(bridge: Caller): Promise<string | null> {
  if (!base) {
    base = bridge.call<string | null>('imageBase').then((value) => (typeof value === 'string' && value.length > 0 ? value : null), () => null);
    void base.then((value) => {
      if (value === null) base = null;
    });
  }
  return base;
}

/** The address of pane `paneId`'s log picture `hash` under `root`. */
export function logImageUrl(root: string, paneId: string, hash: string): string {
  return root + '/' + encodeURIComponent(paneId) + '/' + encodeURIComponent(hash);
}

/** Forgets the asked base (tests). */
export function resetImageBase(): void {
  base = null;
}
