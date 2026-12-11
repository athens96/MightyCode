import { afterEach, describe, expect, it } from 'vitest';
import { cachedOutput, clearOutputs, keptOutputs, MaximumOutputBytes, outputKey, prunePaneOutputs, releasePaneOutputs, rememberOutput } from './activityOutput';
import { imageBase, logImageUrl, resetImageBase } from '../pictures/logImages';

afterEach(() => {
  clearOutputs();
  resetImageBase();
});

// MC-330: the whole tool outputs fetched on unfold, kept in a size-bounded LRU and dropped with their pane.
describe('activity outputs', () => {
  it('keys an output by pane, entry and size', () => {
    expect(outputKey('p', 'e', 10)).not.toBe(outputKey('p', 'e', 11));
    rememberOutput(outputKey('p', 'e', 10), 'whole');
    expect(cachedOutput(outputKey('p', 'e', 10))).toBe('whole');
    expect(cachedOutput(outputKey('p', 'e', 11))).toBeUndefined();
  });

  it('drops the least recently used past the bound, and never keeps one larger than it', () => {
    const quarter = 'x'.repeat(MaximumOutputBytes / 2 / 4);
    for (const id of ['a', 'b', 'c', 'd']) rememberOutput(outputKey('p', id, 1), quarter);
    expect(keptOutputs()).toEqual({ count: 4, bytes: MaximumOutputBytes });
    cachedOutput(outputKey('p', 'a', 1));
    rememberOutput(outputKey('p', 'e', 1), quarter);
    expect(cachedOutput(outputKey('p', 'b', 1))).toBeUndefined();
    expect(cachedOutput(outputKey('p', 'a', 1))).toBe(quarter);
    expect(keptOutputs().bytes).toBeLessThanOrEqual(MaximumOutputBytes);
    rememberOutput(outputKey('p', 'huge', 1), 'y'.repeat(MaximumOutputBytes));
    expect(cachedOutput(outputKey('p', 'huge', 1))).toBeUndefined();
  });

  it('drops a closed pane\'s outputs', () => {
    rememberOutput(outputKey('p1', 'e', 1), 'one');
    rememberOutput(outputKey('p2', 'e', 1), 'two');
    rememberOutput(outputKey('p3', 'e', 1), 'three');
    expect(releasePaneOutputs('p1')).toBe(1);
    expect(prunePaneOutputs(new Set(['p2']))).toBe(1);
    expect(keptOutputs()).toEqual({ count: 1, bytes: 6 });
    expect(cachedOutput(outputKey('p2', 'e', 1))).toBe('two');
  });
});

describe('log picture addresses', () => {
  it('asks the host for the base once and builds the address from pane and hash', async () => {
    let asked = 0;
    const bridge = { call: <T,>() => { asked += 1; return Promise.resolve('mightyimage://localhost' as T); } };
    expect(await imageBase(bridge)).toBe('mightyimage://localhost');
    expect(await imageBase(bridge)).toBe('mightyimage://localhost');
    expect(asked).toBe(1);
    expect(logImageUrl('http://mightyimage.localhost', 'pane/1', 'ab')).toBe('http://mightyimage.localhost/pane%2F1/ab');
  });

  it('asks again after the host gave none', async () => {
    let answer: string | null = null;
    const bridge = { call: <T,>() => Promise.resolve(answer as T) };
    expect(await imageBase(bridge)).toBeNull();
    await Promise.resolve();
    answer = 'mightyimage://localhost';
    expect(await imageBase(bridge)).toBe('mightyimage://localhost');
  });
});
