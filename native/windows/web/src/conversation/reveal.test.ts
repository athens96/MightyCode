// MC-447: 원래 질문 보기 reaches a question far up a long chat, which the virtual list has not drawn.
import { describe, expect, it } from 'vitest';
import { layout } from './virtual';
import { askReveal, onRevealAsked, revealDone, revealStep, revealTop, wantedEntry } from './reveal';

const entries = Array.from({ length: 500 }, (_, i) => ({ id: `e${i}` }));

describe('going to a question that is not drawn (MC-447)', () => {
  it('finds the question by its place in the whole list, not in what is drawn', () => {
    expect(revealStep(entries, 'e3', 0)).toEqual({ kind: 'scroll', index: 3 });
    expect(revealStep(entries, 'e499', 120)).toEqual({ kind: 'scroll', index: 499 });
  });

  it('asks the host for older entries when the question is older than those held, and gives up only when none are left', () => {
    expect(revealStep(entries, 'old-question', 120)).toEqual({ kind: 'older' });
    expect(revealStep(entries, 'old-question', 0)).toEqual({ kind: 'gone' });
  });

  it('puts the row in the middle of the view, from the heights of the rows before it', () => {
    const offsets = layout(entries as never, () => 100);
    // Row 3 spans 300..400 under a 40px row of older entries: its middle (390) in the middle of a 600px view.
    expect(revealTop(offsets, 3, 40, 600)).toBe(40 + 350 - 300);
    expect(revealTop(offsets, 0, 0, 600)).toBe(0);
    expect(revealTop(offsets, 400, 0, 600)).toBe(40050 - 300);
  });

  it('keeps the ask for the pane until its chat has gone there, and tells the chat of that pane alone', () => {
    const heard: string[] = [];
    const stop = onRevealAsked((pane) => heard.push(pane));
    askReveal('bot-pane', 'e3');
    expect(heard).toEqual(['bot-pane']);
    expect(wantedEntry('bot-pane')).toBe('e3');
    expect(wantedEntry('other')).toBeUndefined();
    revealDone('bot-pane');
    expect(wantedEntry('bot-pane')).toBeUndefined();
    stop();
    askReveal('bot-pane', 'e4');
    expect(heard).toEqual(['bot-pane']);
    revealDone('bot-pane');
  });
});
