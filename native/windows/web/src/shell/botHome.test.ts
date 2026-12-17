import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotHomeView, type BotHomeActions } from './BotHome';
import botHomeCss from './botHome.css?raw';
import botSafetyCss from './botSafety.css?raw';
import ko from '@locales/ko.json';
import { headLine, isHome, jobLine, metricsLine, runLine, snapshotSkipText, snapshotStatusKey, spentWords, stepsLine, type BotHomeJob, type BotHomeModel, type BotHomeRun, type DryRunResult } from './botHomeRules';
import { ReportCard } from './ReportBox';

const t = translator([en]);
const now = new Date(2026, 10, 29, 8, 0);
const at = (hours: number) => new Date(2026, 10, 29, hours, 0).toISOString();
const job = (over: Partial<BotHomeJob> = {}): BotHomeJob => ({
  key: 'k', name: 'standup', kind: 'Schedule', schedule: true, what: '0 9 * * *', next: at(9), enabled: true, own: true, runnable: true, ...over,
});
const run = (over: Partial<BotHomeRun> = {}): BotHomeRun => ({ id: 'r', name: 'standup', state: 'done', word: 'Done', reason: 'Schedule', at: at(7), times: 1, ...over });
const home = (over: Partial<BotHomeModel> = {}): BotHomeModel => ({
  pane: 'p', handle: 'kong', title: 'kong', agent: 'Claude Code', permission: 'Ask', wide: false, asleep: false, muted: false, paused: false,
  spent: 0.5, approvals: [], jobs: [job()], runs: [], ...over,
});
const none = () => {};
const actions: BotHomeActions = {
  onRun: none, onTurn: none, onEnable: none, onDecide: none, onMute: none, onSleep: none, onResume: none, onSettings: none, onOpenPane: none, onOpenUrl: none, onClose: none,
};
const draw = (model: BotHomeModel) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
  createElement(BotHomeView, { home: model, note: null, busy: null, actions })));

describe('the bot home (MC-144)', () => {
  it('its head says what holds the bot back first, then what comes next', () => {
    expect(headLine(home({ paused: true, asleep: true }), t, now)).toBe('Everything paused');
    expect(headLine(home({ asleep: true }), t, now)).toBe(t('bot.sidebar.asleep'));
    expect(headLine(home({ budget: 0.5 }), t, now)).toBe("Over today's budget (warning only)");
    expect(headLine(home(), t, now)).toBe('Next today 09:00 · standup');
    expect(headLine(home({ jobs: [job({ next: null, schedule: false })] }), t, now)).toBe('Waiting for an event');
    expect(headLine(home({ jobs: [job({ next: null, runnable: false })] }), t, now)).toBe('Nothing planned');
    expect(spentWords(home(), t)).toBe('$0.50 today');
    expect(spentWords(home({ budget: 2 }), t)).toBe('$0.50 of $2.00 today');
  });

  it("a job's line says why it does not run, else when it does", () => {
    expect(jobLine(job(), t, now)).toContain('09:00');
    const off = jobLine(job({ why: 'Off' }), t, now);
    expect(off.startsWith('Off · ')).toBe(true);
    expect(off).not.toContain('09:00');
    expect(jobLine(job({ schedule: false, kind: 'GitHub', what: 'ci_failed', next: null }), t, now)).toBe('GitHub · ci_failed');
  });

  it("a run's line counts alike skips and says why", () => {
    expect(runLine(run({ state: 'skipped', word: 'Skipped', times: 12, why: 'nothing to do' }), now)).toBe('07:00 · Skipped ×12 · nothing to do');
    expect(runLine(run({ costUsd: 0.1234 }), now)).toBe('07:00 · Done · $0.12 · Schedule');
  });

  it('only a model is drawn', () => {
    expect(isHome(home())).toBe(true);
    for (const bad of [null, undefined, {}, 'x', { handle: 'a' }]) expect(isHome(bad)).toBe(false);
  });

  it('draws what waits, the jobs and the runs, and turns only the app’s own jobs', () => {
    const html = draw(home({
      approvals: [{ id: 'a', name: 'release', what: 'run /release', subject: 'MC-1', title: 'v1', at: at(6) }],
      jobs: [job(), job({ key: 'y', name: 'fromFile', own: false })],
      runs: [run({ url: 'https://x.test/1' })],
    }));
    expect(html).toContain('data-testid="bot-home-needs"');
    expect(html.match(/data-testid="bot-home-job"/g)).toHaveLength(2);
    expect(html.match(/aria-label="standup"/g)).toHaveLength(1);
    expect(html).toContain('.mighty.yaml');
    expect(html).not.toContain('aria-label="fromFile"');
    expect(html).not.toContain('bot-home-paused');
    expect(draw(home({ paused: true }))).toContain('data-testid="bot-home-paused"');
    // No key shows as itself.
    expect(html).not.toMatch(/botHome\.|automation\.[a-z]/);
  });

  it('its cards have no colored left edge', () => {
    expect(botHomeCss).not.toMatch(/border-left|border-inline-start|inset \d+px 0 0/);
  });
});

