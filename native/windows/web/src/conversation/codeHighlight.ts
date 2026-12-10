import { BUNDLED_SHIKI_LANGUAGES } from '../panes/files/shikiLanguages';

/** The theme a reply's code block is coloured with: the file pane's dark Pierre theme, on the always-dark editor surface. */
export const CODE_THEME = 'pierre-dark';

/** Past these a block stays plain: colouring it on every streamed chunk would cost more than it shows. */
export const MAX_HIGHLIGHT_CHARS = 40_000;
export const MAX_HIGHLIGHT_LINES = 1_500;

/** Bounded LRU defaults for cached highlight results (MC-303). */
export const HIGHLIGHT_CACHE_MAX_ENTRIES = 200;
export const HIGHLIGHT_CACHE_MAX_BYTES = 2 * 1024 * 1024;

/** Debounce interval (ms) for re-colouring a streaming code block that grows chunk by chunk. */
export const HIGHLIGHT_DEBOUNCE_MS = 120;

const canonical: ReadonlyMap<string, string> = new Map(
  BUNDLED_SHIKI_LANGUAGES.flatMap((entry) => [entry.id, ...(entry.aliases ?? [])].map((name) => [name.toLowerCase(), entry.id] as const)),
);

export interface FenceLanguage {
  /** The word shown on the bar, as the fence wrote it (`ts`, `bash`), or null when the fence named none. */
  label: string | null;
  /** The bundled grammar it maps to, or null: the block is then drawn without colour. */
  grammar: string | null;
}

/** A fence's info string (` ```ts title=x `) → the bar's word and the bundled Shiki grammar, if any. */
export function fenceLanguage(info: string | null | undefined): FenceLanguage {
  const label = info?.split(/\s+/).find((word) => word.length > 0) ?? null;
  if (!label) return { label: null, grammar: null };
  return { label, grammar: canonical.get(label.toLowerCase()) ?? null };
}

/** A block's code without the trailing line ends a fence leaves. */
export function codeText(text: string): string {
  return text.replace(/[\r\n]+$/, '');
}

/** True when a block is small enough to colour. */
export function highlightable(text: string): boolean {
  if (text.length > MAX_HIGHLIGHT_CHARS) return false;
  let lines = 1;
  for (let at = text.indexOf('\n'); at !== -1; at = text.indexOf('\n', at + 1)) if (++lines > MAX_HIGHLIGHT_LINES) return false;
  return true;
}

/** One coloured run of a line. */
export interface CodeRun {
  text: string;
  color?: string;
  italic?: boolean;
  bold?: boolean;
}

/** Shiki's FontStyle bits. */
const Italic = 1;
const Bold = 2;

/** Shiki's per-line tokens → the runs a line draws; a line Shiki left empty stays an empty line. */
export function tokenLines(tokens: readonly (readonly { content: string; color?: string; fontStyle?: number }[])[]): CodeRun[][] {
  return tokens.map((line) => line.map((token) => {
    const run: CodeRun = { text: token.content };
    if (token.color) run.color = token.color;
    if (token.fontStyle && token.fontStyle & Italic) run.italic = true;
    if (token.fontStyle && token.fontStyle & Bold) run.bold = true;
    return run;
  }));
}

/** Plain code split into lines of one uncoloured run each, for a block not (yet) coloured. */
export function plainLines(text: string): CodeRun[][] {
  return text.split(/\r?\n/).map((line) => (line.length > 0 ? [{ text: line }] : []));
}

/**
 * Keeps previously highlighted lines for the already-coloured prefix of a growing streamed code block
 * and appends plain runs for the newly arrived tail, preventing colour flicker until the next highlight arrives.
 */
