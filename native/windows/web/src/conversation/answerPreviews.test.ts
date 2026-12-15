// @vitest-environment jsdom
import { act, createElement as el, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Block, type BlockActions } from '../mighty/Block';
import { Timeline } from '../mighty/Timeline';
import type { TimelineGroup } from '../mighty/types';
import type { LogEntry, MightyGraphRun, RunSession } from '../store/models';
import { Entry } from './Entry';
import { Markdown } from './MarkdownView';
import { previewCandidates } from './AnswerPreviews';
import { parseMarkdown } from './markdown';
import { ReferenceContext } from './referenceClick';

const picture = 'artifacts/MC-418/recommended.png';
const page = 'artifacts/MC-418/index.html';
const text = `**[세 가지 디자인 직접 비교하기](${page})**\n\n![통합형 위젯](${picture})\n\n[기획서](artifacts/MC-418/plan.md) · [MC-418](https://example.org/tasks/418)`;
const entry: LogEntry = { id: 'r-result', kind: 'assistant', text, timestamp: '2026-12-15T07:00:00Z' };
const group: TimelineGroup = {
  runId: 'r', ordinal: 1, title: 'Request', status: 'completed', statusWord: '', tone: 'done', input: '시안을 보여줘',
  tally: '', open: false, older: false, rows: [], resultNodeId: 'r:result', result: text, resultFolds: true,
};
const run: MightyGraphRun = { id: 'r', status: 'completed', input: '', finalOutput: text, agents: [], rootEntries: [], resultEntries: [entry] };
const session = { id: 'p', provider: 'codex', graphRuns: [run] } as RunSession;

function answer(provider: string, message: LogEntry = entry) {
  return el(Entry, { paneId: 'p', provider, entry: message, expanded: false, live: false, shell: false, onToggle: () => {} });
}

describe('the linked files of an answer', () => {
  it('includes pictures, local links and named files only once, preserving order across lists and quotes', () => {
    const files = previewCandidates(parseMarkdown(text + `\n\n- [again](./${picture})\n- [two](two%20files.jpg)\n\n> folder/sample.HTML\n`));
    expect(files).toEqual([
      { path: page, label: '세 가지 디자인 직접 비교하기' }, { path: picture, label: '통합형 위젯' },
      { path: 'two files.jpg', label: 'two' }, { path: 'folder/sample.HTML', label: 'sample.HTML' },
    ]);
  });

  it('leaves remote images, code examples, data and file-like link labels out of the preview requests', () => {
    const message = [
      '![remote](https://example.org/p.png)', '[fake.png](https://example.org/try.html)', '![data](data:image/png;base64,AAAA)',
      '![net](//host/drive/img.jpg)', '[file](file://example.org/b.jpg)', '[other](javascript:x.png)',
      '~~~md', '![example](local.png)', '~~~',
    ].join('\n\n');
    expect(previewCandidates(parseMarkdown(message))).toEqual([]);
  });

  it('bounds previews without dropping the links after them', () => {
    const files = Array.from({ length: 20 }, (_, index) => `[file](images/p${index}.png)`);
    expect(previewCandidates(parseMarkdown(files.join(' ')))).toHaveLength(6);
  });

  it('understands paths with spaces, a file URL, and a link title from other agents', () => {
    const links = '[한글](<artifacts/시안 비교.html> "비교") [Win](file:///C:/project/one%20two.jpg) ![Mac](<samples/two files.png>)';
    expect(previewCandidates(parseMarkdown(links)).map((file) => file.path)).toEqual([
      'artifacts/시안 비교.html', 'C:/project/one two.jpg', 'samples/two files.png',
    ]);
  });
});