describe('the bot home figures and steps (MC-183, MC-187)', () => {
  it('a window reads as one line, or says there are no runs', () => {
    const m = { days: 7, runs: 5, done: 3, failed: 1, successPercent: 75, quiet: 40, interventions: 2, averageCost: 0.2, spent: 0.4 };
    expect(metricsLine(m, t)).toBe('5 runs · 75% succeeded · 40 quiet passes · 2 interventions · $0.20 per run');
    expect(metricsLine({ ...m, runs: 0, quiet: 0, successPercent: null, averageCost: null }, t)).toBe('No runs yet');
  });
  it("a run's steps go in one line with their branch and exit", () => {
    expect(stepsLine([
      { id: 'check', kind: 'shell', state: 'done', ms: 1200, exit: 1 },
      { id: 'pick', kind: 'decide', state: 'done', ms: 40, route: 'fix' },
      { id: 'work', kind: 'ask', state: 'skipped', ms: 0 },
    ])).toBe('check ✓ exit 1 1.2 s · pick ✓ → fix · work ⏭');
  });
  it('a bot just made shows its first hello and the figures', () => {
    const html = draw(home({
      onboarding: { greeting: 'Hello', facts: ['Works in: /w'], jobs: [{ key: 'k', name: 'standup', what: '0 9 * * *', schedule: true }], ask: 'Turn them on?' },
      metrics: [{ days: 7, runs: 0, done: 0, failed: 0, quiet: 0, interventions: 0, spent: 0 }],
    }));
    expect(html).toContain('data-testid="bot-home-onboarding"');
    expect(html).toContain('Turn them on?');
    expect(html).toContain('Every day at 9:00 AM');
    expect(html).not.toContain('0 9 * * *');
    expect(html).toContain('data-testid="bot-home-metrics"');
    expect(draw(home())).not.toContain('bot-home-onboarding');
  });

  it('draws plain-language edit-by-words, copy and recipe export actions (MC-176, MC-177)', () => {
    const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
      createElement(BotHomeView, {
        home: home(),
        note: null,
        busy: null,
        actions: { ...actions, onEditByWords: none, onCopy: none, onExportRecipe: none },
      })));
    expect(html).toContain('data-testid="bot-home-edit-by-words"');
    expect(html).toContain('data-testid="bot-home-copy"');
    expect(html).toContain('data-testid="bot-home-export"');
    expect(html).toContain('Every day at 9:00 AM');
    expect(html).not.toContain('0 9 * * *');
  });
});

