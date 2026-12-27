import { summarizeWork, workText, type WorkPane } from '@/api/my-work';
import { resetLanguage, t } from '@/lib/i18n';

const shopping: WorkPane = { id: 'checkout', hostId: 'mac', pendingQuestions: 2, pendingPermissions: 1 };
const initial = summarizeWork([shopping]);

describe('My tasks on the desktop, phone and web', () => {
  it('counts one pane with three decisions, independent of a notification dot or completed panes', () => {
    const finished = Array.from({ length: 5 }, (_, index) => ({ id: String(index), status: 'completed' }));
    expect(summarizeWork([shopping, ...finished])).toEqual(initial);
    expect(initial).toEqual({
      windows: 1, requests: 3, questions: 2, permissions: 1, unspecified: 0, computer: 0, checking: false,
    });
    expect(summarizeWork([{ ...shopping, pendingQuestions: 1 }])).toEqual({ ...initial, requests: 2, questions: 1 });
    expect(summarizeWork(finished)).toMatchObject({ windows: 0, requests: 0 });
  });

  it('deduplicates another reference to one window, never the same pane id on a second computer', () => {
    const alsoABot = { ...shopping, bot: 'lulu' };
    expect(summarizeWork([shopping, alsoABot])).toEqual(initial);
    expect(summarizeWork([shopping, { ...alsoABot, hostId: 'win' }])).toMatchObject({ windows: 2, requests: 6 });
    expect(summarizeWork([{ ...shopping, id: 'b/c', hostId: 'a' }, { ...shopping, id: 'c', hostId: 'a/b' }]).requests).toBe(6);
  });

  it('does not add legacy totals twice or infer a question from a stale notification', () => {
    expect(summarizeWork([{ ...shopping, waitingCount: 3 }])).toEqual(initial);
    expect(summarizeWork([{ id: 'old', waitingCount: 3 }])).toMatchObject({
      windows: 1, requests: 3, unspecified: 3, questions: 0, permissions: 0,
    });
    const notified = { id: 'read', attention: { kind: 'question' } };
    expect(summarizeWork([notified]).requests).toBe(0);
  });

  it('keeps computer-only decisions, terminal prompts and read-only access out of the answerable count', () => {
    const mixed = { ...shopping, pendingPermissions: 2, computerPermissions: 1, hostOnly: true };
    expect(summarizeWork([mixed])).toEqual({ ...initial, computer: 2 });
    expect(summarizeWork([mixed], { respond: false })).toMatchObject({
      windows: 0, requests: 0, questions: 0, permissions: 0, computer: 5,
    });
    expect(summarizeWork([{ id: 'prompt', hostOnly: true }])).toMatchObject({ windows: 0, requests: 0, computer: 1 });
  });

  it('marks unconfirmed state without resurrecting cached requests, including with one computer still live', () => {
    const gone = { ...shopping, hostId: 'win', connected: false };
    expect(summarizeWork([gone, shopping])).toEqual({ ...initial, checking: true });
    expect(summarizeWork([shopping], { connected: false })).toMatchObject({ windows: 0, requests: 0, checking: true });
    expect(summarizeWork([], { connected: false }).checking).toBe(true);
    expect(summarizeWork([gone, { ...gone, connected: true }])).toEqual({ ...initial, checking: true });
  });

  it('does not trust invalid or oversized subtotals', () => {
    expect(summarizeWork([{ ...shopping, pendingPermissions: -2, pendingQuestions: Number.NaN, waitingCount: 1.5 }]).requests).toBe(0);
    expect(summarizeWork([{ ...shopping, computerPermissions: 99 }])).toMatchObject({ requests: 2, permissions: 0, computer: 1 });
  });

  it('names units and both kinds without relabeling an old total as a permission', () => {
    resetLanguage('ko');
    try {
      const words = workText(t);
      expect(words.summary(initial)).toBe('창 1개 · 답할 요청 3건');
      expect(words.breakdown(initial)).toBe('질문 2건 · 권한 요청 1건');
      expect(words.breakdown(summarizeWork([{ id: 'old', waitingCount: 3 }]))).toBe(words.requests(3));
    } finally {
      resetLanguage();
    }
  });
});