describe('answer previews in the agent pane', () => {
  let host: HTMLDivElement;
  let root: Root;
  const show = vi.fn();
  const call = vi.fn(async (method: string, args: { path?: string }) => {
    if (method !== 'answerPreview') return null;
    if (args.path === page) return { path: page, kind: 'html', url: 'mightyhtml://h123.html.mighty.invalid/index.html' };
    if (args.path === picture) return { path: picture, kind: 'image', url: 'data:image/png;base64,AAAA' };
    return null;
  });
  const services = { t: translator([en]), bridge: { call } } as unknown as AppServices;
  const draw = (node: ReactNode, local = true) => act(async () => {
    root.render(el(ServicesContext.Provider, { value: services }, el(ReferenceContext.Provider, { value: local ? show : null }, node)));
  });
  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
    call.mockClear();
    show.mockClear();
  });
  afterEach(async () => {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  });
  function checkAnswer() {
    expect(host.querySelector('.markdown [data-path="' + page + '"]')?.textContent).toContain('세 가지 디자인');
    expect(host.querySelector('.markdown [data-url="https://example.org/tasks/418"]')).not.toBeNull();
    expect(host.querySelectorAll('.answer-tile[role=link]')).toHaveLength(2);
    const frame = host.querySelector('.answer-sample iframe')!;
    expect(frame.getAttribute('sandbox')).toBe('');
    expect(frame.hasAttribute('inert')).toBe(true);
    expect(host.querySelector('.answer-sample img')?.getAttribute('src')).toMatch(/^data:image\/png/);
    expect(call.mock.calls.filter(([method]) => method === 'answerPreview').map(([, args]) => args.path)).toEqual([page, picture]);
  }

  it.each(['claude', 'codex', 'gemini', 'pi', 'opencode', 'hermes'])('shows the same reply from %s', async (provider) => {
    await draw(answer(provider, { ...entry, provider }));
    checkAnswer();
  });

  it.each([true, false])('renders the diagram result with entries=%s, including the finalOutput-only fallback', async (withEntries) => {
    await draw(el(Block, {
      id: 'r:result', paneId: 'p', provider: 'codex', kind: 'result', w: 600, h: 400, x: 0, y: 0,
      visible: true, selected: false, running: false, expanded: false, copy: undefined, actions: {} as BlockActions,
      extra: { entries: withEntries ? [entry] : [], finalOutput: text },
    }));
    checkAnswer();
  });

  it('keeps a folded timeline preview reachable, routing clicks and Enter to the original run and browser', async () => {
    await draw(el(Timeline, { session, groups: [group], older: [] }));
    checkAnswer();
    const key = (target: Element) => target.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    const tile = host.querySelector<HTMLElement>('.answer-tile[data-path="' + page + '"]')!;
    tile.click();
    expect(show).toHaveBeenCalledWith({ path: page, line: null, runId: 'r', rendered: true });
    key(host.querySelector('.answer-tile[data-path="' + picture + '"]')!);
    expect(show).toHaveBeenCalledWith({ path: picture, line: null, runId: 'r' });
    key(host.querySelector('[data-url]')!);
    expect(call).toHaveBeenCalledWith('openUrl', { url: 'https://example.org/tasks/418' });
  });

  it('preserves a final-only answer in timeline data without a message entry', async () => {
    await draw(el(Timeline, { session, groups: [{ ...group, result: undefined }], older: [] }));
    checkAnswer();
  });

  it('follows the Markdown destination even if its title looks like a different filename', async () => {
    const result = '[**`sample/page.html`**](' + page + ') [src/photo.png](https://example.org/)';
    await draw(el(Timeline, { session, groups: [{ ...group, result }], older: [] }));
    expect(host.querySelectorAll('.markdown [role=link]')).toHaveLength(2);
    host.querySelector<HTMLElement>('.markdown code')!.click();
    expect(show).toHaveBeenCalledWith({ path: page, line: null, runId: 'r', rendered: true });
    expect(call.mock.calls.map(([, args]) => args.path)).toEqual([page]);
  });

  it('does not load previews in commentary, documents or remote sessions', async () => {
    await draw(answer('codex', { ...entry, phase: 'commentary' }));
    await draw(el(Markdown, { paneId: 'p', text }));
    await draw(answer('codex'), false);
    expect(call).not.toHaveBeenCalled();
    expect(host.querySelector('[data-path]')).not.toBeNull();
  });

  it('keeps missing and refused links usable without any external fetch or broken preview', async () => {
    await draw(answer('claude', { ...entry, text: '[missing](gone.html) ![missing](gone.png) ![remote](https://example.org/r.png)' }));
    expect(host.querySelectorAll('.markdown [data-path]')).toHaveLength(2);
    expect(host.querySelector('[data-url]')?.getAttribute('data-url')).toBe('https://example.org/r.png');
    expect(host.querySelector('img,iframe,.answer-tile')).toBeNull();
    expect(call.mock.calls.map(([, args]) => args.path)).toEqual(['gone.html', 'gone.png']);
  });

  it('releases offscreen previews and does not re-read missing files on every scroll', async () => {
    let update: (onScreen: boolean) => void;
    const disconnect = vi.fn();
    vi.stubGlobal('IntersectionObserver', class {
      constructor(cb: (entries: { isIntersecting: boolean }[]) => void) {
        update = (isIntersecting) => cb([{ isIntersecting }]);
      }
      observe() {}
      disconnect = disconnect;
    });
    await draw(answer('codex', { ...entry, text: text + '\n\n![missing](absent.png)' }));
    expect(call).not.toHaveBeenCalled();
    await act(async () => update(true));
    expect(host.querySelectorAll('.answer-sample')).toHaveLength(2);
    await act(async () => update(false));
    expect(host.querySelector('iframe,img')).toBeNull();
    await act(async () => update(true));
    expect(call.mock.calls.map(([, args]) => args.path)).toEqual([page, picture, 'absent.png', page, picture]);
    await draw(answer('codex', { ...entry, text: 'Nothing linked' }));
    expect(disconnect).toHaveBeenCalled();
  });
});