describe('bot safety: non-Git folder snapshots, revert, and Dry Run (MC-179)', () => {
  const tKo = translator([ko as Record<string, string>]);

  it('shows Dry Run button, preview plan/expected changes, and one-click execute & enable schedule', () => {
    const preview: DryRunResult = {
      ok: true,
      jobKey: 'k',
      jobName: 'standup',
      jobEnabled: false,
      jobOwn: true,
      schedule: true,
      summary: '메모 폴더를 정리하고 오늘 할 일을 요약합니다.',
      plan: ['notes.md 읽기', 'todo.md 생성'],
      expectedChanges: [
        { action: 'create', path: 'todo.md', detail: '오늘 할 일 목록 작성' },
        { action: 'move', path: 'archive/old.md', fromPath: 'old.md', detail: '지난 메모 보관' },
        { action: 'delete', path: 'tmp.txt', detail: '임시 파일 정리' },
      ],
      model: 'claude-sonnet',
      costUsd: 0.03,
    };
    const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t: tKo } as unknown as AppServices },
      createElement(BotHomeView, {
        home: home({ jobs: [job({ enabled: false, own: true, canDryRun: true })] }),
        note: null,
        busy: null,
        dryRun: preview,
        onDismissDryRun: none,
        actions: { ...actions, onDryRun: none, onRunOnce: none, onRevert: none },
      })));
    expect(html).toContain('data-testid="bot-home-dry-run"');
    expect(html).toContain('미리보기 실행');
    expect(html).toContain('data-testid="bot-home-dry-run-result"');
    expect(html).toContain('읽기 전용으로 실행해 어떤 파일도 바뀌지 않았습니다.');
    expect(html).toContain('notes.md 읽기');
    expect(html).toContain('old.md → archive/old.md');
    expect(html).toContain('data-testid="bot-home-dry-run-execute"');
    expect(html).toContain('이대로 실제 실행');
    expect(html).toContain('data-testid="bot-home-dry-run-enable"');
    expect(html).toContain('일정 켜기');
    expect(html).not.toMatch(/bot\.dryRun\.|bot\.snapshot\./);
  });

  it('shows non-Git snapshot file changes (create/modify/move/delete), revert action, reverted badge, and skipped notice', () => {
    const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t: tKo } as unknown as AppServices },
      createElement(BotHomeView, {
        home: home({
          runs: [
            run({
              id: 'r1',
              snapshot: {
                id: 'snap-1',
                changes: [
                  { status: 'M', path: 'notes.md' },
                  { status: 'R', path: 'done/memo.md', oldPath: 'memo.md' },
                  { status: 'D', path: 'obsolete.txt' },
                  { status: 'A', path: 'summary.md' },
                ],
                more: 2,
              },
            }),
            run({
              id: 'r2',
              snapshot: {
                id: 'snap-2',
                changes: [{ status: 'M', path: 'a.txt' }],
                revertedAt: '2026-11-29T08:10:00Z',
              },
            }),
            run({
              id: 'r3',
              snapshot: {
                id: 'snap-3',
                changes: [],
                skipped: { kind: 'tooManyFiles', count: 6001, limit: 5000 },
              },
            }),
          ],
        }),
        note: null,
        busy: null,
        actions: { ...actions, onRevert: none },
      })));
    expect(html).toContain('data-testid="bot-home-snapshot-changes"');
    expect(html).toContain('memo.md → done/memo.md');
    expect(html).toContain('외 2개 더');
    expect(html).toContain('data-testid="bot-home-snapshot-revert"');
    expect(html).toContain('변경 전으로 되돌리기');
    expect(html).toContain('data-testid="bot-home-snapshot-reverted"');
    expect(html).toContain('되돌림 완료');
    expect(html).toContain('data-testid="bot-home-snapshot-skipped"');
    expect(html).toContain('6001');
    expect(snapshotStatusKey('R')).toBe('bot.snapshot.status.R');
    expect(snapshotSkipText({ id: 's', changes: [], skipped: { kind: 'tooLarge', bytes: 150 * 1024 * 1024, limit: 100 * 1024 * 1024 } }, tKo)).toContain('150MB');
  });

  it('lists what the snapshot could not see as 복원 대상 아님, with the rest counted, and nothing when it saw everything (MC-323)', () => {
    const drawRuns = (runs: BotHomeRun[], tr = tKo) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t: tr } as unknown as AppServices },
      createElement(BotHomeView, { home: home({ runs }), note: null, busy: null, actions: { ...actions, onRevert: none } })));
    const html = drawRuns([
      run({ id: 'r1', snapshot: { id: 'snap-1', changes: [{ status: 'M', path: 'notes.md' }], notCovered: ['locked.md', 'link.md'], notCoveredMore: 3 } }),
    ]);
    expect(html).toContain('data-testid="bot-home-snapshot-changes"');
    expect(html).toContain('data-testid="bot-home-snapshot-not-covered"');
    expect(html).toContain('복원 대상 아님');
    expect(html).toContain('locked.md');
    expect(html).toContain('link.md');
    expect(html).toContain('외 3개 더');
    expect(html).not.toMatch(/bot\.snapshot\./);
    // No changes, yet paths it could not see: the box shows that list alone, without a revert button.
    const alone = drawRuns([run({ id: 'r2', snapshot: { id: 'snap-2', changes: [], notCovered: ['link.md'] } })]);
    expect(alone).toContain('data-testid="bot-home-snapshot-not-covered-only"');
    expect(alone).not.toContain('data-testid="bot-home-snapshot-revert"');
    // Saw everything: no section.
    const plain = drawRuns([run({ id: 'r3', snapshot: { id: 'snap-3', changes: [{ status: 'A', path: 'a.md' }] } })]);
    expect(plain).not.toContain('not-covered');
    expect(drawRuns([run({ id: 'r4', snapshot: { id: 'snap-4', changes: [] } })])).not.toContain('bot-home-snapshot');
    // Every language has the words.
    expect(drawRuns([run({ id: 'r1', snapshot: { id: 'snap-1', changes: [], notCovered: ['x'] } })], t)).toContain('Not restorable');
  });

  it('draws snapshot changes and revert action on bot report cards too', () => {
    const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t: tKo } as unknown as AppServices },
      createElement(ReportCard, {
        report: {
          id: 'rep-1',
          handle: '정리봇',
          pane: 'p1',
          status: 'report',
          summary: '문서 정리를 마쳤습니다.',
          items: [],
          at: at(7),
          read: true,
          repeat: 1,
          snapshot: {
            id: 'snap-rep',
            changes: [{ status: 'M', path: 'draft.md' }, { status: 'D', path: 'old.md' }],
          },
        },
        expanded: false,
        onToggle: none,
        onOpenPane: none,
        onGo: none,
        onRerun: none,
        onThumb: none,
        onOpenUrl: none,
        onRevert: none,
      })));
    expect(html).toContain('data-testid="report-card-snapshot-changes"');
    expect(html).toContain('data-testid="report-card-snapshot-revert"');
    expect(html).toContain('변경 전으로 되돌리기');
  });

  it('botSafety.css uses uniform 4-sided borders and never a colored left edge', () => {
    expect(botSafetyCss).not.toMatch(/border-left|border-inline-start|inset \d+px 0 0/);
  });

  it('shows no-OS-sandbox chip/note when sandboxed is false (Windows) and reports external changes without claiming revert when sandboxed', () => {
    const winHtml = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t: tKo } as unknown as AppServices },
      createElement(BotHomeView, {
        home: home({ jobs: [job({ canDryRun: true })] }),
        note: null,
        busy: null,
        dryRun: { ok: true, jobKey: 'k', jobName: 'standup', summary: '계획', plan: [], expectedChanges: [], sandboxed: false },
        onDismissDryRun: none,
        actions: { ...actions, onDryRun: none },
      })));
    expect(winHtml).toContain('data-testid="bot-home-dry-run-no-sandbox"');
    expect(winHtml).toContain('data-testid="bot-home-dry-run-no-sandbox-note"');
    expect(winHtml).toContain('OS 샌드박스 없음');

    const macExternalHtml = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t: tKo } as unknown as AppServices },
      createElement(BotHomeView, {
        home: home({ jobs: [job({ canDryRun: true })] }),
        note: null,
        busy: null,
        dryRun: {
          ok: true, jobKey: 'k', jobName: 'standup', summary: '계획', plan: [], expectedChanges: [],
          sandboxed: true, writeBlocked: true, reverted: false, blockedPaths: ['notes.md'],
        },
        onDismissDryRun: none,
        actions: { ...actions, onDryRun: none },
      })));
    expect(macExternalHtml).not.toContain('data-testid="bot-home-dry-run-no-sandbox"');
    expect(macExternalHtml).toContain('외부 변경(1건)');
    expect(snapshotSkipText({ id: 's', changes: [], skipped: { kind: 'storeFull', used: 512 * 1024 * 1024, limit: 512 * 1024 * 1024 } }, tKo)).toContain('512MB');
  });
});
