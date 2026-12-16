// MC-440: 이번만 건너뛰기 skips a schedule's coming fire alone and says so first; 이 요청 취소 takes out one waiting request alone.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotHomeView, type BotHomeActions } from './BotHome';
import { nowCards, skipOffer, type BotHomeJob, type BotHomeModel, type BotHomeRun } from './botHomeRules';

const t = translator([en]);
const nine = new Date(Date.UTC(2026, 11, 16, 0, 0)).toISOString();
const job = (over: Partial<BotHomeJob> = {}): BotHomeJob => ({
  key: 'k-summary', name: 'Morning summary', kind: 'Schedule', schedule: true, what: '0 9 * * *', next: nine, enabled: true, own: true, runnable: true, ...over,
});
const run = (over: Partial<BotHomeRun> = {}): BotHomeRun => ({ id: 'r', name: 'Morning summary', state: 'running', word: 'Running', reason: 'Schedule', at: nine, times: 1, pane: 'p', ...over });
const home = (over: Partial<BotHomeModel> = {}): BotHomeModel => ({
  pane: 'p', handle: 'kong', title: 'kong', agent: 'Claude Code', permission: 'Ask', wide: false, asleep: false, muted: false, paused: false,
  spent: 0, approvals: [], jobs: [job()], runs: [run({ state: 'done' })], ...over,
});
const none = () => {};
const actions: BotHomeActions = {
  onRun: none, onTurn: none, onEnable: none, onDecide: none, onMute: none, onSleep: none, onResume: none, onSettings: none, onOpenPane: none,
  onOpenUrl: none, onClose: none, onSkipOnce: none, onCancelWaiting: none,
};
const draw = (model: BotHomeModel, acts: BotHomeActions = actions) =>
  renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices }, createElement(BotHomeView, { home: model, note: null, busy: null, actions: acts })));

describe('이번만 건너뛰기 (MC-440)', () => {
  it("offers to skip a schedule's coming fire, to take back a skipped one, and nothing for a trigger or a job that does not run", () => {
    expect(skipOffer(job())).toEqual({ kind: 'skip', at: nine });
    expect(skipOffer(job({ skipped: nine }))).toEqual({ kind: 'undo', at: nine });
    expect(skipOffer(job({ schedule: false }))).toBeNull();
    expect(skipOffer(job({ next: null }))).toBeNull();
    expect(skipOffer(job({ runnable: false }))).toBeNull();
  });

  it('draws 이번만 건너뛰기 beside 지금 실행, and a skipped fire with what stays and 건너뛰기 취소', () => {
    const offered = draw(home());
    expect(offered).toContain('data-testid="bot-home-skip"');
    expect(offered).toContain(t('botHome.skipOnce'));
    const skipped = draw(home({ jobs: [job({ skipped: nine })] }));
    expect(skipped).toContain('data-testid="bot-home-skipped"');
    expect(skipped).toContain('data-testid="bot-home-skip-undo"');
    expect(skipped).not.toContain('data-testid="bot-home-skip"');
    expect(skipped).toContain('Morning summary');
    expect(draw(home(), { ...actions, onSkipOnce: undefined })).not.toContain('data-testid="bot-home-skip"');
  });

  it('says in every language that only this fire is skipped and the next ones stay', () => {
    for (const words of [en, ko] as Record<string, string>[]) {
      for (const key of ['botHome.skipOnce', 'botHome.skipOnce.what', 'botHome.skipOnce.done', 'botHome.skipOnce.undo', 'botHome.skipOnce.gone', 'botHome.switchHelp']) {
        expect(words[key], key).toBeTruthy();
      }
    }
    expect(t('botHome.skipOnce.what', { at: 'today 09:00', name: 'Morning summary' })).toBe('Only Morning summary at today 09:00 is skipped. The next ones stay.');
  });
});

describe('이 요청 취소 (MC-440)', () => {
  it('only a request waiting its turn can be cancelled, and the card says only it is', () => {
    const cards = nowCards(home({ runs: [run({ id: 'waiting', queued: true }), run({ id: 'going', at: nine })] }));
    expect(cards.map((c) => [c.run.id, c.cancellable])).toEqual([['waiting', true], ['going', false]]);
    const html = draw(home({ runs: [run({ id: 'waiting', queued: true }), run({ id: 'going' })] }));
    expect((html.match(/data-testid="bot-home-now-cancel"/g) ?? []).length).toBe(1);
    expect(html).toContain(t('botHome.cancel.what'));
    for (const key of ['botHome.cancel', 'botHome.cancel.what', 'botHome.cancel.done', 'botHome.cancel.started']) {
      expect((ko as Record<string, string>)[key], key).toBeTruthy();
    }
  });
});
