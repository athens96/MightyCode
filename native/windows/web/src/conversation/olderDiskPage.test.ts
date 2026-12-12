// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import type { AppSnapshot, LogEntry, RunSession } from '../store/models';
import { Conversation } from './Conversation';

(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as any).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
const entry = (i: number): LogEntry => ({ id: 'e-' + i, kind: 'assistant', text: 'line ' + i, timestamp: '2026-12-10T00:00:00Z' } as LogEntry);
// the live window: 400 entries, e-100..e-499; host memory holds nothing older
const session = (from: number): RunSession => ({
  id: 'pane-a', workspaceId: 'ws-1', kind: 'claude', provider: 'claude', model: '', title: 'a', status: 'running',
  createdAt: '2026-12-10T00:00:00Z', draft: '',
  settings: { effort: 'default', permissionMode: 'default', maxTurns: null, maxBudgetUsd: null },
  logs: Array.from({ length: 400 }, (_, i) => entry(from + i)), logsBefore: 0,
} as unknown as RunSession);

it('older rows loaded from disk survive a new live entry sliding the 400 window', async () => {
  const store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot: { activeWorkspaceId: 'ws-1', activeSessionId: 'pane-a', workspaces: [{ id: 'ws-1', name: 'w', path: '/tmp' }], sessions: [session(100)] } as unknown as AppSnapshot });
  const call = vi.fn(async (_m: string, args: any) => args.before === 'e-100' ? Array.from({ length: 64 }, (_, i) => entry(36 + i)) : null);
  const services = { bridge: { call }, store, t: translator([en]) } as unknown as AppServices;
  const host = document.createElement('div'); document.body.appendChild(host);
  const root = createRoot(host);
  const draw = (s: RunSession) => act(async () => { root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Conversation, { session: s }))); });
  await draw(session(100));
  const btn = () => host.querySelector('.conversation-older-button') as HTMLButtonElement | null;
  expect(btn()).not.toBeNull();
  await act(async () => { btn()!.click(); });
  const loaded = call.mock.calls.filter((c) => c[0] === 'olderLogPage').length;
  // the agent emits one more entry; host drops e-100 -> live window e-101..e-500
  await draw(session(101));
  // intent: loaded rows e-36..e-99 stay; "older" button now anchors on e-36 (before = e-36), not e-101
  await act(async () => { btn()?.click(); });
  const calls = call.mock.calls.filter((c) => c[0] === 'olderLogPage').map((c) => (c[1] as any).before);
  
  expect(calls[1]).toBe('e-36');
});
