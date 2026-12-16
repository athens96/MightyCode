// MC-441: before 다시 실행 the box says what it starts and what changed; it runs only on yes, and never while something blocks it.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { RerunConfirm } from './ReportBox';
import { rerunChoice, type BotReport, type RerunPreview } from './reportRules';

const t = translator([en]);
const report: BotReport = { id: 'x', handle: 'kong', status: 'report', summary: 'Sorted 12 receipts.', items: [], at: '2026-12-09T00:00:00Z', record: 'r1', job: 'Receipts', read: true, repeat: 1 };
const preview = (over: Partial<RerunPreview> = {}): RerunPreview => ({
  name: 'Receipts', workspace: 'home', folder: '/Users/me/Receipts', what: 'Ask · sort the receipts by date', same: true, changes: [], blocked: [], ...over,
});
const draw = (p: RerunPreview) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
  createElement(RerunConfirm, { report, preview: p, busy: false, onRun: () => {}, onCancel: () => {} })));

describe('다시 실행 asks first (MC-441)', () => {
  it('tells the same conditions from the job as it is now, and offers nothing to run while blocked', () => {
    expect(rerunChoice(preview())).toBe('bot.report.rerunSame');
    expect(rerunChoice(preview({ same: false, changes: ['The job changed since then.'] }))).toBe('bot.report.rerunNow');
    expect(rerunChoice(preview({ blocked: ['The last folder cannot be found.'] }))).toBeNull();
  });

  it('shows the job, what it does and where, and that nothing changed', () => {
    const html = draw(preview());
    expect(html).toContain('data-testid="rerun-confirm"');
    expect(html).toContain('Receipts');
    expect(html).toContain('/Users/me/Receipts');
    expect(html).toContain('sort the receipts by date');
    expect(html).toContain('data-testid="rerun-same"');
    expect(html).toContain(t('bot.report.rerunSame'));
    expect(html).toContain('data-testid="rerun-confirm-cancel"');
  });

  it('lists what changed and runs the job as set now', () => {
    const html = draw(preview({ same: false, changes: [en['automation.retryPreview.changedJob']] }));
    expect(html).toContain('data-testid="rerun-changes"');
    expect(html).toContain(en['automation.retryPreview.changedJob']);
    expect(html).toContain(t('bot.report.rerunNow'));
    expect(html).not.toContain('data-testid="rerun-same"');
  });

  it('lists what blocks it, with no run button, only cancel', () => {
    const html = draw(preview({ blocked: [en['automation.retryPreview.folderGone']] }));
    expect(html).toContain('data-testid="rerun-blocked"');
    expect(html).toContain(en['automation.retryPreview.folderGone']);
    expect(html).not.toContain('data-testid="rerun-confirm-run"');
    expect(html).toContain('data-testid="rerun-confirm-cancel"');
  });
});
