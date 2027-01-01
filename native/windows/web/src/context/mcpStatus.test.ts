// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { emptyState, Store, type StoreState } from '../store/store';
import type { LogEntry, RunSession } from '../store/models';
import { AgentContextPanel } from './AgentContextPanel';
import { requestStatus } from './mcpStatus';
import ko from '@locales/ko.json';

const warning = 'Codex warning · MCP server `mightywork` startup still pending; omitted from this turn';
const log = (text: string, time = 2, kind: LogEntry['kind'] = 'system'): LogEntry =>
  ({ id: String(time), text, timestamp: new Date(time * 1000).toISOString(), kind, provider: 'codex' });
const pane = (...logs: LogEntry[]) => ({
  id: 'p', workspaceId: 'w', provider: 'codex', kind: 'agent', logs: [log('ask', 1, 'user'), ...logs],
} as RunSession);
const status = (...logs: LogEntry[]) => requestStatus(pane(...logs), 'mightywork', 'codex');

describe('request signals', () => {
  it('keeps the omission after startup completes', () => {
    expect(status(log(warning))).toMatchObject({ connection: 'starting', turn: 'excluded' });
    expect(status(log('MCP startup still pending; omitted from this turn: test, mightywork', 2, 'output'),
      log('mcp: mightywork ready', 3))).toMatchObject({ connection: 'ready', turn: 'excluded' });
  });

  it('ignores a different provider, server, previous request, assistant text and out-of-order response', () => {
    expect(status(log(warning), log('ask', 3, 'user'), log(warning, 4, 'assistant'),
      log('mcp: mightywork2 ready', 4), { ...log(warning, 4), provider: 'claude' }, log(warning, 2))).toMatchObject({ connection: 'unknown' });
    expect(status(log('MCP client for `mightywork` failed to start: private', 5), log('mcp: mightywork ready', 4)))
      .toMatchObject({ connection: 'failed', turn: 'unavailable' });
    expect(requestStatus(pane(log(warning)), 'mightywork', 'claude').connection).toBe('unknown');
  });

  it('checks the run interval and does not infer inclusion from readiness', () => {
    const timed = pane(log(warning, 2), log('mcp: mightywork ready', 4), log('mcp: mightywork failed', 6));
    timed.runTiming = { startedAt: new Date(3000).toISOString(), lastObservedAt: new Date(5000).toISOString(),
      finishedAt: new Date(5000).toISOString(), isApproximate: false };
    expect(requestStatus(timed, 'mightywork', 'codex')).toMatchObject({ connection: 'ready', turn: 'unconfirmed', tools: 0 });
    expect(requestStatus({ ...timed, logs: timed.logs.slice(1) }, 'mightywork', 'codex').connection).toBe('unknown');
  });

  it('counts successful distinct tools, without treating a failed tool as a failed server', () => {
    const call = (toolName: string, state = 'completed'): LogEntry => ({ ...log('secret'),
      activity: { id: 't', kind: 'tool', summary: 'secret', provider: 'codex', state, toolName } });
    expect(status(call('mightywork.read'), call('mightywork.read'), call('mightywork.search'), call('mightywork.write', 'error')))
      .toMatchObject({ connection: 'ready', tools: 2, turn: 'used' });
    expect(status(call('mightywork.write', 'error')).connection).toBe('unknown');
    const claude = { ...pane(), provider: 'claude', logs: [log('ask', 1, 'user'), call('mcp__mightywork__list_tasks')]
      .map((e) => ({ ...e, provider: 'claude', activity: e.activity && { ...e.activity, provider: 'claude' } })) };
    expect(requestStatus(claude, 'mightywork', 'claude').tools).toBe(1);
  });
});

const server = { provider: 'codex', name: 'mightywork', scope: 'user', url: 'https://example.org/secret?token=secret',
  transport: 'http', target: '/secret', source: '/secret', args: ['secret'], oauthConnected: false };
const snapshot = { workspacePath: '/secret', externalMcpServers: [server, { ...server, provider: 'claude' }],
  claudeHooks: [{ event: 'Stop', scope: 'user', source: '/secret', commands: ['TOKEN=secret'] }] };

afterEach(() => vi.unstubAllGlobals());

it('switches provider rows, hides sensitive details and starts OAuth only on demand', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const root = createRoot(document.createElement('div'));
  const call = vi.fn().mockResolvedValueOnce(snapshot).mockRejectedValue(new Error('secret'));
  const sessions = [pane(log('MCP client for `mightywork` failed to start: authentication required /secret'))];
  const store = new Store({ ...emptyState, snapshot: { sessions } } as StoreState);
  const services = { bridge: { call }, t: translator([ko]), store } as unknown as AppServices;
  const view = (workspaceId: string) => createElement(ServicesContext.Provider, { value: services },
    createElement(AgentContextPanel, { open: true, workspaceId, paneId: 'p', initialTab: 'mcp', onClose: () => {} }));
  try {
    await act(async () => root.render(view('w')));
    const rows = document.querySelectorAll<HTMLButtonElement>('.agent-ctx-link');
    expect(rows[0]?.textContent).toContain(ko['agentContext.link.auth']);
    expect(rows[1]?.textContent).toContain(ko['agentContext.link.unknown']);
    expect(document.body.innerHTML).not.toContain('secret');
    const login = () => document.querySelector<HTMLButtonElement>('[data-testid="mcp-connections"] .agent-ctx-srv-actions button:nth-child(2)');
    await act(async () => rows[1]!.click());
    expect(login()).toBeNull();
    await act(async () => rows[0]!.click());
    const remove = document.querySelector<HTMLButtonElement>('[data-testid="mcp-remove-user:mightywork"]')!;
    await act(async () => remove.click());
    expect(document.body.innerHTML).not.toContain('secret');
    expect(call).toHaveBeenCalledTimes(1);
    await act(async () => login()!.click());
    expect(call).toHaveBeenLastCalledWith('agentContextMcpOAuthLogin', { name: server.name, url: server.url });
    expect(document.body.innerHTML).not.toContain('secret');
    expect(document.body.textContent).toContain(ko['agentContext.link.error']);
    let resolve!: (v: unknown) => void;
    call.mockReturnValueOnce(new Promise((r) => { resolve = r; })).mockResolvedValueOnce(snapshot);
    await act(async () => root.render(view('previous')));
    await act(async () => root.render(view('current')));
    await act(async () => resolve({ externalMcpServers: [{ ...server, name: 'outdated' }] }));
    expect(document.body.innerHTML).not.toContain('outdated');
    expect(document.querySelector('.agent-ctx-link')?.textContent).toContain(ko['agentContext.link.unknown']);
  } finally {
    await act(async () => root.unmount());
  }
});
