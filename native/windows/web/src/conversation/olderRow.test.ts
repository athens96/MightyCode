// MC-329: a pane whose log window leaves older entries on the host shows a row over its entries with how many there are.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import type { AppSnapshot, RunSession } from '../store/models';
import { Conversation } from './Conversation';

const session = (logsBefore?: number): RunSession => ({
  id: 'pane-a',
  workspaceId: 'ws-1',
  kind: 'claude',
  provider: 'claude',
  model: '',
  title: 'a',
  status: 'completed',
  createdAt: '2026-12-10T00:00:00Z',
  draft: '',
  settings: { effort: 'default', permissionMode: 'default', maxTurns: null, maxBudgetUsd: null },
  logs: [{ id: 'e-1', kind: 'assistant', text: 'hello', timestamp: '2026-12-10T00:00:00Z' }],
  ...(logsBefore !== undefined ? { logsBefore } : {}),
} as RunSession);

describe('the older blocks row (MC-329)', () => {
  const prevResizeObserver = globalThis.ResizeObserver;
  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      globalThis.ResizeObserver = class { observe() {} unobserve() {} disconnect() {} } as unknown as typeof ResizeObserver;
    }
  });
  afterAll(() => {
    if (prevResizeObserver === undefined) delete (globalThis as { ResizeObserver?: unknown }).ResizeObserver;
    else globalThis.ResizeObserver = prevResizeObserver;
  });

  const store = new Store();
  store.dispatch({
    kind: 'snapshot',
    snapshot: { activeWorkspaceId: 'ws-1', activeSessionId: 'pane-a', workspaces: [{ id: 'ws-1', name: 'w', path: '/tmp/w' }], sessions: [session(280)] } as unknown as AppSnapshot,
  });
  const services = { bridge: { call: () => Promise.resolve(null) }, store, t: translator([en]) } as unknown as AppServices;
  const render = (s: RunSession) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(Conversation, { session: s })));

  it('shows the count over the entries while the host holds older ones, and nothing once the whole log is here', () => {
    const cut = render(session(280));
    expect(cut).toContain('data-testid="conversation-older"');
    expect(cut).toContain(en['pane.log.olderCount'].replace('{count}', '280'));
    expect(cut).toContain('data-logs-before="280"');
    expect(cut.indexOf('conversation-older')).toBeLessThan(cut.indexOf('conversation-body'));
    expect(render(session())).not.toContain('conversation-older');
    expect(render(session(0))).not.toContain('conversation-older');
  });
});
