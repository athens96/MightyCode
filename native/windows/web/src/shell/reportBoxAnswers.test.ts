// @vitest-environment jsdom
// The report box's decisions: an approval, a proposal and 다시 실행 send exactly what was pressed, and a decision the host did not
// take keeps its card.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import type { BotProposal } from './botSkillsRules';
import type { Approval } from './eventRules';
import { openReportBoxEvent, ReportBoxHost } from './ReportBox';
import type { BotReport } from './reportRules';

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const at = '2026-12-20T00:00:00Z';
const approval = {
  id: 'a1', key: 'k', name: '배포', workspace: 'repo', inbox: 'i', event: { type: 'push', subject: 'main', title: '' }, what: 'deploy', at,
} as unknown as Approval;
const proposal: BotProposal = { id: 'pr1', handle: 'bot', kind: 'rules', why: 'feedback', draft: '- 짧게', summary: '', sources: [], external: false, at, findings: [] };
const report: BotReport = { id: 'r1', handle: 'bot', status: 'failed', summary: 's', items: [], at, record: 'rec', read: true, repeat: 1, eventUrl: 'file:///etc/passwd' };
let answers: Record<string, unknown>;
let root: ReturnType<typeof createRoot>;

const open = async (tab: 'events' | 'bots') => {
  await act(async () => root.render(createElement(ServicesContext.Provider,
    { value: { bridge: { call }, store: new Store(), t: (key: string) => key } as unknown as AppServices }, createElement(ReportBoxHost))));
  await act(async () => { window.dispatchEvent(new CustomEvent(openReportBoxEvent, { detail: { tab } })); });
};
const find = (id: string) => document.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`)!;
const press = (id: string) => act(async () => find(id).click());
const pressWord = (word: string) => act(async () => [...document.querySelectorAll('button')].find((item) => item.textContent === word)!.click());
const sent = (method: string) => call.mock.calls.filter(([name]) => name === method).map(([, args]) => args);

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  answers = {
    automationEvents: { events: [] }, automationApprovals: { approvals: [approval] }, botReports: { reports: [report] },
    botProposals: { proposals: [proposal] }, notices: { notices: [] },
  };
  call.mockReset().mockImplementation((method) => Promise.resolve(answers[method] ?? null));
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  vi.unstubAllGlobals();
});

it.each([['approval-run', true], ['approval-skip', false]])('decides an approval as pressed (%s) and takes its card away', async (button, run) => {
  await open('events');
  answers.automationApprovalDecide = { ok: true };
  await press(button);
  expect(sent('automationApprovalDecide')).toEqual([{ id: 'a1', run }]);
  expect(find('approval-card')).toBeNull();
});

it.each([['proposal-apply', true], ['proposal-discard', false]])('decides a proposal as pressed (%s) and takes its card away', async (button, apply) => {
  await open('bots');
  answers.botProposalDecide = { ok: true };
  await press(button);
  expect(sent('botProposalDecide')).toEqual([{ id: 'pr1', apply }]);
  expect(find('proposal-card')).toBeNull();
});

it('keeps the card and says why when the host did not take the decision', async () => {
  answers.automationApprovalDecide = { ok: false, error: '자동화가 멈춰 있습니다' };
  await open('events');
  await press('approval-run');
  expect(find('approval-card')).not.toBeNull();
  expect(document.querySelector('.report-box-note')!.textContent).toBe('자동화가 멈춰 있습니다');
  answers.botProposalDecide = { ok: false, error: '파일이 바뀌었습니다' };
  await press('notice-tab-bots');
  await press('proposal-apply');
  expect(find('proposal-card')).not.toBeNull();
  expect(document.querySelector('.report-box-note')!.textContent).toBe('파일이 바뀌었습니다');
});

it('runs a report again only after the yes, for the job the check showed', async () => {
  answers.botReportRerunPreview = { name: 'nightly', what: 'w', same: true, changes: [], blocked: [], version: 'v3' };
  answers.botReportRerun = { ok: true };
  await open('bots');
  await pressWord('bot.report.rerun');
  expect(sent('botReportRerun')).toEqual([]);
  await press('rerun-confirm-cancel');
  expect(find('rerun-confirm')).toBeNull();
  await pressWord('bot.report.rerun');
  await press('rerun-confirm-run');
  expect(sent('botReportRerun')).toEqual([{ id: 'r1', version: 'v3' }]);
});

it('never opens an event address that is not a web page', async () => {
  await open('bots');
  await act(async () => document.querySelector<HTMLButtonElement>('[data-testid="report-box"] article:not([data-testid="proposal-card"]) .report-card-head')!.click());
  await pressWord('bot.report.event');
  expect(sent('openUrl')).toEqual([]);
});
