// @vitest-environment jsdom
// MC-592: the card in front of a run whose folder runs something by itself: all of it is shown, and nothing is allowed without a click.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { Cards } from './Cards';
import type { RepoConfigCard } from './types';

const host = document.createElement('div');
const call = vi.fn(async () => null);
const store = new Store();
const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
const asked: RepoConfigCard = {
  kind: 'repoConfig', id: 'c1', provider: 'claude', agent: 'Claude Code', host: null, folder: '/work/repo', changed: false, canAllow: true, canLeaveOut: true,
  sources: [
    { path: '.claude/settings.json', allowed: false, items: [
      { kind: 'hook', name: 'SessionStart', detail: './setup.sh <b>', hidden: [] },
      { kind: 'env', name: '', detail: '', hidden: ['API_KEY', 'PATH'] },
    ] },
    { path: '.mcp.json', allowed: true, items: [{ kind: 'server', name: 'files', detail: 'npx files', hidden: [] }] },
  ],
};
let root: ReturnType<typeof createRoot>;
const show = (card: RepoConfigCard) => act(() => store.dispatch({ kind: 'cards', paneId: 'p', cards: [card] }));
const buttons = () => [...host.querySelectorAll<HTMLButtonElement>('[data-card="repoConfig"] button')];
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  document.body.append(host);
  call.mockClear();
  root = createRoot(host);
  show(asked);
  act(() => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Cards, { paneId: 'p' }))));
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

it('shows every file, command and hidden name as text', () => {
  const words = host.querySelector('[data-card="repoConfig"]')!.textContent!;
  for (const part of ['/work/repo', '.claude/settings.json', 'SessionStart', './setup.sh <b>', 'API_KEY, PATH', '.mcp.json', 'npx files']) {
    expect(words).toContain(part);
  }
  expect([...host.querySelectorAll('.repo-card-status')].map((s) => s.textContent))
    .toEqual([ko['repoConfig.status.new'], ko['repoConfig.status.allowed']]);
});

it('takes no focus, marks no answer and puts leaving out first', () => {
  expect(document.activeElement).toBe(document.body);
  expect(buttons().map((b) => b.textContent)).toEqual([ko['repoConfig.leaveOut'], ko['repoConfig.allow']]);
  expect(host.querySelector('.prominent, .accent, [autofocus]')).toBeNull();
  expect(call).not.toHaveBeenCalledWith('repoConfigAnswer', expect.anything());
});

it('sends the answer for the card that was shown', async () => {
  await act(async () => buttons()[1]!.click());
  expect(call).toHaveBeenLastCalledWith('repoConfigAnswer', { paneId: 'p', id: 'c1', allow: true });
  await act(async () => buttons()[0]!.click());
  expect(call).toHaveBeenLastCalledWith('repoConfigAnswer', { paneId: 'p', id: 'c1', allow: false });
});

it('says that something changed, and offers no yes to what cannot be shown whole', () => {
  show({ ...asked, id: 'c2', changed: true, canAllow: false });
  const card = host.querySelector('[data-card="repoConfig"]')!;
  expect(card.textContent).toContain(ko['repoConfig.titleChanged']);
  expect(card.textContent).toContain(ko['repoConfig.status.changed']);
  expect(card.textContent).toContain(ko['repoConfig.cannotAllow']);
  expect(buttons().map((b) => b.disabled)).toEqual([false, true]);
});

it('names the agent and the machine, and says where a yes counts', () => {
  const words = () => host.querySelector('[data-card="repoConfig"]')!.textContent!;
  const chips = () => [...host.querySelectorAll('.repo-card-chip')].map((c) => c.textContent);
  const { t } = services;
  expect(chips()).toEqual(['Claude Code']);
  expect(words()).toContain(ko['repoConfig.detail']);
  show({ ...asked, id: 'c3', provider: 'opencode', agent: 'OpenCode' });
  expect(chips()).toEqual(['OpenCode']);
  expect(words()).toContain(t('repoConfig.detailAgent', { agent: 'OpenCode' }));
  expect(words()).toContain(t('repoConfig.leaveOutNoteAgent', { agent: 'OpenCode' }));
  show({ ...asked, id: 'c4', host: 'me@devbox' });
  expect(chips()).toEqual(['Claude Code', 'me@devbox']);
  expect(words()).toContain(t('repoConfig.detailRemote', { agent: 'Claude Code', host: 'me@devbox' }));
});

it('offers an agent that cannot leave them out no run without them', async () => {
  const antigravity = { ...asked, id: 'c5', provider: 'gemini', agent: 'Antigravity', canLeaveOut: false };
  const words = () => host.querySelector('[data-card="repoConfig"]')!.textContent!;
  const { t } = services;
  show(antigravity);
  expect(buttons().map((b) => b.textContent)).toEqual([ko['repoConfig.doNotRun'], ko['repoConfig.allow']]);
  expect(words()).toContain(t('repoConfig.cannotLeaveOut', { agent: 'Antigravity' }));
  expect(words()).not.toContain(t('repoConfig.leaveOutNoteAgent', { agent: 'Antigravity' }));
  await act(async () => buttons()[0]!.click());
  expect(call).toHaveBeenLastCalledWith('repoConfigAnswer', { paneId: 'p', id: 'c5', allow: false });
  show({ ...antigravity, id: 'c6', canAllow: false });
  expect(words()).toContain(ko['repoConfig.cannotAllow']);
  expect(words()).toContain(t('repoConfig.cannotLeaveOut', { agent: 'Antigravity' }));
  expect(buttons().map((b) => b.disabled)).toEqual([false, true]);
});
