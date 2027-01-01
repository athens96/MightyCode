// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { emptyState, Store, type StoreState } from '../store/store';
import type { LogEntry, RunSession } from '../store/models';
import { AgentContextPanel } from './AgentContextPanel';
import { agentContextTarget, groupExternalMcpServers } from './agentContextModel';
import { requestStatus } from './mcpStatus';
import ko from '@locales/ko.json';

const warning = 'Codex warning · MCP server `mightywork` startup still pending; omitted from this turn';
const log = (text: string, time = 2, kind: LogEntry['kind'] = 'system'): LogEntry =>
  ({ id: String(time), text, timestamp: new Date(time * 1000).toISOString(), kind, provider: 'codex' });
const pane = (...logs: LogEntry[]) => ({
  id: 'p', workspaceId: 'w', provider: 'codex', kind: 'agent', logs: [log('ask', 1, 'user'), ...logs],
} as RunSession);
const status = (...logs: LogEntry[]) => requestStatus(pane(...logs), 'mightywork', 'codex');

const startup = '2026-12-12T00:05:09.682371Z  WARN codex_mcp_startup: MCP server unavailable server_name="mightywork" reason="startup still pending; omitted from this turn"';

it('preserves the instructions entry and opens connections only for an explicit MCP tab', () => {
  const detail = { workspaceId: 'workspace', paneId: 'pane' };
  expect(agentContextTarget(detail, 'other', 'other')).toEqual({ ...detail, tab: 'instructions' });
  expect(agentContextTarget({ ...detail, tab: 'mcp' }, 'other', 'other')).toEqual({ ...detail, tab: 'mcp' });
  expect(agentContextTarget({ paneId: null }, 'active', 'pane')).toEqual({ workspaceId: 'active', paneId: null, tab: 'instructions' });
  expect(agentContextTarget(undefined, 'active', 'pane')).toEqual({ workspaceId: 'active', paneId: 'pane', tab: 'instructions' });
});

it('recognizes the actual Codex stderr warning and its ANSI and unprefixed variants only for the named server', () => {
  for (const line of [startup, startup.slice(startup.indexOf('MCP server')),
    startup.replace('WARN', '\x1b[33mWARN\x1b[0m').replace('server_name=', '\x1b[2mserver_name\x1b[0m\x1b[2m=\x1b[0m')]) {
    const entry = log(line, 2, 'output');
    expect(status(entry)).toMatchObject({ connection: 'starting', turn: 'excluded' });
    expect(requestStatus(pane(entry), 'work', 'codex').connection).toBe('unknown');
    expect(status(log(line, 2, 'assistant'), log(line, 3, 'user')).connection).toBe('unknown');
    expect(status(log(line, 2, 'assistant')).connection).toBe('unknown');
    expect(status(log('search results: ' + line, 2, 'output')).connection).toBe('unknown');
    expect(status({ ...entry, provider: 'claude' }).connection).toBe('unknown');
  }
});

it('distinguishes a sign-in challenge from a transport error without retaining diagnostic text', () => {
  const trace = (reason: string) => log(startup.replace('startup still pending; omitted from this turn', reason), 2, 'output');
  const auth = trace('MCP startup failed: handshaking with MCP server failed: Auth required /private/secret');
  const failure = trace('connection refused /private/secret --token secret');
  expect(status(auth)).toMatchObject({ connection: 'auth', turn: 'unavailable' });
  expect(status(failure)).toMatchObject({ connection: 'failed', turn: 'unavailable' });
  expect(status(auth, log('mcp: mightywork ready', 3))).toMatchObject({ connection: 'ready', turn: 'unconfirmed' });
  expect(JSON.stringify([status(auth), status(failure)])).not.toContain('secret');
});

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
    expect(status(call('mightywork.read'), log('mcp: mightywork disconnected', 3)))
      .toMatchObject({ connection: 'failed', turn: 'used', tools: 1 });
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

it('separates different addresses and arguments without using the secret as a row key', () => {
  const rows = groupExternalMcpServers([
    server, { ...server, provider: 'claude', url: server.url + '2', oauthConnected: true },
    { ...server, transport: 'stdio', url: undefined, command: 'cmd', args: ['secret a'] },
    { ...server, transport: 'stdio', url: undefined, command: 'cmd', args: ['secret', 'a'] },
  ]);
  expect(rows).toHaveLength(4);
  expect(rows[0]?.oauthConnected).toBe(false);
  expect(rows[1]?.credentialProviders).toEqual(['claude']);
  expect(new Set(rows.map((row) => row.key)).size).toBe(4);
  expect(rows.map((row) => row.key).join()).not.toContain('secret');
});

