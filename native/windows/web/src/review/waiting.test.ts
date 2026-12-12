import { expect, it } from 'vitest';
import { selectedWaiting, waitingPanes } from './waiting';

it('shows decisions only and never auto-selects a new pane when a request closes', () => {
  const panes = (['notify', 'question', 'approval', 'setupFailed', 'bell'] as const)
    .map((kind) => ({ id: kind, attention: { kind, text: '', help: '' } }));
  expect(waitingPanes(panes).map((p) => p.id)).toEqual(['question', 'approval']);
  expect(selectedWaiting(panes, null)).toBeUndefined();
  expect(selectedWaiting(panes, 'question')?.id).toBe('question');
  expect(selectedWaiting(panes.slice(2), 'question')).toBeUndefined();
});

it('keeps a visible approval after its attention dot clears', () => {
  expect(waitingPanes([{ id: 'active', waiting: 1 }, { id: 'idle', waiting: 0 }])).toEqual([{ id: 'active', waiting: 1 }]);
});