export function mergeStreamedLines(
  prevCode: string,
  prevLines: readonly (readonly CodeRun[])[],
  nextCode: string,
): CodeRun[][] {
  if (nextCode === prevCode) return prevLines.map((line) => [...line]);
  if (prevCode.length === 0 || prevLines.length === 0 || !nextCode.startsWith(prevCode)) {
    return plainLines(nextCode);
  }
  const tail = nextCode.slice(prevCode.length);
  const tailLines = plainLines(tail);
  const out: CodeRun[][] = prevLines.slice(0, -1).map((line) => [...line]);
  const lastPrev = prevLines[prevLines.length - 1] ?? [];
  const firstTail = tailLines[0] ?? [];
  out.push([...lastPrev, ...firstTail]);
  for (let i = 1; i < tailLines.length; i++) {
    out.push(tailLines[i]!);
  }
  return out;
}

// ── hashing & bounded LRU cache (keyed by language, theme, text hash) ──

/** Fast deterministic dual-32-bit FNV-1a hash + length for cache keys. */
export function hashCodeText(text: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x01000193;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    h1 ^= c;
    h1 = Math.imul(h1, 0x01000193);
    h2 ^= c + (i & 0xff);
    h2 = Math.imul(h2, 0x85ebca6b);
  }
  return `${(h1 >>> 0).toString(16)}:${(h2 >>> 0).toString(16)}:${text.length}`;
}

export function highlightCacheKey(grammar: string, theme: string, text: string): string {
  return `${grammar}\0${theme}\0${hashCodeText(text)}`;
}

/** Estimates memory footprint of a tokenized `CodeRun[][]` result in bytes (strings + run objects). */
export function estimateRunsBytes(lines: readonly (readonly CodeRun[])[]): number {
  let total = 64 + lines.length * 32;
  for (const line of lines) {
    for (const run of line) {
      total += 48 + run.text.length * 2 + (run.color ? run.color.length * 2 : 0);
    }
  }
  return total;
}

interface CacheEntry {
  lines: CodeRun[][];
  bytes: number;
  panes: Set<string> | null;
}

/** Bounded LRU cache for Shiki highlight results, enforcing both entry-count and byte limits and per-pane eviction. */
export class HighlightCache {
  private readonly entries = new Map<string, CacheEntry>();
  private totalBytes = 0;

  constructor(
    readonly maxEntries = HIGHLIGHT_CACHE_MAX_ENTRIES,
    readonly maxBytes = HIGHLIGHT_CACHE_MAX_BYTES,
  ) {}

  get size(): number {
    return this.entries.size;
  }

  get bytes(): number {
    return this.totalBytes;
  }

  has(key: string): boolean {
    return this.entries.has(key);
  }

  get(key: string, paneId?: string): CodeRun[][] | undefined {
    const entry = this.entries.get(key);
    if (!entry) return undefined;
    // Refresh recency (O(1) Map re-insertion).
    this.entries.delete(key);
    this.entries.set(key, entry);
    if (paneId) {
      if (entry.panes) entry.panes.add(paneId);
      else entry.panes = new Set([paneId]);
    }
    return entry.lines;
  }

  set(key: string, lines: CodeRun[][], paneId?: string): void {
    const bytes = estimateRunsBytes(lines);
    if (bytes > this.maxBytes || this.maxEntries <= 0) return;

    const existing = this.entries.get(key);
    let panes: Set<string> | null = existing?.panes ?? null;
    if (existing) {
      this.totalBytes -= existing.bytes;
      this.entries.delete(key);
    }
    if (paneId) {
      if (panes) panes.add(paneId);
      else panes = new Set([paneId]);
    }

    this.entries.set(key, { lines, bytes, panes });
    this.totalBytes += bytes;
    this.evictOverflow();
  }

  /** Evicts entries that belong exclusively to `paneId` (shared entries merely drop the pane tag). */
  evictPane(paneId: string): number {
    let removed = 0;
    for (const [key, entry] of [...this.entries.entries()]) {
      if (!entry.panes || !entry.panes.has(paneId)) continue;
      entry.panes.delete(paneId);
      if (entry.panes.size === 0) {
        this.entries.delete(key);
        this.totalBytes -= entry.bytes;
        removed += 1;
      }
    }
    return removed;
  }

