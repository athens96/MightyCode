// MC-442: the bot home says where each request stands in words, puts what needs the person first, and asks for one thing at most.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotHomeView, type BotHomeActions } from './BotHome';
import { exampleKeys, nowCards, overBudget, phaseKeys, runPhase, type BotHomeJob, type BotHomeModel, type BotHomeRun } from './botHomeRules';

const t = translator([en]);
const at = (minutes: number) => new Date(Date.UTC(2026, 11, 16, 0, minutes)).toISOString();
const job = (over: Partial<BotHomeJob> = {}): BotHomeJob => ({
  key: 'k-receipts', name: 'Receipts', kind: 'Schedule', schedule: true, what: '0 9 * * *', enabled: true, own: true, runnable: true, ...over,
});
const run = (over: Partial<BotHomeRun> = {}): BotHomeRun => ({ id: 'r', name: 'Receipts', job: 'k-receipts', state: 'done', word: 'Done', reason: 'Schedule', at: at(0), times: 1, ...over });
const home = (over: Partial<BotHomeModel> = {}): BotHomeModel => ({
  pane: 'p', handle: 'kong', title: 'kong', agent: 'Claude Code', permission: 'Ask', wide: false, asleep: false, muted: false, paused: false,
  spent: 0, approvals: [], jobs: [job()], runs: [], ...over,
});
const none = () => {};
const actions: BotHomeActions = {
  onRun: none, onTurn: none, onEnable: none, onDecide: none, onMute: none, onSleep: none, onResume: none, onSettings: none, onOpenPane: none,
  onOpenUrl: none, onClose: none, onExample: none, onRerun: none,
};
const draw = (model: BotHomeModel) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
  createElement(BotHomeView, { home: model, note: null, busy: null, actions })));

describe('where a request stands (MC-442)', () => {
  it('tells apart taken, waiting its turn, going on, needing the person, done, not started, failed on the way and stopped', () => {
    expect(runPhase({ state: 'running', pane: null })).toBe('accepted');
    expect(runPhase({ state: 'running', pane: 'p', queued: true })).toBe('waitingTurn');
    expect(runPhase({ state: 'running', pane: 'p' })).toBe('running');
    expect(runPhase({ state: 'blocked', pane: 'p' })).toBe('needsYou');
    expect(runPhase({ state: 'done', pane: 'p' })).toBe('done');
    expect(runPhase({ state: 'skipped', pane: null })).toBe('startFailed');
    expect(runPhase({ state: 'failed', pane: null })).toBe('startFailed');
    expect(runPhase({ state: 'failed', pane: 'p' })).toBe('failed');
    expect(runPhase({ state: 'stopped', pane: 'p' })).toBe('stopped');
  });

  it('says every state in words in every language, not by color alone', () => {
    for (const key of [...Object.values(phaseKeys), ...exampleKeys, 'botHome.now.title', 'botHome.now.why', 'botHome.examples.title']) {
      expect((en as Record<string, string>)[key], key).toBeTruthy();
      expect((ko as Record<string, string>)[key], key).toBeTruthy();
    }
    const words = new Set(Object.values(phaseKeys).map((key) => t(key)));
    expect(words.size).toBe(Object.keys(phaseKeys).length);
  });

  it('puts what needs the person first, asks nothing of what only needs waiting, and lets a later good run clear a failure', () => {
    const cards = nowCards(home({
      runs: [
        run({ id: 'going', state: 'running', pane: 'p', at: at(9) }),
        run({ id: 'queued', name: 'Notices', job: 'k-notices', state: 'running', pane: 'p', queued: true, at: at(8) }),
        run({ id: 'asks', name: 'Summary', state: 'blocked', pane: 'p', at: at(7) }),
        run({ id: 'budget', name: 'Summary', state: 'skipped', why: 'Today’s budget is spent', at: at(6) }),
        run({ id: 'old-failure', name: 'Receipts', state: 'failed', pane: 'p', at: at(1) }),
        run({ id: 'ok', name: 'Notices', job: 'k-notices', state: 'done', pane: 'p', at: at(0) }),
      ],
    }));
    expect(cards.map((c) => [c.run.id, c.phase, c.action])).toEqual([
      ['asks', 'needsYou', 'answer'],
      ['queued', 'waitingTurn', null],
      ['going', 'running', null],
    ]);
  });

  it('offers 다시 실행 for a run that could not start only when its job is one and can run', () => {
    const failed = run({ id: 'skipped', state: 'skipped', why: 'Today’s budget is spent' });
    expect(nowCards(home({ runs: [failed] }))[0]).toMatchObject({ phase: 'startFailed', action: 'runAgain', jobKey: 'k-receipts' });
    // A schedule and a trigger of the same name: the run's own job is the one it runs again; a run the host names no job of, none.
    const twoNamed = [job(), job({ key: 'k-trigger', kind: 'GitHub', schedule: false })];
    expect(nowCards(home({ runs: [failed], jobs: twoNamed }))[0]).toMatchObject({ action: 'runAgain', jobKey: 'k-receipts' });
    expect(nowCards(home({ runs: [run({ ...failed, job: 'k-trigger' })], jobs: twoNamed }))[0]).toMatchObject({ action: 'runAgain', jobKey: 'k-trigger' });
    expect(nowCards(home({ runs: [run({ ...failed, job: null })], jobs: twoNamed }))[0]).toMatchObject({ action: null });
    expect(nowCards(home({ runs: [run({ ...failed, job: undefined })] }))[0]).toMatchObject({ action: null });
    expect(nowCards(home({ runs: [failed], jobs: [job({ runnable: false })] }))[0]).toMatchObject({ action: null });
    expect(nowCards(home({ runs: [run({ state: 'failed', pane: 'p' })] }))[0]).toMatchObject({ phase: 'failed', action: 'open' });
  });

  it('draws the now section with its reason and one action, and its runs with their state in words', () => {
    const html = draw(home({ runs: [run({ id: 'b', state: 'skipped', why: 'Today’s budget is spent' }), run({ id: 'g', name: 'Notices', job: 'k-notices', state: 'running', pane: 'p', at: at(5) })] }));
    expect(html).toContain('data-testid="bot-home-now"');
    expect(html).toContain(t('botHome.phase.startFailed'));
    expect(html).toContain(t('botHome.now.why', { why: 'Today’s budget is spent' }));
    expect(html).toContain('data-testid="bot-home-now-run"');
    expect(html).toContain(t('botHome.phase.running'));
    expect((html.match(/data-testid="bot-home-now-card"/g) ?? []).length).toBe(2);
    expect((html.match(/data-testid="bot-home-run-phase"/g) ?? []).length).toBe(2);
    // The one waiting has no button of its own.
    const going = html.slice(html.indexOf('data-phase="running"'));
    expect(going.slice(0, going.indexOf('</article>'))).not.toContain('<button');
  });

  it('shows sentences to pick and change on an empty home, and none once it has run', () => {
    const empty = draw(home());
    expect(empty).toContain('data-testid="bot-home-examples"');
    expect((empty.match(/data-testid="bot-home-example"/g) ?? []).length).toBe(exampleKeys.length);
    expect(empty).toContain(t('botHome.example.summary'));
    expect(empty).not.toContain('data-testid="bot-home-now"');
    expect(draw(home({ runs: [run()] }))).not.toContain('data-testid="bot-home-examples"');
  });
});

