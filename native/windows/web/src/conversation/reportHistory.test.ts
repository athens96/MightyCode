// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import type { AppSnapshot, RunSession } from '../store/models';
import { Store } from '../store/store';
import { Conversation } from './Conversation';

it('opens the original answers inside the windowed conversation without folding another request', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  const notice = (n: number) => `[Mighty Code notice n${n}] Your child child reported revision ${n}.`;
  const entries = [
    ['user', 'review'], ['user', notice(1)], ['assistant', 'first result'],
    ['user', notice(2)], ['assistant', 'second result'], ['user', 'new request'],
    ['user', notice(3)], ['assistant', 'third result'],
  ];
  const session = {
    id: 'p', workspaceId: 'w', kind: 'codex', provider: 'codex', status: 'completed',
    logs: entries.map(([kind, text], i) => ({ kind, text, id: String(i), timestamp: '' })),
  } as RunSession;
  const store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot: { sessions: [session] } as AppSnapshot });
  const services = { store, bridge: { call: async () => null }, t: translator([ko]) } as unknown as AppServices;
  const host = document.createElement('div');
  const root = createRoot(host);
  try {
    await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Conversation, { session }))));
    expect(host.querySelectorAll('.report-summary')).toHaveLength(2);
    expect(host.textContent).not.toContain('first result');
    expect(host.textContent).toContain('second result');
    expect(host.textContent).toContain('third result');
    const toggle = host.querySelector<HTMLElement>('.report-summary summary')!;
    await act(async () => toggle.click());
    expect(host.textContent).toContain('first result');
    expect(host.querySelectorAll('.report-summary li')).toHaveLength(2);
    expect(host.textContent).toContain(notice(1));
    await act(async () => toggle.click());
    expect(host.textContent).not.toContain('first result');
    expect(host.textContent).toContain('new request');
  } finally {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  }
});

it('keeps the linked result after fourteen reports and a wait, and shows user-only attachments at the next boundary', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  const children = [0, 1, 2, 3, 4, 3, 2, 4, 5, 4, 6, 7, 6, 6];
  const logs: RunSession['logs'] = children.flatMap((child, i) => [
    { id: 'n' + i, kind: 'user' as const, timestamp: '', text: `[Mighty Code notice n${i}] Your child c${child} reported revision ${children.slice(0, i + 1).filter((c) => c === child).length}.` },
    { id: 'a' + i, kind: 'assistant' as const, timestamp: '', text: i === 13 ? '[final](https://example.org/report)' : 'old' },
  ]);
  const wait = "[Mighty Code notice wait] Your child c6's run stopped waiting for permission: its agent refused actions it was not allowed to run, and its report revision is still 3. It has not failed. Call child_status to see the refused actions and its mode; once a human allows them on the child's card or changes its mode, send it a follow_up to carry on.";
  const session = { id: 'p', workspaceId: 'w', kind: 'codex', provider: 'codex', status: 'completed', logs } as RunSession;
  const store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot: { sessions: [session] } as AppSnapshot });
  const services = { store, bridge: { call: async (m: string) => m === 'imageBase' ? 'mightyimage://local' : null }, t: translator([ko]) } as unknown as AppServices;
  const host = document.createElement('div');
  const root = createRoot(host);
  const draw = (rows: RunSession['logs']) => act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(Conversation, { session: { ...session, logs: rows } }))));
  try {
    await draw(logs);
    expect(host.textContent).toContain('창 8개에서 받은 알림 14건');
    const waiting = [...logs, { id: 'w', kind: 'user' as const, text: wait, timestamp: '' }];
    await draw(waiting);
    expect(host.querySelector('.report-attention')?.textContent).toBe('승인 대기 1건');
    expect(host.querySelector('[data-url="https://example.org/report"]')).not.toBeNull();
    expect(host.textContent).not.toContain('old');
    const toggle = host.querySelector<HTMLElement>('.report-summary summary')!;
    await act(async () => toggle.click());
    expect(toggle.textContent).toContain('닫기');
    await act(async () => toggle.click());
    for (const source of [undefined, { kind: 'agent' }]) {
      const image = { hash: 'a'.repeat(64), mediaType: 'image/png', source: 'attached.png', width: 5, height: 5, bytes: 1 };
      await draw([...waiting, { ...logs[0]!, id: 'attachment', text: '[Mighty Code notice new] Your child c0 reported revision 2.', source, images: [image] }]);
      expect(host.querySelectorAll('.report-summary')).toHaveLength(2);
      expect(host.querySelector('.entry-user img')?.getAttribute('alt')).toBe('attached.png');
      expect(host.querySelectorAll('.entry-user .notice-chip')).toHaveLength(0);
    }
  } finally {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  }
});

