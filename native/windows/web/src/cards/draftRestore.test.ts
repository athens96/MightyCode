// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { emptyDraft, savedDraft, setText } from './questionnaire';

const input = { header: 'Branch', question: 'Name?', options: [], multiSelect: false };

it('restores only the same pending question and drops its draft after submission', () => {
  const value = setText(emptyDraft, 'review');
  savedDraft('pane1/request1', [input], value);
  expect(savedDraft('pane1/request1', [input])).toEqual(value);
  expect(savedDraft('pane2/request1', [input])).toEqual(emptyDraft);
  expect(savedDraft('pane1/request1', [{ ...input, question: 'Other?' }])).toEqual(emptyDraft);
  savedDraft('pane1/request1', [input], value);
  savedDraft('pane1/request1', [input], null);
  expect(savedDraft('pane1/request1', [input])).toEqual(emptyDraft);
});
