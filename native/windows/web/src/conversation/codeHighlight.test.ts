// A reply's fenced code (MC-259 A): the fence's word → a bundled grammar, the size past which a block stays plain, Shiki's
// tokens → runs, and the editor block's markup (bar, Copy, numbered lines whose numbers stay out of the copied text).
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BUNDLED_SHIKI_LANGUAGES } from '../panes/files/shikiLanguages';
import {
  CODE_THEME,
  HighlightCache,
  MAX_HIGHLIGHT_CHARS,
  MAX_HIGHLIGHT_LINES,
  codeText,
  createHighlightDebouncer,
  fenceLanguage,
  highlightCache,
  highlightCacheKey,
  highlightable,
  mergeStreamedLines,
  plainLines,
  requestHighlight,
  resetHighlightWorkerForTests,
  setHighlightWorkerFactoryForTests,
  tokenLines,
  type HighlightWorkerLike,
  type HighlightWorkerRequest,
  type HighlightWorkerResponse,
} from './codeHighlight';
import { EditorCode } from './EditorCode';
import { SHIKI_LANGUAGE_LOADERS } from './shikiCore';

describe('a fence\'s language', () => {
  it('maps a bundled name or alias to its grammar, keeping the word as written', () => {
    expect(fenceLanguage('ts')).toEqual({ label: 'ts', grammar: 'typescript' });
    expect(fenceLanguage('Bash title=x')).toEqual({ label: 'Bash', grammar: 'shellscript' });
    expect(fenceLanguage('rust')).toEqual({ label: 'rust', grammar: 'rust' });
  });

  it('leaves an unknown or missing language uncoloured', () => {
    expect(fenceLanguage('brainfuck')).toEqual({ label: 'brainfuck', grammar: null });
    expect(fenceLanguage('')).toEqual({ label: null, grammar: null });
    expect(fenceLanguage(null)).toEqual({ label: null, grammar: null });
  });
});

describe('the code of a block', () => {
  it('drops the line ends a fence leaves and keeps the rest', () => {
    expect(codeText('a\n\nb\r\n\n')).toBe('a\n\nb');
  });

  it('is coloured only while it is small enough', () => {
    expect(highlightable('x\n'.repeat(10))).toBe(true);
    expect(highlightable('x'.repeat(MAX_HIGHLIGHT_CHARS + 1))).toBe(false);
    expect(highlightable('\n'.repeat(MAX_HIGHLIGHT_LINES))).toBe(false);
  });

  it('turns Shiki\'s tokens into runs with colour, italic and bold, and plain code into one run a line', () => {
    expect(tokenLines([[{ content: 'const', color: '#f00', fontStyle: 2 }, { content: ' x', fontStyle: 1 }], []])).toEqual([
      [{ text: 'const', color: '#f00', bold: true }, { text: ' x', italic: true }], [],
    ]);
    expect(plainLines('a\n\nb')).toEqual([[{ text: 'a' }], [], [{ text: 'b' }]]);
  });
});

describe('the editor block', () => {
  const services = { t: translator([{ 'pane.copyButton': 'Copy', 'menu.copyCodeBlock': 'Copy code block' }]) } as unknown as AppServices;
  const render = (text: string, language: string | null) =>
    renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(EditorCode, { text, language })));

  it('draws the bar with the language and Copy, then a line per line of code', () => {
    const html = render('let a = 1;\n\nlet b = 2;\n', 'ts');
    expect(html).toContain('data-code-block=""');
    expect(html).toContain('<span class="code-bar-lang">ts</span>');
    expect(html).toContain('title="Copy code block"');
    expect(html.match(/class="code-line"/g)?.length).toBe(3);
  });

  it('keeps the numbers out of the code\'s text, so "copy code block" copies the code alone', () => {
    const html = render('one\ntwo', null);
    const code = /<pre data-text="" data-code=""><code>([\s\S]*)<\/code><\/pre>/.exec(html)?.[1] ?? '';
    expect(code.replace(/<[^>]+>/g, '')).toBe('one\ntwo');
    expect(html).not.toContain('code-bar-lang');
  });
});