it('uses only the selected provider and destination for login and confirmed removal', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const root = createRoot(document.createElement('div'));
  const selected = { ...server, targetId: 'abc' };
  const data = { ...snapshot, files: [], externalMcpServers: [
    { ...server, provider: 'claude', url: server.url + '2', targetId: 'xyz', oauthConnected: true }, selected,
  ] };
  const call = vi.fn().mockResolvedValue(data);
  const store = new Store({ ...emptyState, snapshot: { sessions: [pane(log(startup, 2, 'output'))] } } as StoreState);
  const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
  try {
    await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
      createElement(AgentContextPanel, { open: true, workspaceId: 'w', paneId: 'p', initialTab: 'mcp', onClose: () => {} }))));
    expect(document.querySelector('.agent-ctx-link')?.textContent).toContain(ko['agentContext.link.excluded']);
    const cards = document.querySelectorAll('[data-testid^="external-mcp-"]');
    expect(cards).toHaveLength(2);
    expect(cards[0]?.textContent).toContain('Claude Code');
    expect(cards[1]?.textContent).toContain('Codex');
    expect(cards[1]?.textContent).not.toContain(ko['agentContext.oauthConnected']);
    await act(async () => cards[1]!.querySelector<HTMLButtonElement>('[data-testid^="mcp-oauth-login-"]')!.click());
    expect(call).toHaveBeenCalledWith('agentContextMcpOAuthLogin', { name: server.name, url: server.url });
    const remove = cards[1]!.querySelector<HTMLButtonElement>('[data-testid^="mcp-remove-"]')!;
    await act(async () => remove.click());
    expect(document.body.innerHTML).not.toMatch(/secret|codex_mcp_startup|example\.org/);
    expect(remove.textContent).not.toContain('claude');
    await act(async () => remove.click());
    expect(call).toHaveBeenCalledWith('agentContextMcpRemove', {
      workspaceId: 'w', name: server.name, scope: 'user', providers: ['codex'], targetId: 'abc',
    });
  } finally {
    await act(async () => root.unmount());
  }
});

it('never assigns an ambiguous combined name to either possible server', () => {
  const observed = (provider: string, label: string, serverName: string) => {
    const session = pane({ ...log('done'), activity: { id: 't', provider, kind: 'tool', state: 'completed', summary: '', toolName: label } });
    session.provider = provider;
    session.logs.forEach((entry) => { entry.provider = provider; });
    return requestStatus(session, serverName, provider);
  };
  for (const serverName of ['build', 'build.repo']) {
    expect(observed('codex', 'build.repo.read', serverName)).toMatchObject({ connection: 'unknown', tools: 0, turn: 'unconfirmed' });
  }
  expect(observed('codex', 'build.read', 'build').turn).toBe('used');
  expect(observed('codex', 'mcp__build__repo.read', 'mcp__build__repo').turn).toBe('unconfirmed');
  for (const provider of ['claude', 'gemini']) {
    for (const serverName of ['build', 'build__repo']) {
      expect(observed(provider, 'mcp__build__repo__read', serverName).turn).toBe('unconfirmed');
    }
    expect(observed(provider, 'mcp__build___read', 'build_').turn).toBe('unconfirmed');
    expect(observed(provider, 'build.read', 'build').turn).toBe('unconfirmed');
    expect(observed(provider, 'mcp__build.repo__read', 'build.repo').turn).toBe('used');
    expect(observed(provider, 'mcp__build__repo.read', 'build').turn).toBe('used');
  }
});

it('gives safe instructions for a refused destination change without logging in or removing a registration', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const root = createRoot(document.createElement('div'));
  const call = vi.fn().mockResolvedValueOnce(snapshot).mockRejectedValueOnce(new Error('MCP_TARGET_CONFLICT'))
    .mockRejectedValueOnce(new Error('/private/sensitive-path'));
  const services = { bridge: { call }, store: new Store(emptyState), t: translator([ko]) } as unknown as AppServices;
  try {
    await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
      createElement(AgentContextPanel, { open: true, workspaceId: 'w', initialTab: 'mcp', onClose: () => {} }))));
    const fill = (field: string, value: string) => {
      const node = document.querySelector<HTMLInputElement>(`[data-testid="mcp-field-${field}"]`)!;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(node, value);
      node.dispatchEvent(new Event('input', { bubbles: true }));
    };
    await act(async () => { fill('name', server.name); fill('url', 'https://other.invalid/new'); });
    const submit = document.querySelector<HTMLButtonElement>('[data-testid="mcp-register-submit"]')!;
    await act(async () => submit.click());
    expect(document.querySelector('[role=alert]')?.textContent).toContain(ko['agentContext.link.conflict']);
    expect(document.body.textContent).not.toMatch(/MCP_TARGET_CONFLICT|other.invalid|secret/);
    await act(async () => submit.click());
    expect(document.body.textContent).toContain(ko['agentContext.link.error']);
    expect(document.body.textContent).not.toContain('sensitive-path');
    expect(call.mock.calls.map(([method]) => method)).toEqual(['agentContextGet', 'agentContextMcpUpsert', 'agentContextMcpUpsert']);
  } finally {
    await act(async () => root.unmount());
  }
});