it('keeps an opened history open while reports come, the window slides and older rows load, and a closed one closed', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  const say = (id: string, kind: 'user' | 'assistant', text: string) => ({ id, kind, text, timestamp: '' });
  const report = (n: number) => [say('n' + n, 'user', `[Mighty Code notice n${n}] Your child c${n} reported revision 1.`), say('a' + n, 'assistant', 'answer-' + n)];
  const tool = (id: string) => ({ ...say(id, 'assistant', ''), kind: 'system' as const,
    activity: { id, provider: 'claude', kind: 'command', state: 'completed', summary: 'ls', output: 'output-' + id } });
  const all: RunSession['logs'] = [say('ask', 'user', 'split'), say('a0', 'assistant', 'answer-0'), tool('t'), ...[1, 2, 3, 4, 5, 6].flatMap(report)];
  const upTo = (n: number) => all.findIndex((e) => e.id === 'a' + n) + 1;
  const session = { id: 'p', workspaceId: 'w', kind: 'claude', provider: 'claude', status: 'completed', logs: all } as RunSession;
  const store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot: { sessions: [session] } as AppSnapshot });
  const services = { store, bridge: { call: async () => null }, t: translator([ko]) } as unknown as AppServices;
  const host = document.createElement('div');
  const root = createRoot(host);
  const draw = (from: number, to: number) => act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(Conversation, { session: { ...session, logs: all.slice(from, to), logsBefore: from } }))));
  const rows = () => [...host.querySelectorAll<HTMLElement>('[data-entry-id]')].map((e) => e.dataset.entryId);
  const ids = (from: number, to: number) => all.slice(from, to).map((e) => e.id);
  const toggle = () => act(async () => host.querySelector<HTMLElement>('.report-summary summary')!.click());
  const open = () => host.querySelector('.report-summary details')!.hasAttribute('open');
  try {
    // The window begins after the request: its history is opened at the first report it holds.
    await draw(5, upTo(2));
    expect(rows()).toEqual(ids(5, upTo(2)));
    await draw(3, upTo(2));
    expect(rows()).toEqual(['n2', 'a2']);
    await toggle();
    expect(rows()).toEqual(ids(3, upTo(2)));
    const reading = host.querySelector('[data-entry-id="a1"]');
    await draw(3, upTo(3));
    expect(rows()).toEqual(ids(3, upTo(3)));
    expect(host.querySelector('[data-entry-id="a1"]')).toBe(reading);
    expect(host.querySelectorAll('.report-summary')).toHaveLength(1);
    expect(open()).toBe(true);
    // Older rows come with the request itself, which folds nothing either.
    await draw(0, upTo(3));
    expect(rows()).toEqual(ids(0, upTo(3)));
    await act(async () => host.querySelector<HTMLElement>('[data-entry-id="t"] .tool-disclosure')!.click());
    expect(host.textContent).toContain('output-t');
    // The window slides past every row the history had when it was opened.
    for (const n of [4, 5, 6]) await draw(upTo(n - 3), upTo(n));
    expect(rows()).toEqual(ids(upTo(3), upTo(6)));
    expect(open()).toBe(true);
    await toggle();
    expect(rows()).toEqual(['n6', 'a6']);
    expect(open()).toBe(false);
    // Closed for the whole request: no earlier row opens it again, and the tool's output stays as it was.
    await draw(0, upTo(6));
    expect(rows()).toEqual(['ask', 't', 'n6', 'a6']);
    expect(host.textContent).toContain('output-t');
  } finally {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  }
});

it('keeps the answer being read in its place when the card above it moves to a new report', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const resized: (() => void)[] = [];
  vi.stubGlobal('ResizeObserver', class {
    seen = new Set<Element>();
    constructor(tell: (records: unknown[]) => void) { resized.push(() => tell([...this.seen].map((target) => ({ target, borderBoxSize: [] })))); }
    observe(element: Element) { this.seen.add(element); } unobserve(element: Element) { this.seen.delete(element); } disconnect() { this.seen.clear(); }
  });
  /** What the browser does after a layout: every row tells its height, and the page draws by it in the next frame. */
  const settle = () => act(async () => { for (const tell of resized) tell(); await new Promise((done) => requestAnimationFrame(done)); });
  // The card's row is the tall one: its list of every notice. jsdom lays nothing out.
  const height = (element: Element) => (element.querySelector('.report-summary') ? 700 : 100);
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) { return { height: height(this), width: 600 } as DOMRect; });
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(300);
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(600);
  vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(10000);
  const say = (id: string, kind: 'user' | 'assistant', text: string) => ({ id, kind, text, timestamp: '' });
  const report = (n: number) => [say('n' + n, 'user', `[Mighty Code notice n${n}] Your child c${n} reported revision 1.`), say('a' + n, 'assistant', 'answer-' + n)];
  const logs = [say('ask', 'user', 'split'), say('a0', 'assistant', 'answer-0'), ...report(1), ...report(2), ...report(3)];
  const session = { id: 'p', workspaceId: 'w', kind: 'claude', provider: 'claude', status: 'completed', logs } as RunSession;
  const store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot: { sessions: [session] } as AppSnapshot });
  const services = { store, bridge: { call: async () => null }, t: translator([ko]) } as unknown as AppServices;
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const draw = (count: number) => act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(Conversation, { session: { ...session, logs: logs.slice(0, count) } }))));
  try {
    await draw(6);
    await act(async () => host.querySelector<HTMLElement>('.report-summary summary')!.click());
    await settle();
    const scroller = host.querySelector<HTMLElement>('[data-testid="conversation"]')!;
    // ask, a0, n1 and a1 of 100 each, the card of 700, then a2: read from 20 px into it.
    await act(async () => { scroller.scrollTop = 1120; scroller.dispatchEvent(new Event('scroll')); });
    await draw(7);
    expect(host.querySelector('[data-entry-id="n3"] .report-summary')).not.toBeNull();
    // In the same draw: the next frame would show the jump.
    expect(scroller.scrollTop).toBe(520);
    await settle();
    await draw(8);
    await settle();
    expect(scroller.scrollTop).toBe(520);
  } finally {
    await act(async () => root.unmount());
    host.remove();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  }
});
