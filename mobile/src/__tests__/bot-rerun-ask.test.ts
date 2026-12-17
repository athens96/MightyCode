import { CAPABILITIES } from '@/api/types';
import { parseRerunPreview, rerunAsk } from '@/lib/bots';
import { t } from '@/lib/i18n';

/** MC-441: the phone's 다시 실행 asks first what it would start, as the desktop's does, and never offers to run what is blocked. */
describe('rerun asks first on the phone (MC-441)', () => {
  const report = { job: 'Receipts', summary: '영수증 정리' };

  it('knows the capability and reads the desktop preview', () => {
    expect(CAPABILITIES).toContain('rerunPreview');
    const preview = parseRerunPreview({
      name: 'Receipts', workspace: 'books', what: 'Sort the receipts', folder: '/Users/me/books', same: false, changes: ['its prompt'], blocked: [],
    });
    expect(preview).toMatchObject({ name: 'Receipts', workspace: 'books', what: 'Sort the receipts', folder: '/Users/me/books', same: false, changes: ['its prompt'] });
    expect(parseRerunPreview(null)).toBeUndefined();
    expect(parseRerunPreview({ error: 'gone' })).toMatchObject({ error: 'gone' });
  });

  it('shows what it starts and what changed, with the button for the job as it is now', () => {
    const ask = rerunAsk(parseRerunPreview({ name: 'Receipts', what: 'Sort the receipts', same: false, changes: ['its prompt'], blocked: [] }), report, t);
    expect(ask.title).toBe(t('bot.report.rerunCheck'));
    expect(ask.description).toContain('Sort the receipts');
    expect(ask.description).toContain(`${t('bot.report.rerunChanged')}: its prompt`);
    expect(ask.confirmLabel).toBe(t('bot.report.rerunNow'));
    const same = rerunAsk(parseRerunPreview({ name: 'Receipts', what: 'Sort', same: true, changes: [], blocked: [] }), report, t);
    expect(same.confirmLabel).toBe(t('bot.report.rerunSame'));
    expect(same.description).toContain(t('bot.report.rerunUnchanged'));
  });

  it('offers no run while something blocks it', () => {
    const ask = rerunAsk(parseRerunPreview({ name: 'Receipts', what: 'Sort', same: true, changes: [], blocked: ['All bots are paused'] }), report, t);
    expect(ask.confirmLabel).toBeUndefined();
    expect(ask.description).toContain(`${t('bot.report.rerunBlocked')}: All bots are paused`);
    expect(ask.description).not.toContain(t('bot.report.rerunUnchanged'));
  });

  it('says why when there is nothing to run again', () => {
    const ask = rerunAsk(parseRerunPreview({ error: 'This run cannot be found.' }), report, t);
    expect(ask).toMatchObject({ error: 'This run cannot be found.' });
    expect(ask.confirmLabel).toBeUndefined();
  });

  it('still asks before running on a desktop too old to preview, naming the job', () => {
    const ask = rerunAsk(undefined, report, t);
    expect(ask.description).toContain('Receipts');
    expect(ask.confirmLabel).toBe(t('bot.report.rerun'));
  });
});
