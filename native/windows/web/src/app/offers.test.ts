// MC-522: a page that may do less than the app (the web client) draws the same screens without the controls it may not use.
import { createElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import en from '@locales/en.json';
import { translator } from '../i18n/locale';
import { LoopDetail } from '../loops/LoopDetail';
import type { LoopRecord } from '../loops/types';
import { BotHomeView, type BotHomeActions } from '../shell/BotHome';
import type { BotHomeModel } from '../shell/botHomeRules';
import { Store } from '../store/store';
import { ServicesContext, type AppServices } from './context';
import { OffersContext, type Offers } from './offers';

const services = { t: translator([en]), store: new Store(), bridge: { call: () => new Promise(() => {}) } } as unknown as AppServices;
const draw = (view: ReactNode, offers?: Offers) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services },
  offers ? createElement(OffersContext.Provider, { value: offers }, view) : view));
const loop = (over: Partial<LoopRecord>): LoopRecord => ({
  id: 'l', paneId: 'p', workspaceId: 'w', title: 'Sync', goal: 'Sync', state: 'running', phase: 'build', criteria: [], iterations: [],
  limits: { maxIterations: 3, maxMinutes: 60, maxCostUsd: 5 }, costUsd: 0, startedAt: '2026-12-16T00:00:00Z', bot: 'sync',
  guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] }, ...over,
});
const few: Offers = { has: (method) => ['loopPause', 'loopStop', 'selectSession'].includes(method), off: (method) => method === 'loopStop' };
const button = (html: string, id: string) => new RegExp(`<button[^>]*data-testid="${id}"[^>]*>`).exec(html)?.[0];

it('draws every control when nothing narrows them', () => {
  const html = draw(createElement(LoopDetail, { loop: loop({}) }));
  expect(button(html, 'loop-copy-report')).toBeTruthy();
  expect(button(html, 'loop-stop')).not.toContain('disabled');
  expect(button(draw(createElement(LoopDetail, { loop: loop({ state: 'failed', completedAt: '2026-12-16T01:00:00Z' }) })), 'loop-delete')).toBeTruthy();
});

it('leaves out what is not offered and disables what is not allowed now', () => {
  const html = draw(createElement(LoopDetail, { loop: loop({}) }), few);
  expect(button(html, 'loop-copy-report')).toBeUndefined();
  expect(button(html, 'loop-pause')).not.toContain('disabled');
  expect(button(html, 'loop-stop')).toContain('disabled');
  const ended = draw(createElement(LoopDetail, { loop: loop({ state: 'failed', completedAt: '2026-12-16T01:00:00Z' }) }), few);
  expect(button(ended, 'loop-delete')).toBeUndefined();
  expect(button(ended, 'loop-forget')).toBeUndefined();
});

it('says nothing of a bot the app did not tell', () => {
  const none = () => {};
  const home: BotHomeModel = {
    pane: 'p', handle: 'kong', title: 'kong', agent: '', permission: '', wide: false, asleep: false, muted: false, paused: true, approvals: [], jobs: [],
  };
  const actions: BotHomeActions = { onRun: none, onTurn: none, onDecide: none, onSleep: none, onOpenPane: none, onOpenUrl: none };
  const html = draw(createElement(BotHomeView, { home, note: null, busy: null, actions }));
  for (const id of ['bot-home-settings', 'bot-home-close', 'bot-home-mute', 'bot-home-runs']) expect(html).not.toContain(`data-testid="${id}"`);
  expect(html).not.toContain('$');
  expect(html).not.toContain(en['bot.dialog.permission'] + ':');
  expect(html).not.toContain(en['automation.paused.resume']);
});
