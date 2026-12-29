import { ApiError } from '@/api/client';
import type { MobileSessionDetail } from '@/api/types';
import { resetLanguage } from '@/lib/i18n';
import { answerQuestion, askChoice } from '@/lib/push/actions';
import { parsePushAsk, requestOf } from '@/lib/push/message';
import { askActionsFor } from '@/lib/push/notification';

beforeAll(() => resetLanguage('ko'));

/** MC-569: a question answered from its notification. */
describe('a question\'s choices in a push', () => {
  const ask = (options: unknown, count: unknown, extra: Record<string, unknown> = {}) =>
    parsePushAsk({ requestId: 'q', runId: 'r', options, count, ...extra });

  it('reads only what the buttons can show', () => {
    expect(ask(['A', 'B'], 2)).toEqual({ requestId: 'q', runId: 'r', options: ['A', 'B'], count: 2 });
    expect(ask([], 0)?.count).toBe(0);
    expect(ask(['A', 'B', 'C'], 5)?.options).toHaveLength(3);
    for (const bad of [ask(['A'], 2), ask(['A', ' '], 2), ask(['A', 3], 2), ask('A', 1), ask(['A'], -1), ask(['A'], 1, { requestId: '' })]) {
      expect(bad).toBeUndefined();
    }
  });

  it('offers at most three buttons, and typed text when there is room', () => {
    const titles = (options: string[], count = options.length) => askActionsFor({ options, count }).map((a) => a.title);
    expect(titles([])).toEqual(['직접 쓰기']);
    expect(titles(['A', 'B'])).toEqual(['A', 'B', '직접 쓰기']);
    expect(titles(['A', 'B', 'C'])).toEqual(['A', 'B', 'C']);
    // With more choices than buttons, the app has the rest.
    expect(titles(['A', 'B', 'C'], 6)).toEqual(['A', 'B']);
    expect(askActionsFor(undefined)).toEqual([]);
  });

  it('knows the request a push is about', () => {
    expect(requestOf({ id: 'request:run:req:1' })).toEqual({ runId: 'run', requestId: 'req:1' });
    expect(requestOf({ id: 'request:run:' })).toBeUndefined();
    expect(requestOf({ id: 'run:p:1' })).toBeUndefined();
  });
});

describe('answerQuestion', () => {
  const request = { sessionId: 'p', requestId: 'q', runId: 'r' };
  const question = { question: '색?', header: '색', multiSelect: false, options: [{ label: '파랑 (아주 긴 이름)' }, { label: '빨강' }] };
  function client(permissions: unknown[][], answer: () => Promise<void> = async () => undefined) {
    const answers = jest.fn(answer);
    let read = 0;
    return {
      session: jest.fn(async () => ({ permissions: permissions[Math.min(read++, permissions.length - 1)] }) as unknown as MobileSessionDetail),
      answer: answers as never,
      answers,
    };
  }
  const pending = [{ id: 'q', runId: 'r', questionnaire: { questions: [question] } }];

  it('sends a choice by its place under its full name, and typed text as it is', async () => {
    const c = client([pending]);
    expect(await answerQuestion(c, request, askChoice('option0')!)).toBe('answered');
    expect(c.answers).toHaveBeenCalledWith('p', { requestId: 'q', runId: 'r', answers: { '색?': { selectedOptions: ['파랑 (아주 긴 이름)'] } } }, undefined);
    expect(await answerQuestion(c, request, askChoice('answerText', ' 초록 ')!)).toBe('answered');
    expect(c.answers).toHaveBeenLastCalledWith('p', { requestId: 'q', runId: 'r', answers: { '색?': { selectedOptions: [], customText: '초록' } } }, undefined);
    expect(askChoice('answerText', '  ')).toBeNull();
  });

  it('sends nothing for a request that is gone or that a button cannot answer', async () => {
    const gone = client([[]]);
    expect(await answerQuestion(gone, request, { option: 0 })).toBe('already');
    const other = client([[{ ...pending[0], runId: 'other' }]]);
    expect(await answerQuestion(other, request, { option: 0 })).toBe('already');
    const c = client([pending]);
    expect(await answerQuestion(c, request, { option: 2 })).toBe('failed');
    const multi = client([[{ id: 'q', runId: 'r', questionnaire: { questions: [{ ...question, multiSelect: true }] } }]]);
    expect(await answerQuestion(multi, request, { option: 0 })).toBe('failed');
    for (const each of [gone, other, c, multi]) expect(each.answers).not.toHaveBeenCalled();
  });

  it('reads a refusal as already answered only when the request is gone', async () => {
    const refuse = async () => {
      throw new ApiError(409, 'gone');
    };
    expect(await answerQuestion(client([pending, []], refuse), request, { option: 0 })).toBe('already');
    expect(await answerQuestion(client([pending, pending], refuse), request, { option: 0 })).toBe('failed');
  });
});
