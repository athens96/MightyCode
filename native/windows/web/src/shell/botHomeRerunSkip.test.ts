// MC-441: the bot home's 다시 실행 asks first, as the report box's does. MC-442: a skip the person chose is not a run that could not start.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import ja from '@locales/ja.json';
import ko from '@locales/ko.json';
import zh from '@locales/zh.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotHomeView, type BotHomeActions } from './BotHome';
import { nowCards, phaseKeys, runPhase, type BotHomeJob, type BotHomeModel, type BotHomeRun } from './botHomeRules';
import type { RerunPreview } from './reportRules';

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
const base: BotHomeActions = {
  onRun: none, onTurn: none, onEnable: none, onDecide: none, onMute: none, onSleep: none, onResume: none, onSettings: none, onOpenPane: none,
  onOpenUrl: none, onClose: none,
};
const draw = (model: BotHomeModel, actions: BotHomeActions, rerun: { record: string; preview: RerunPreview } | null = null) =>
  renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
    createElement(BotHomeView, { home: model, note: null, busy: null, actions, rerun })));
const preview = (over: Partial<RerunPreview> = {}): RerunPreview => ({ name: 'Receipts', workspace: 'books', what: 'Sort the receipts', same: true, changes: [], blocked: [], ...over });

describe('the bot home 다시 실행 asks first (MC-441)', () => {
  const failed = run({ id: 'rec-1', state: 'skipped', why: 'Today’s budget is spent' });

  it('asks the host what it would start, by the run, and never runs the job straight away', () => {
    const calls: string[] = [];
    const actions: BotHomeActions = { ...base, onRun: (key) => calls.push(`run:${key}`), onRerun: (record) => calls.push(`preview:${record}`) };
    const html = draw(home({ runs: [failed] }), actions);
    expect(html).toContain('data-testid="bot-home-now-run"');
    expect(html).not.toContain('data-testid="rerun-confirm"');
    // The view hands the click to onRerun (the preview) with the run's record; onRun (지금 실행) is not what the button calls.
    actions.onRerun!('rec-1');
    expect(calls).toEqual(['preview:rec-1']);
  });

  it('shows no 다시 실행 at all where there is no preview to ask', () => {
    expect(draw(home({ runs: [failed] }), base)).not.toContain('data-testid="bot-home-now-run"');
  });

  it('shows what it starts and what changed, and the confirm button, under the run asked about', () => {
    const html = draw(home({ runs: [failed] }), { ...base, onRerun: none }, { record: 'rec-1', preview: preview({ same: false, changes: ['its prompt'] }) });
    expect(html).toContain('data-testid="rerun-confirm"');
    expect(html).toContain('Sort the receipts');
    expect(html).toContain('data-testid="rerun-changes"');
    expect(html).toContain('data-testid="rerun-confirm-run"');
    expect(html).toContain(t('bot.report.rerunNow'));
  });

  it('offers no run while something blocks it', () => {
    const html = draw(home({ runs: [failed] }), { ...base, onRerun: none }, { record: 'rec-1', preview: preview({ blocked: ['All bots are paused'] }) });
    expect(html).toContain('data-testid="rerun-blocked"');
    expect(html).not.toContain('data-testid="rerun-confirm-run"');
  });
});

describe('a skip the person chose is not a failed start (MC-442)', () => {
  it('names it skipped, not could-not-start', () => {
    expect(runPhase({ state: 'skipped', pane: null, chosen: true })).toBe('skipped');
    expect(runPhase({ state: 'skipped', pane: null })).toBe('startFailed');
    expect(runPhase({ state: 'skipped', pane: null, chosen: false })).toBe('startFailed');
  });

  it('makes no card and offers no 다시 실행 for it', () => {
    const cards = nowCards(home({ runs: [run({ id: 'skip-once', state: 'skipped', chosen: true, why: null })] }));
    expect(cards).toEqual([]);
  });

  it('does not clear an earlier failure of the same job, as it did not run', () => {
    const cards = nowCards(home({
      runs: [
        run({ id: 'skip-once', state: 'skipped', chosen: true, at: at(9) }),
        run({ id: 'budget', state: 'skipped', why: 'Today’s budget is spent', at: at(1) }),
      ],
    }));
    expect(cards.map((c) => [c.run.id, c.phase, c.action])).toEqual([['budget', 'startFailed', 'runAgain']]);
  });

  it('says it in words in every language, apart from the other phases', () => {
    for (const lang of [en, ko, ja, zh] as Record<string, string>[]) expect(lang[phaseKeys.skipped]).toBeTruthy();
    expect(t(phaseKeys.skipped)).not.toBe(t(phaseKeys.startFailed));
    const html = draw(home({ runs: [run({ id: 'skip-once', state: 'skipped', chosen: true })] }), { ...base, onRerun: none });
    expect(html).not.toContain('data-testid="bot-home-now-run"');
  });
});

describe('a schedule and a trigger of the same name are two jobs (MC-442)', () => {
  const both = [job(), job({ key: 'k-trigger', kind: 'GitHub', schedule: false })];

  it('does not let the trigger’s good run hide the schedule’s failure', () => {
    const cards = nowCards(home({
      jobs: both,
      runs: [
        run({ id: 'trigger-ok', job: 'k-trigger', state: 'done', pane: 'p', at: at(9) }),
        run({ id: 'schedule-budget', job: 'k-receipts', state: 'skipped', why: 'Today’s budget is spent', at: at(1) }),
      ],
    }));
    expect(cards.map((c) => [c.run.id, c.phase, c.action, c.jobKey])).toEqual([['schedule-budget', 'startFailed', 'runAgain', 'k-receipts']]);
  });

  it('a later good run of the same job still clears its failure', () => {
    const cards = nowCards(home({
      jobs: both,
      runs: [
        run({ id: 'schedule-ok', job: 'k-receipts', state: 'done', pane: 'p', at: at(9) }),
        run({ id: 'schedule-budget', job: 'k-receipts', state: 'skipped', why: 'Today’s budget is spent', at: at(1) }),
      ],
    }));
    expect(cards).toEqual([]);
  });
});
