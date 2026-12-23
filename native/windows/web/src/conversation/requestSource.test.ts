import { describe, expect, it } from 'vitest';
import en from '../../../../../locales/en.json';
import { RequestSourceKeys, requestSourceLabel } from './requestSource';

const words = en as Record<string, string>;
const t = (key: string) => words[key] ?? key;

describe('where a request was sent from (MC-523)', () => {
  it('names the kind, then the device', () => {
    expect(requestSourceLabel({ kind: 'phone', name: 'Galaxy' }, t)).toBe(words['transcript.source.phone'] + ' · Galaxy');
    expect(requestSourceLabel({ kind: 'desktop' }, t)).toBe(words['transcript.source.desktop']);
  });

  it('says nothing for an old request or a kind it does not know', () => {
    expect(requestSourceLabel(undefined, t)).toBeUndefined();
    expect(requestSourceLabel({ kind: 'watch', name: 'x' }, t)).toBeUndefined();
    expect(requestSourceLabel({ kind: 'toString' }, t)).toBeUndefined();
  });

  it('has words for every kind', () => {
    for (const key of Object.values(RequestSourceKeys)) expect(words[key], key).toBeTruthy();
  });
});
