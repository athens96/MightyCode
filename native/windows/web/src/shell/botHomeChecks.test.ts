// MC-445: a quiet day on the bot home says whether it looked and found nothing new or could not look (the app closed, the target not
// reached, an empty answer), with the time; the check history is view only and 지금 실행 says it runs the job.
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
import { checkKindKeys, checkLogLine, lastCheckLine, pastWhen, windowLine, type JobChecks } from './botChecks';
import type { BotHomeJob, BotHomeModel } from './botHomeRules';

const t = translator([en]);
const tk = translator([ko]);
const now = new Date(2026, 11, 17, 12, 0);
const local = (day: number, hour: number) => new Date(2026, 11, day, hour, 0).toISOString();
const checks = (over: Partial<JobChecks> = {}): JobChecks => ({
  lastChecked: { kind: 'nothingNew', at: local(17, 9), times: 1 },
  missed: [{ kind: 'unreachable', to: local(16, 18), count: 1 }],
  log: [
    { kind: 'nothingNew', at: local(17, 9), times: 1 },
    { kind: 'unreachable', at: local(16, 18), times: 1 },
    { kind: 'nothingNew', at: local(16, 9), times: 3, byHand: false },
  ],
  ...over,
});
const job = (over: Partial<BotHomeJob> = {}): BotHomeJob => ({
  key: 'k-news', name: 'Morning news', kind: 'Schedule', schedule: true, what: '0 9 * * *', next: null, enabled: true, own: true, runnable: true, ...over,
});
const home = (over: Partial<BotHomeModel> = {}): BotHomeModel => ({
  pane: 'p', handle: 'kong', title: 'kong', agent: 'Claude Code', permission: 'Ask', wide: false, asleep: false, muted: false, paused: false,
  spent: 0, approvals: [], jobs: [job({ checks: checks() })], runs: [], ...over,
});
const none = () => {};
const actions: BotHomeActions = {
  onRun: none, onTurn: none, onEnable: none, onDecide: none, onMute: none, onSleep: none, onResume: none, onSettings: none, onOpenPane: none,
  onOpenUrl: none, onClose: none,
};
const draw = (model: BotHomeModel, say = t) =>
  renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t: say } as unknown as AppServices }, createElement(BotHomeView, { home: model, note: null, busy: null, actions })));

describe('확인하지 못한 날 (MC-445)', () => {
  it('says the last look that went through and the time it could not look, like the example', () => {
    expect(lastCheckLine(checks(), tk, now)).toBe('오늘 09:00에는 새 소식이 없었어요.');
    expect(windowLine(checks().missed[0]!, tk, now)).toBe('어제 18:00에는 연결이 안 돼 확인하지 못했어요.');
    expect(pastWhen(local(14, 8), tk, now)).toBe('12-14 08:00');
  });

  it('never reads an empty answer as nothing new, and tells each reason apart', () => {
    const words = new Set(Object.values(checkKindKeys).map((key) => t(key)));
    expect(words.size).toBe(Object.keys(checkKindKeys).length);
    const empty = windowLine({ kind: 'noAnswer', to: local(17, 9), count: 1 }, t, now);
    expect(empty).not.toBe(windowLine({ kind: 'unreachable', to: local(17, 9), count: 1 }, t, now));
    expect(empty).not.toContain(t('botHome.check.kind.nothingNew'));
    // A look that never went through says so, not "nothing new".
    expect(lastCheckLine(checks({ lastChecked: null }), t, now)).toBe(t('botHome.check.none'));
    expect(lastCheckLine({ missed: [], log: [] }, t, now)).toBeNull();
  });

  it('gives a closed app only its time range, never a guessed count, and a count only when it is known', () => {
    const closed = windowLine({ kind: 'missed', from: local(16, 9), to: local(16, 18), count: null }, tk, now);
    expect(closed).toContain('어제 09:00~어제 18:00 사이');
    expect(closed).not.toMatch(/\d+번/);
    expect(closed).toContain('모두 봤다고 할 수는 없어요');
    expect(windowLine({ kind: 'unreachable', from: local(16, 9), to: local(16, 18), count: 4 }, tk, now)).toContain('(4번)');
    expect(checkLogLine({ kind: 'nothingNew', at: local(17, 9), times: 3, byHand: true }, t, now)).toBe('today 09:00 · Nothing new ×3 · Run by you');
  });

  it('draws the looks on the job card, the history as a view-only disclosure, and 지금 실행 as running the job', () => {
    const html = draw(home());
    expect(html).toContain('data-testid="bot-home-check-last"');
    expect((html.match(/data-testid="bot-home-check-missed"/g) ?? []).length).toBe(1);
    expect(html).toMatch(/<details class="bot-home-check-log" data-testid="bot-home-check-log"><summary>View check history<\/summary>/);
    expect((html.match(/data-testid="bot-home-check-entry"/g) ?? []).length).toBe(3);
    expect(html).toContain(t('botHome.check.viewOnly'));
    // The history has no button in it: reading it runs nothing.
    const history = html.slice(html.indexOf('<details'), html.indexOf('</details>'));
    expect(history).not.toContain('<button');
    expect(html).toMatch(/data-testid="bot-home-run" title="Runs this job for real now\. It is not a check-only button\."/);
    expect(draw(home({ jobs: [job()] }))).not.toContain('bot-home-checks');
    expect(draw(home(), tk)).toContain('확인 기록 보기');
  });

  it('has every word in every language', () => {
    const keys = [
      ...Object.values(checkKindKeys), 'botHome.check.last.nothingNew', 'botHome.check.last.found', 'botHome.check.none', 'botHome.check.history',
      'botHome.check.viewOnly', 'botHome.check.byHand', 'botHome.check.yesterday', 'botHome.runNow.help', 'checks.window.range', 'checks.window.missed',
      'checks.window.unreachable', 'checks.window.noAnswer', 'checks.window.count', 'checks.noAnswer.report', 'checks.byHand.nothing', 'automation.reason.covered',
    ];
    for (const words of [en, ko, ja, zh] as Record<string, string>[]) {
      for (const key of keys) expect(words[key], key).toBeTruthy();
    }
  });
});
