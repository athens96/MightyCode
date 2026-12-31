/** Between a read and the one that waited for it: long enough for the screen to draw that the first one ended. */
const GAP_MS = 100;

/**
 * MC-608: the reads of one poller, one at a time. A read under way is left to answer or to time out: a timer that cut it off every
 * few seconds kept a computer that does not answer "loading" for good. What moved or was asked for meanwhile is read once more after
 * it, a moment later, so the screen sees the first read end (its pull spinner stops, its error shows).
 */
export class ReadTurn {
  private controller: AbortController | undefined;
  private next: (() => void) | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;

  get busy(): boolean {
    return this.controller !== undefined;
  }

  /** Runs `next` once after the read under way; the last one given counts. */
  after(next: () => void): void {
    this.next = next;
  }

  /** Starts a read. Only when none is under way (`busy`). */
  start(read: (controller: AbortController) => Promise<void>): void {
    clearTimeout(this.timer);
    const controller = new AbortController();
    this.controller = controller;
    void read(controller).finally(() => {
      if (this.controller !== controller) return;
      this.controller = undefined;
      const next = this.next;
      this.next = undefined;
      if (next) this.timer = setTimeout(next, GAP_MS);
    });
  }

  /** The screen left or its computer changed: cuts the read off and forgets what was to follow. True when one was under way. */
  stop(): boolean {
    const controller = this.controller;
    this.controller = undefined;
    this.next = undefined;
    clearTimeout(this.timer);
    controller?.abort();
    return controller !== undefined;
  }
}
