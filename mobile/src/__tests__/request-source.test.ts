import { resetLanguage, t } from '@/lib/i18n';
import { normalizeMighty } from '@/lib/mighty';
import { parseRequestSource, requestSourceLabel } from '@/lib/request-source';

describe('where a request was sent from (MC-523)', () => {
  beforeEach(() => resetLanguage());

  it('names the kind, then the device', () => {
    expect(requestSourceLabel({ kind: 'web', name: 'Chrome' })).toBe(`${t('transcript.source.web')} · Chrome`);
    expect(requestSourceLabel({ kind: 'desktop' })).toBe(t('transcript.source.desktop'));
  });

  it('drops what it cannot show', () => {
    for (const raw of [undefined, null, 'phone', {}, { kind: 1 }, { kind: 'watch' }, { kind: 'toString' }]) {
      expect(parseRequestSource(raw)).toBeUndefined();
    }
    expect(parseRequestSource({ kind: 'phone', name: 3 })).toEqual({ kind: 'phone' });
    expect(parseRequestSource({ kind: 'phone', name: ' a\u202e\nb ' })).toEqual({ kind: 'phone', name: 'a b' });
    expect(parseRequestSource({ kind: 'phone', name: 'x'.repeat(100) })?.name).toHaveLength(64);
  });

  it('comes with the run in the Mighty view', () => {
    const run = (source: unknown) => normalizeMighty({ style: 'cli', runs: [{ id: 'r1', input: 'x', status: 'completed', source, blocks: [] }] })!.runs[0]!;
    expect(run({ kind: 'bot', name: 'Kkami' }).source).toEqual({ kind: 'bot', name: 'Kkami' });
    expect(run(undefined).source).toBeUndefined();
  });
});
