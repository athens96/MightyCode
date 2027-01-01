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