// MC-492: a run that could not start past the day's budget, and a bot past today's budget, offer 사용 내역 보기 (in words, not by color).
describe('사용 내역 보기 (MC-492)', () => {
  const withUsage: BotHomeActions = { ...actions, onUsage: none };
  const drawWith = (model: BotHomeModel, acts: BotHomeActions) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
    createElement(BotHomeView, { home: model, note: null, busy: null, actions: acts })));

  it('a card that could not start past the budget offers it; another start failure does not', () => {
    const held = run({ id: 'held', state: 'skipped', why: 'Skipped: over the daily budget ($5.20 / $5.00)', budget: true });
    expect(nowCards(home({ runs: [held] }))[0]).toMatchObject({ phase: 'startFailed', usage: true, action: 'runAgain' });
    expect(nowCards(home({ runs: [run({ ...held, budget: false })] }))[0]).toMatchObject({ usage: false });
    expect(nowCards(home({ runs: [run({ ...held, budget: undefined })] }))[0]).toMatchObject({ usage: false });
    const html = drawWith(home({ runs: [held] }), withUsage);
    const card = html.slice(html.indexOf('data-phase="startFailed"'));
    expect(card.slice(0, card.indexOf('</article>'))).toContain('data-testid="bot-home-now-usage"');
    expect(html).toContain(t('botHome.usage'));
    expect(drawWith(home({ runs: [run({ ...held, budget: false })] }), withUsage)).not.toContain('bot-home-now-usage');
    expect(drawWith(home({ runs: [held] }), actions)).not.toContain('bot-home-now-usage');
  });

  it('a bot past today\'s budget offers it in its head', () => {
    expect(overBudget({ spent: 5.2, budget: 5 })).toBe(true);
    expect(overBudget({ spent: 1, budget: 5 })).toBe(false);
    expect(overBudget({ spent: 9, budget: null })).toBe(false);
    expect(drawWith(home({ spent: 5.2, budget: 5 }), withUsage)).toContain('data-testid="bot-home-usage"');
    expect(drawWith(home({ spent: 1, budget: 5 }), withUsage)).not.toContain('data-testid="bot-home-usage"');
  });

  it('says it in every language', () => {
    for (const locale of [en, ko] as Record<string, string>[]) expect(locale['botHome.usage']).toBeTruthy();
  });
});