  /** Evicts entries belonging exclusively to panes no longer in `livePaneIds`. */
  prunePanes(livePaneIds: ReadonlySet<string>): number {
    let removed = 0;
    for (const [key, entry] of [...this.entries.entries()]) {
      if (!entry.panes || entry.panes.size === 0) continue;
      for (const paneId of [...entry.panes]) {
        if (!livePaneIds.has(paneId)) entry.panes.delete(paneId);
      }
      if (entry.panes.size === 0) {
        this.entries.delete(key);
        this.totalBytes -= entry.bytes;
        removed += 1;
      }
    }
    return removed;
  }

  clear(): void {
    this.entries.clear();
    this.totalBytes = 0;
  }

  private evictOverflow(): void {
    while (this.entries.size > this.maxEntries || this.totalBytes > this.maxBytes) {
      const oldest = this.entries.keys().next().value as string | undefined;
      if (oldest === undefined) break;
      const entry = this.entries.get(oldest);
      this.entries.delete(oldest);
      if (entry) this.totalBytes -= entry.bytes;
    }
  }
}

/** Shared bounded LRU cache for coloured code blocks across the page. */
export const highlightCache = new HighlightCache();

/** Releases cached highlight results owned exclusively by a closed pane. */
export function releasePaneHighlights(paneId: string): number {
  return highlightCache.evictPane(paneId);
}

/** Releases cached highlight results for all panes no longer present in `livePaneIds`. */
export function prunePaneHighlights(livePaneIds: ReadonlySet<string>): number {
  return highlightCache.prunePanes(livePaneIds);
}

// ── streaming debounce ──

export interface HighlightDebouncer<T> {
  schedule(value: T, immediate?: boolean): void;
  cancel(): void;
  flush(): void;
  readonly pending: boolean;
}

/**
 * Throttles rapid re-highlight requests from a growing streamed code block with a `delayMs` max-wait:
 * runs immediately when `immediate=true`, otherwise guarantees at least one run every `delayMs` during
 * a continuous stream plus a trailing run for the final chunk.
 */
export function createHighlightDebouncer<T>(
  run: (value: T) => void,
  delayMs = HIGHLIGHT_DEBOUNCE_MS,
): HighlightDebouncer<T> {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let queued: { value: T } | null = null;
  let burstStart: number | null = null;

  const clear = () => {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  };

  const fire = () => {
    clear();
    burstStart = null;
    const latest = queued;
    queued = null;
    if (latest) run(latest.value);
  };

  return {
    get pending(): boolean {
      return timer !== null;
    },
    schedule(value: T, immediate = false): void {
      if (immediate || delayMs <= 0) {
        clear();
        burstStart = null;
        queued = null;
        run(value);
        return;
      }
      queued = { value };
      const now = Date.now();
      if (burstStart === null) burstStart = now;
      const elapsed = now - burstStart;
      if (elapsed >= delayMs) {
        fire();
        return;
      }
      if (timer === null) {
        timer = setTimeout(fire, Math.max(0, delayMs - elapsed));
      }
    },
    cancel(): void {
      clear();
      burstStart = null;
      queued = null;
    },
    flush(): void {
      fire();
    },
  };
}

// ── Web Worker client + synchronous/in-process fallback for tests (Node/jsdom) ──

export interface HighlightWorkerRequest {
  id: number;
  code: string;
  grammar: string;
  theme: string;
}

export interface HighlightWorkerResponse {
  id: number;
  lines: CodeRun[][] | null;
}

export interface HighlightWorkerLike {
  postMessage(message: HighlightWorkerRequest): void;
  addEventListener(type: 'message', listener: (event: MessageEvent<HighlightWorkerResponse>) => void): void;
  addEventListener(type: 'error', listener: () => void): void;
  terminate(): void;
}

interface PendingWorkerJob {
  code: string;
  grammar: string;
  theme: string;
  resolve: (lines: CodeRun[][] | null) => void;
}

