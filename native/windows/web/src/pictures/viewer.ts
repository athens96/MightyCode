// The picture viewer's rules (PictureViewer.tsx), as the WinUI viewer keeps them (MainWindow.TranscriptImages.cs
// OpenTranscriptImage: − and + by 1.25 between 25% and 400%, 맞춤 back to the fitted size). Pure, for the tests.

/**
 * How the host finds a picture again (MainWindow.WebShell.cs `imageAction`), the same way its thumbnail or tile was fetched:
 * a pane's log picture by its hash (its `mightyimage` address, MC-330), a diagram step's by run, step and item id (`mightyImages`).
 * Never a path.
 */
export type PictureSource = { paneId: string; hash: string } | { paneId: string; runId: string; step: string; id: string };

/** The picture the viewer shows: the address the page already holds (a log picture's `mightyimage` one, a step's data URL), its name, and where the host finds it. */
export interface OpenPicture {
  url: string;
  alt: string;
  source: PictureSource;
}

/** The viewer's buttons the host answers (PaneView.TranscriptImageAction). */
export type PictureAction = 'copy' | 'save' | 'reveal' | 'openDefault';

export interface Size { width: number; height: number }
export interface Offset { x: number; y: number }

export const ZoomMin = 0.25;
export const ZoomMax = 4;
export const ZoomStep = 1.25;

/** A zoom kept between {@link ZoomMin} and {@link ZoomMax}. */
export function clampZoom(zoom: number): number {
  return Math.min(ZoomMax, Math.max(ZoomMin, zoom));
}

/** One − (direction −1) or + (1) press: 1.25 times smaller or larger, kept in range. */
export function stepZoom(zoom: number, direction: 1 | -1): number {
  return clampZoom(direction > 0 ? zoom * ZoomStep : zoom / ZoomStep);
}

/** The scale at which the whole picture fits the room, never larger than its own size (zoom 1 is this size). */
export function fitScale(picture: Size, room: Size): number {
  if (picture.width <= 0 || picture.height <= 0 || room.width <= 0 || room.height <= 0) return 1;
  return Math.min(1, room.width / picture.width, room.height / picture.height);
}

/** The picture's drawn size at `zoom` over its fitted size. */
export function drawnSize(picture: Size, room: Size, zoom: number): Size {
  const scale = fitScale(picture, room) * zoom;
  return { width: picture.width * scale, height: picture.height * scale };
}

/** A pan kept so the picture never leaves the room: none along a side where it fits, else at most its overhang either way. */
export function clampPan(offset: Offset, drawn: Size, room: Size): Offset {
  const limitX = Math.max(0, (drawn.width - room.width) / 2);
  const limitY = Math.max(0, (drawn.height - room.height) / 2);
  return { x: Math.min(limitX, Math.max(-limitX, offset.x)), y: Math.min(limitY, Math.max(-limitY, offset.y)) };
}

/** The zoom's words beside the buttons: a whole percent. */
export function zoomPercent(zoom: number): string {
  return Math.round(zoom * 100) + '%';
}

// ── object URL lifecycle & per-pane cleanup (MC-303) ──

/** True when `url` is a browser `blob:` object URL that requires `URL.revokeObjectURL`. */
export function isObjectUrl(url: string | null | undefined): url is string {
  return typeof url === 'string' && url.startsWith('blob:');
}

/** Revokes a `blob:` object URL safely (no-op for `data:` URLs, empty values, or environments without `URL.revokeObjectURL`). */
export function revokeObjectUrl(
  url: string | null | undefined,
  revokeFn: ((value: string) => void) | undefined = typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function' ? (u) => URL.revokeObjectURL(u) : undefined,
): boolean {
  if (!isObjectUrl(url) || !revokeFn) return false;
  try {
    revokeFn(url);
    return true;
  } catch {
    return false;
  }
}

/**
 * Tracks `blob:` object URLs held per pane so they are revoked when a pane closes or its image tiles unmount.
 * Reference-counted across panes so a URL shared by two panes is only revoked once the last holder releases it.
 */
export class ObjectUrlRegistry {
  private readonly byPane = new Map<string, Set<string>>();
  private readonly holders = new Map<string, Set<string>>();

  constructor(private readonly revokeFn?: (url: string) => void) {}

  get size(): number {
    return this.holders.size;
  }

  has(url: string): boolean {
    return this.holders.has(url);
  }

  track(paneId: string, url: string | null | undefined): boolean {
    if (!isObjectUrl(url)) return false;
    let paneSet = this.byPane.get(paneId);
    if (!paneSet) {
      paneSet = new Set();
      this.byPane.set(paneId, paneSet);
    }
    paneSet.add(url);
    let urlHolders = this.holders.get(url);
    if (!urlHolders) {
      urlHolders = new Set();
      this.holders.set(url, urlHolders);
    }
    urlHolders.add(paneId);
    return true;
  }

  untrackAndRevoke(paneId: string, url: string | null | undefined): boolean {
    if (!isObjectUrl(url)) return false;
    const paneSet = this.byPane.get(paneId);
    if (paneSet) {
      paneSet.delete(url);
      if (paneSet.size === 0) this.byPane.delete(paneId);
    }
    const urlHolders = this.holders.get(url);
    if (urlHolders) {
      urlHolders.delete(paneId);
      if (urlHolders.size > 0) return false;
      this.holders.delete(url);
    }
    return revokeObjectUrl(url, this.revokeFn);
  }

  releasePane(paneId: string): number {
    const urls = this.byPane.get(paneId);
    if (!urls) return 0;
    this.byPane.delete(paneId);
    let revoked = 0;
    for (const url of urls) {
      const urlHolders = this.holders.get(url);
      if (urlHolders) {
        urlHolders.delete(paneId);
        if (urlHolders.size > 0) continue;
        this.holders.delete(url);
      }
      if (revokeObjectUrl(url, this.revokeFn)) revoked += 1;
    }
    return revoked;
  }

  prunePanes(livePaneIds: ReadonlySet<string>): number {
    let revoked = 0;
    for (const paneId of [...this.byPane.keys()]) {
      if (!livePaneIds.has(paneId)) revoked += this.releasePane(paneId);
    }
    return revoked;
  }

  clear(): number {
    const all = [...this.holders.keys()];
    this.byPane.clear();
    this.holders.clear();
    let revoked = 0;
    for (const url of all) {
      if (revokeObjectUrl(url, this.revokeFn)) revoked += 1;
    }
    return revoked;
  }
}

export const paneObjectUrls = new ObjectUrlRegistry();

export function trackPaneObjectUrl(paneId: string, url: string | null | undefined): boolean {
  return paneObjectUrls.track(paneId, url);
}

export function untrackPaneObjectUrl(paneId: string, url: string | null | undefined): boolean {
  return paneObjectUrls.untrackAndRevoke(paneId, url);
}

export function releasePaneObjectUrls(paneId: string): number {
  return paneObjectUrls.releasePane(paneId);
}

export function prunePaneObjectUrls(livePaneIds: ReadonlySet<string>): number {
  return paneObjectUrls.prunePanes(livePaneIds);
}
