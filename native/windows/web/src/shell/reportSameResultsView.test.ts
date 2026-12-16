// MC-439: what the report box draws for two jobs that said the same, and for one job's runs that said the same.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store, emptyState } from '../store/store';
import { ReportCard, SameResultsLine } from './ReportBox';
import { foldSameResults, isSameResults, type BotReport } from './reportRules';

const services: AppServices = {
  bridge: { call: () => Promise.resolve(null) } as unknown as AppServices['bridge'],
  store: new Store(emptyState),
  t: translator([{}]),
};
const draw = (element: ReturnType<typeof createElement>) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, element));
const noop = () => {};
const report = (id: string, job: string, at: string): BotReport => ({
  id, handle: 'kong', pane: 'p-' + id, status: 'report', summary: 'Nothing new.', items: [], at, record: 'r-' + id, job, read: false, repeat: 1,
});
const card = (r: BotReport) => draw(createElement(ReportCard, {
  report: r, expanded: false, onToggle: noop, onOpenPane: noop, onGo: noop, onRerun: noop, onThumb: noop, onOpenUrl: noop,
}));

describe('the report box for same results', () => {
  it('draws two jobs that said the same as two cards, each naming its own job with its own 다시 실행', () => {
    const shown = foldSameResults([report('a', 'Library notices', '2026-12-16T00:10:00Z'), report('b', 'Pool notices', '2026-12-16T00:20:00Z')]);
    expect(shown.some(isSameResults)).toBe(false);
    const [library, pool] = shown.map((r) => card(r as BotReport));
    expect(library).toContain('Library notices');
    expect(library).not.toContain('Pool notices');
    expect(pool).toContain('Pool notices');
    expect(library).toContain('bot.report.rerun');
    expect(pool).toContain('bot.report.rerun');
  });

  it("draws one job's same results under one line that runs nothing", () => {
    const [group] = foldSameResults([report('a', 'Pool notices', '2026-12-16T00:20:00Z'), report('b', 'Pool notices', '2026-12-15T00:20:00Z')]);
    if (!group || !isSameResults(group)) throw new Error('expected one group');
    const closed = draw(createElement(SameResultsLine, { group, open: false, onToggle: noop }));
    expect(closed).toContain('data-testid="report-same-results"');
    expect(closed).toContain('aria-expanded="false"');
    expect(closed).toContain('bot.report.sameGroup');
    expect(closed).not.toContain('bot.report.rerun');
    expect(closed).not.toContain('report-thumb');
    const open = draw(createElement(SameResultsLine, { group, open: true, onToggle: noop }));
    expect(open).toContain('aria-expanded="true"');
    expect(open).toContain('bot.report.sameGroupHint');
    // Unfolded, each run is its own card with its own record's 다시 실행.
    expect(group.reports.map((r) => r.record)).toEqual(['r-a', 'r-b']);
    for (const r of group.reports) expect(card(r)).toContain('bot.report.rerun');
  });
});
