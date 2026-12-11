// MC-323: the read-aloud stop bar shows in the Mighty view (Claude, Codex, Gemini, Pi, OpenCode and Hermes panes) as in the
// conversation, only while that pane's answer is being read.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { MightyView } from '../mighty/MightyView';
import { Store } from '../store/store';
import type { AppSnapshot, RunSession } from '../store/models';
import { ReadAloudBar } from './ReadAloudBar';
import { isReadingAloudIn, setTestSpeechSynthesisDriver, speakAnswer, stopReadAloud } from './readAloud';
import barCss from './readAloudBar.css?raw';

const session = (id: string, provider: string): RunSession => ({
  id,
  workspaceId: 'ws-1',
  kind: 'claude',
  provider,
  model: '',
  title: id,
  status: 'completed',
  createdAt: '2026-12-10T00:00:00Z',
  draft: '',
  settings: { effort: 'default', permissionMode: 'default', maxTurns: null, maxBudgetUsd: null },
  logs: [{ id: 'e-1', kind: 'user', text: 'hello', timestamp: '2026-12-10T00:00:00Z', provider }],
  graphRuns: [{ id: 'r-1', input: 'hello', status: 'completed', provider, rootEntries: [], agents: [], resultEntries: [] }],
} as RunSession);

describe('the read-aloud stop bar (MC-323)', () => {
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
  afterEach(() => setTestSpeechSynthesisDriver(undefined));

  const sessions = [session('pane-a', 'codex'), session('pane-b', 'gemini')];
  const store = new Store();
  store.dispatch({
    kind: 'snapshot',
    snapshot: { activeWorkspaceId: 'ws-1', activeSessionId: 'pane-a', workspaces: [{ id: 'ws-1', name: 'w', path: '/tmp/w' }], sessions } as unknown as AppSnapshot,
  });
  const services = { bridge: { call: () => Promise.resolve(null) }, store, t: translator([en]) } as unknown as AppServices;
  const mighty = (s: RunSession) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(MightyView, { session: s })));

  it('shows in the Mighty view of the pane whose answer is read, with its stop button, and nowhere else', () => {
    setTestSpeechSynthesisDriver({ speak: () => true, cancel: () => {} });
    expect(mighty(sessions[0]!)).not.toContain('data-testid="read-aloud-bar"');

    expect(speakAnswer('The answer.', 'en-US', 'pane-a')).toBe(true);
    const reading = mighty(sessions[0]!);
    expect(reading).toContain('data-testid="read-aloud-bar"');
    expect(reading).toContain('read-aloud-bar-floating');
    expect(reading).toContain('data-testid="read-aloud-stop"');
    expect(reading).toContain(en['voice.readAloud.speaking']);
    expect(reading).toContain(en['voice.readAloud.stop']);
    expect(mighty(sessions[1]!)).not.toContain('data-testid="read-aloud-bar"');

    stopReadAloud();
    expect(mighty(sessions[0]!)).not.toContain('data-testid="read-aloud-bar"');
  });

  it('follows the pane being read, and an answer read for no pane shows in every pane', () => {
    setTestSpeechSynthesisDriver({ speak: () => true, cancel: () => {} });
    const bar = (paneId: string) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(ReadAloudBar, { paneId })));
    speakAnswer('first', 'en-US', 'pane-a');
    expect([isReadingAloudIn('pane-a'), isReadingAloudIn('pane-b')]).toEqual([true, false]);
    expect(bar('pane-a')).toContain('read-aloud-bar');
    expect(bar('pane-a')).not.toContain('read-aloud-bar-floating');
    expect(bar('pane-b')).toBe('');
    speakAnswer('second', 'en-US', 'pane-b');
    expect([isReadingAloudIn('pane-a'), isReadingAloudIn('pane-b')]).toEqual([false, true]);
    speakAnswer('third', 'en-US');
    expect([isReadingAloudIn('pane-a'), isReadingAloudIn('pane-b')]).toEqual([true, true]);
    stopReadAloud();
    expect(bar('pane-a')).toBe('');
  });

  it('keeps uniform borders, never a left-edge stripe', () => {
    expect(barCss).not.toMatch(/border-left|border-inline-start|inset \d+px 0 0/);
  });
});