let workerInstance: HighlightWorkerLike | null = null;
let workerFailed = false;
let workerFactory: (() => HighlightWorkerLike | null) | null = null;
let nextRequestId = 1;
const workerPending = new Map<number, PendingWorkerJob>();
const inFlight = new Map<string, Promise<CodeRun[][] | null>>();

function defaultWorkerFactory(): HighlightWorkerLike | null {
  if (typeof Worker === 'undefined') return null;
  try {
    return new Worker(new URL('./codeHighlight.worker.ts', import.meta.url), { type: 'module' });
  } catch {
    return null;
  }
}

function getWorker(): HighlightWorkerLike | null {
  if (workerInstance) return workerInstance;
  if (workerFailed) return null;
  const created = (workerFactory ?? defaultWorkerFactory)();
  if (!created) {
    workerFailed = true;
    return null;
  }
  created.addEventListener('message', (event) => {
    const response = event.data;
    if (!response || typeof response.id !== 'number') return;
    const job = workerPending.get(response.id);
    if (!job) return;
    workerPending.delete(response.id);
    job.resolve(response.lines);
  });
  created.addEventListener('error', () => {
    const pending = [...workerPending.values()];
    workerPending.clear();
    workerInstance = null;
    workerFailed = true;
    try { created.terminate(); } catch { /* ignore */ }
    for (const job of pending) {
      void runFallback(job.code, job.grammar, job.theme).then(job.resolve);
    }
  });
  workerInstance = created;
  return created;
}

function runInWorker(worker: HighlightWorkerLike, code: string, grammar: string, theme: string): Promise<CodeRun[][] | null> {
  const id = nextRequestId++;
  return new Promise<CodeRun[][] | null>((resolve) => {
    workerPending.set(id, { code, grammar, theme, resolve });
    try {
      worker.postMessage({ id, code, grammar, theme });
    } catch {
      workerPending.delete(id);
      workerInstance = null;
      workerFailed = true;
      try { worker.terminate(); } catch { /* ignore */ }
      void runFallback(code, grammar, theme).then(resolve);
    }
  });
}

async function runFallback(code: string, grammar: string, theme: string): Promise<CodeRun[][] | null> {
  try {
    const { tokenizeWithShiki } = await import('./shikiCore');
    return await tokenizeWithShiki(code, grammar, theme);
  } catch {
    return null;
  }
}

/**
 * Colours `code` off the main thread in the Shiki Web Worker (with a bounded LRU cache and request deduplication),
 * falling back cleanly to the in-process Shiki core when Web Workers are unavailable (e.g. Node/jsdom tests).
 */
export function requestHighlight(
  code: string,
  grammar: string,
  theme = CODE_THEME,
  paneId?: string,
): Promise<CodeRun[][] | null> {
  if (!highlightable(code)) return Promise.resolve(null);
  const key = highlightCacheKey(grammar, theme, code);
  const cached = highlightCache.get(key, paneId);
  if (cached) return Promise.resolve(cached);

  const existing = inFlight.get(key);
  if (existing) {
    if (paneId) {
      return existing.then((lines) => {
        if (lines) highlightCache.get(key, paneId);
        return lines;
      });
    }
    return existing;
  }

  const worker = getWorker();
  const promise = (worker ? runInWorker(worker, code, grammar, theme) : runFallback(code, grammar, theme))
    .then((lines) => {
      if (lines) highlightCache.set(key, lines, paneId);
      return lines;
    })
    .finally(() => {
      inFlight.delete(key);
    });

  inFlight.set(key, promise);
  return promise;
}

/** Test-only hook to inject a custom Worker implementation or restore default detection. */
export function setHighlightWorkerFactoryForTests(factory: (() => HighlightWorkerLike | null) | null): void {
  resetHighlightWorkerForTests();
  workerFactory = factory;
}

/** Test-only reset for the worker singleton, in-flight map, and cache. */
export function resetHighlightWorkerForTests(): void {
  if (workerInstance) {
    try { workerInstance.terminate(); } catch { /* ignore */ }
  }
  workerInstance = null;
  workerFailed = false;
  workerPending.clear();
  inFlight.clear();
}
