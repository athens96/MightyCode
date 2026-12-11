// @vitest-environment jsdom
// MC-333: the real Conversation in jsdom. A full log window slides while the agent streams and the reader,
// scrolled up, scrolls on. The browser has moved the scroll position but has not yet dispatched its scroll event when the next
// delta is drawn: the reader's scroll must stay where it is.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import type { AppSnapshot, LogEntry, RunSession } from '../store/models';
import { Conversation } from './Conversation';

const entry = (n: number, text = 'x'): LogEntry => ({ id: 'e' + n, kind: 'assistant', text, timestamp: '2026-12-10T00:00:00Z' });
const pane = (logs: LogEntry[], logsBefore: number): RunSession => ({
  id: 'pane-a', workspaceId: 'ws-1', kind: 'claude', provider: 'claude', model: '', title: 'a', status: 'running',
  createdAt: '2026-12-10T00:00:00Z', draft: '', settings: { effort: 'default', permissionMode: 'default', maxTurns: null, maxBudgetUsd: null },
  logs, logsBefore,
} as RunSession);
const range = (from: number, to: number) => Array.from({ length: to - from }, (_, index) => entry(from + index));

describe('the reading place while a full window slides (MC-329)', () => {
  const saved: [object, string, PropertyDescriptor | undefined][] = [];
  const define = (target: object, name: string, get: (this: HTMLElement) => number) => {
    saved.push([target, name, Object.getOwnPropertyDescriptor(target, name)]);
    Object.defineProperty(target, name, { configurable: true, get });
  };
  beforeAll(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    globalThis.ResizeObserver = class { observe() {} unobserve() {} disconnect() {} } as unknown as typeof ResizeObserver;
    define(HTMLElement.prototype, 'clientHeight', () => 500);
    define(HTMLElement.prototype, 'clientWidth', () => 600);
    define(HTMLElement.prototype, 'scrollHeight', () => 10000);
    HTMLElement.prototype.getBoundingClientRect = function () { return { height: 78, width: 600, top: 0, left: 0, right: 600, bottom: 78, x: 0, y: 0, toJSON() {} } as DOMRect; };
  });
  afterAll(() => {
    for (const [target, name, descriptor] of saved) if (descriptor) Object.defineProperty(target, name, descriptor); else delete (target as Record<string, unknown>)[name];
  });

  it('never pulls back a scroll of the reader whose scroll event has not come yet', async () => {
    const store = new Store();
    const first = pane(range(0, 120), 80);
    store.dispatch({ kind: 'snapshot', snapshot: { activeWorkspaceId: 'ws-1', activeSessionId: 'pane-a', workspaces: [{ id: 'ws-1', name: 'w', path: '/tmp/w' }], sessions: [first] } as unknown as AppSnapshot });
    const services = { bridge: { call: () => Promise.resolve(null) }, store, t: translator([en]) } as unknown as AppServices;
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    const draw = (session: RunSession) => act(async () => { root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Conversation, { session }))); });
    await draw(first);
    const scroller = host.querySelector<HTMLElement>('[data-testid="conversation"]')!;
    const scroll = (top: number) => act(async () => { scroller.scrollTop = top; scroller.dispatchEvent(new Event('scroll')); });

    // The reader scrolls up into the window and reads there.
    await scroll(3000);
    expect(scroller.scrollTop).toBe(3000);

    // An entry comes, the oldest leaves: the view is kept on what it showed (one row of 78 px higher), and the browser says so.
    await draw(pane(range(1, 121), 81));
    const kept = scroller.scrollTop;
    await scroll(kept);

    // The reader's wheel moves the view 300 px up; before its scroll event is dispatched, the next delta (the last entry streamed) is drawn.
    scroller.scrollTop = kept - 300;
    const streamed = [...range(1, 120), entry(120, 'x and more words')];
    await draw(pane(streamed, 81));
    expect(scroller.scrollTop).toBe(kept - 300);
    await act(async () => { root.unmount(); });
  });
});