describe('Shiki worker, bounded LRU cache, and streaming debounce (MC-303)', () => {
  afterEach(() => {
    vi.useRealTimers();
    setHighlightWorkerFactoryForTests(null);
    highlightCache.clear();
  });

  it('keeps worker language loaders aligned with BUNDLED_SHIKI_LANGUAGES', () => {
    for (const lang of BUNDLED_SHIKI_LANGUAGES) {
      expect(typeof SHIKI_LANGUAGE_LOADERS[lang.id], `missing loader for ${lang.id}`).toBe('function');
    }
  });

  it('keys cache by (language, theme, text hash) and enforces entry and byte LRU caps', () => {
    const k1 = highlightCacheKey('typescript', 'pierre-dark', 'const a = 1;');
    const k2 = highlightCacheKey('javascript', 'pierre-dark', 'const a = 1;');
    const k3 = highlightCacheKey('typescript', 'pierre-light', 'const a = 1;');
    const k4 = highlightCacheKey('typescript', 'pierre-dark', 'const a = 2;');
    expect(new Set([k1, k2, k3, k4]).size).toBe(4);

    // Entry-count LRU eviction
    const cache = new HighlightCache(2, 1024 * 1024);
    cache.set('a', [[{ text: 'a', color: '#fff' }]]);
    cache.set('b', [[{ text: 'b', color: '#fff' }]]);
    // Touch 'a' so 'b' becomes least-recently-used.
    expect(cache.get('a')).toBeDefined();
    cache.set('c', [[{ text: 'c', color: '#fff' }]]);
    expect(cache.size).toBe(2);
    expect(cache.has('a')).toBe(true);
    expect(cache.has('b')).toBe(false);
    expect(cache.has('c')).toBe(true);

    // Byte-cap eviction
    const smallByteCache = new HighlightCache(50, 600);
    smallByteCache.set('x', [[{ text: 'x'.repeat(100), color: '#fff' }]]);
    smallByteCache.set('y', [[{ text: 'y'.repeat(100), color: '#fff' }]]);
    smallByteCache.set('z', [[{ text: 'z'.repeat(100), color: '#fff' }]]);
    expect(smallByteCache.bytes).toBeLessThanOrEqual(600);
    expect(smallByteCache.has('z')).toBe(true);
  });

  it('evicts highlight entries belonging exclusively to a closed pane while retaining shared ones', () => {
    const cache = new HighlightCache(20, 1024 * 1024);
    cache.set('only-p1', [[{ text: 'p1' }]], 'pane-1');
    cache.set('shared', [[{ text: 'both' }]], 'pane-1');
    cache.get('shared', 'pane-2');
    cache.set('only-p2', [[{ text: 'p2' }]], 'pane-2');

    expect(cache.evictPane('pane-1')).toBe(1);
    expect(cache.has('only-p1')).toBe(false);
    expect(cache.has('shared')).toBe(true);
    expect(cache.has('only-p2')).toBe(true);

    expect(cache.prunePanes(new Set())).toBe(2);
    expect(cache.size).toBe(0);
    expect(cache.bytes).toBe(0);
  });

  it('throttles rapid streamed chunks with max-wait so colouring runs at least every interval during continuous streaming', () => {
    vi.useFakeTimers();
    const calls: string[] = [];
    const debouncer = createHighlightDebouncer<string>((text) => calls.push(text), 120);

    // Initial render highlights immediately.
    debouncer.schedule('const a = 1;', true);
    expect(calls).toEqual(['const a = 1;']);

    // Streaming 10 rapid chunks every 25ms (250ms total): max-wait fires during the stream, never starved!
    for (let i = 1; i <= 10; i++) {
      debouncer.schedule(`const a = ${i};`, false);
      vi.advanceTimersByTime(25);
    }
    expect(calls.length).toBeGreaterThanOrEqual(2);
    vi.advanceTimersByTime(120);
    expect(calls[calls.length - 1]).toBe('const a = 10;');

    // Cancel drops queued work cleanly.
    const countBeforeCancel = calls.length;
    debouncer.schedule('const cancelled = true;', false);
    debouncer.cancel();
    vi.advanceTimersByTime(200);
    expect(calls).toHaveLength(countBeforeCancel);
  });

  it('merges previous highlighted prefix lines with newly streamed plain tail without losing colour', () => {
    const prev = [[{ text: 'const', color: '#c678dd' }, { text: ' a = 1;' }]];
    const sameLine = mergeStreamedLines('const a = 1;', prev, 'const a = 1; // ok');
    expect(sameLine).toEqual([
      [{ text: 'const', color: '#c678dd' }, { text: ' a = 1;' }, { text: ' // ok' }],
    ]);

    const multiLine = mergeStreamedLines('const a = 1;', prev, 'const a = 1;\nconst b = 2;');
    expect(multiLine).toEqual([
      [{ text: 'const', color: '#c678dd' }, { text: ' a = 1;' }],
      [{ text: 'const b = 2;' }],
    ]);

    // Non-prefix edit falls back cleanly to plain lines.
    expect(mergeStreamedLines('const a = 1;', prev, 'let z = 9;')).toEqual([[{ text: 'let z = 9;' }]]);
  });

  it('falls back to main-thread Shiki highlighter for pending requests when the Worker errors', async () => {
    const errorListeners: (() => void)[] = [];
    let terminated = false;
    const failingWorker: HighlightWorkerLike = {
      postMessage() {
        queueMicrotask(() => {
          for (const listener of errorListeners) listener();
        });
      },
      addEventListener(type, listener) {
        if (type === 'error') errorListeners.push(listener as () => void);
      },
      terminate() { terminated = true; },
    };

    setHighlightWorkerFactoryForTests(() => failingWorker);
    const lines = await requestHighlight('const recovered: boolean = true;', 'typescript', CODE_THEME, 'pane-err');
    expect(terminated).toBe(true);
    expect(lines).not.toBeNull();
    expect(lines![0]!.some((run) => Boolean(run.color))).toBe(true);
    expect(lines![0]!.map((run) => run.text).join('')).toBe('const recovered: boolean = true;');
  });

  it('offloads highlighting to the Web Worker when available, deduplicates in-flight calls, and caches results', async () => {
    const posted: HighlightWorkerRequest[] = [];
    const listeners: ((event: MessageEvent<HighlightWorkerResponse>) => void)[] = [];
    const mockWorker: HighlightWorkerLike = {
      postMessage(msg) {
        posted.push(msg);
        queueMicrotask(() => {
          const response: HighlightWorkerResponse = {
            id: msg.id,
            lines: [[{ text: msg.code, color: '#a6e22e' }]],
          };
          for (const listener of listeners) listener({ data: response } as MessageEvent<HighlightWorkerResponse>);
        });
      },
      addEventListener(type, listener) {
        if (type === 'message') listeners.push(listener as (event: MessageEvent<HighlightWorkerResponse>) => void);
      },
      terminate() {},
    };

    setHighlightWorkerFactoryForTests(() => mockWorker);
    const [first, second] = await Promise.all([
      requestHighlight('const x = 42;', 'typescript', CODE_THEME, 'pane-1'),
      requestHighlight('const x = 42;', 'typescript', CODE_THEME, 'pane-1'),
    ]);
    expect(posted).toHaveLength(1);
    expect(first).toEqual([[{ text: 'const x = 42;', color: '#a6e22e' }]]);
    expect(second).toEqual(first);

    // Subsequent request hits LRU cache without messaging the worker again.
    const third = await requestHighlight('const x = 42;', 'typescript', CODE_THEME, 'pane-1');
    expect(posted).toHaveLength(1);
    expect(third).toEqual(first);
    resetHighlightWorkerForTests();
  });

  it('falls back to in-process Shiki when Web Worker is unavailable (Node/jsdom)', async () => {
    setHighlightWorkerFactoryForTests(() => null);
    const lines = await requestHighlight('const answer: number = 42;', 'typescript', CODE_THEME, 'pane-fallback');
    expect(lines).not.toBeNull();
    expect(lines!.length).toBe(1);
    expect(lines![0]!.some((run) => Boolean(run.color))).toBe(true);
    expect(lines![0]!.map((run) => run.text).join('')).toBe('const answer: number = 42;');
  });
});
