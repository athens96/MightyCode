import { expect, it } from 'vitest';
import { decisionCounts, selectedWaiting, waitingPanes } from './waiting';

it('only lists live decisions and never auto-selects a different pane when one closes', () => {
  const panes = (['notify', 'question', 'approval', 'setupFailed', 'bell'] as const)
    .map((kind) => ({ id: kind, attention: { kind, text: '', help: '' }, waiting: Number(kind === 'question' || kind === 'approval') }));
  const waiting = waitingPanes(panes);
  expect(waiting.map((p) => p.id)).toEqual(['question', 'approval']);
  expect(selectedWaiting(waiting, null)).toBeUndefined();
  expect(selectedWaiting(waiting, { id: 'question' })?.id).toBe('question');
  expect(selectedWaiting(waiting.slice(1), { id: 'question' })).toBeUndefined();
  expect(waitingPanes(panes.map((p) => ({ ...p, waiting: 0 })))).toEqual([]);
});

it('counts an older host’s total without guessing the type after the dot clears', () => {
  const panes = waitingPanes([{ id: 'active', waiting: 3 }, { id: 'idle', waiting: 0 }]);
  expect(panes).toEqual([{ id: 'active', waiting: 3 }]);
  expect(decisionCounts(panes[0]!)).toMatchObject({ windows: 1, requests: 3, unspecified: 3, permissions: 0, questions: 0 });
});

it('does not transfer selection to another request in the very same pane', () => {
  const pane = { id: 'a', waiting: 2, pendingQuestions: 1, pendingPermissions: 1, pendingRequestId: 'first' };
  const selected = { id: 'a', requestId: 'first' };
  expect(selectedWaiting([pane], selected)).toBe(pane);
  expect(selectedWaiting([{ ...pane, pendingRequestId: 'second' }], selected)).toBeUndefined();
});
